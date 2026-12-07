//! The rule editor (#24): edits of one preset's rules, one rule at a time or as the whole rule
//! text. Everything it decides is `usbguard_gui_core::editor`'s. An edit first reads the connected
//! devices and the default for unknown devices as a job, for the lock-out guard, the way an apply
//! does; it is then made on the presets as they are on disk. When `USBGuard` cannot be reached
//! the edit is saved without the guard: a preset is only a file, and applying it runs the guard
//! again.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use usbguard_gui_core::daemon::DeviceHandle;
use usbguard_gui_core::editor::{
    Action, Edit, EditError, Request, Surroundings, apply_edit, parse_one, parse_text,
    rule_for_device,
};
use usbguard_gui_core::ports::PortId;
use usbguard_gui_core::ports::templates::{self, Choice};
use usbguard_gui_core::presets::Preset;
use usbguard_gui_core::text::{EditQuestion, Message};

use super::{Answer, PresetsEvent, Services};
use crate::Event;

/// What an edit changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditChange {
    /// One rule, or the whole document.
    Rule(Edit),
    /// Text written for the whole preset.
    Text(String),
    /// A typed rule, added after the last one.
    Add(String),
    /// The rule Allow always writes for a connected device, in any port unless `only_port`.
    Device {
        handle: DeviceHandle,
        only_port: bool,
    },
}

impl EditChange {
    /// What the edit is, as its answer names it.
    #[must_use]
    pub const fn action(&self) -> Action {
        match self {
            Self::Rule(edit) => edit.action(),
            Self::Text(_) => Action::Text,
            Self::Add(_) | Self::Device { .. } => Action::Add,
        }
    }

    /// The question to ask before sending the edit again confirmed, after it was answered with a lock-out:
    /// `rule` is how a sentence names the rule it changes, `names` the input devices the answer named.
    #[must_use]
    pub fn lockout_question(&self, rule: &str, names: &[String]) -> EditQuestion {
        let enabling = matches!(self, Self::Rule(Edit::SetEnabled { enabled: true, .. }));
        Message::edit_lockout(self.action(), enabling, rule, names)
    }
}

/// An edit of the preset `preset`'s rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditRequest {
    /// The frontend's own number for the request, which its answer carries.
    pub tag: u64,
    pub preset: String,
    pub change: EditChange,
    /// The text the edit was made from (a rule as stored, or the preset's whole text), so a
    /// preset changed meanwhile is not overwritten; empty for an edit that adds.
    pub expected: String,
    /// The user saw the lock-out.
    pub confirmed: bool,
}

/// The number of the next edit, unique among every list's.
static NEXT_TAG: AtomicU64 = AtomicU64::new(1);

impl EditRequest {
    /// A request with a tag of its own, the next one this process has not used.
    #[must_use]
    pub fn new(preset: String, change: EditChange, expected: String, confirmed: bool) -> Self {
        Self {
            tag: next_tag(),
            preset,
            change,
            expected,
            confirmed,
        }
    }
}

/// A tag no edit of this process has used.
pub(super) fn next_tag() -> u64 {
    NEXT_TAG.fetch_add(1, Ordering::Relaxed)
}

/// Where the rule is once `edit` is made in a preset of `count` rules (before the edit).
const fn position_after(edit: &Edit, count: usize) -> Option<usize> {
    match edit {
        Edit::Add(_) => Some(count),
        Edit::SetTarget { at, .. } | Edit::SetEnabled { at, .. } => Some(*at),
        Edit::Delete { .. } | Edit::Text(_) => None,
        Edit::MoveUp { at } => Some(at.saturating_sub(1)),
        Edit::MoveDown { at } => at.checked_add(1),
    }
}

/// An edit waiting for the connected devices, its typed text parsed.
#[derive(Clone)]
enum Pending {
    Edit(Edit),
    Device {
        handle: DeviceHandle,
        only_port: bool,
    },
    PortTemplate {
        port: PortId,
        via: Vec<String>,
        choice: Choice,
    },
}

/// What an edit waiting for the connected devices is.
const fn pending_action(pending: &Pending) -> Action {
    match pending {
        Pending::Edit(edit) => edit.action(),
        Pending::Device { .. } => Action::Add,
        Pending::PortTemplate { .. } => Action::PortTemplate,
    }
}

/// The edit `change` makes, its typed text parsed; the action and why when the text is no rule.
fn parsed(change: EditChange) -> Result<Pending, (Action, EditError)> {
    let action = change.action();
    match change {
        EditChange::Rule(edit) => Ok(Pending::Edit(edit)),
        EditChange::Text(text) => parse_text(&text)
            .map(|document| Pending::Edit(Edit::Text(document)))
            .map_err(|error| (action, error)),
        EditChange::Add(text) => parse_one(&text)
            .map(|rule| Pending::Edit(Edit::Add(rule)))
            .map_err(|error| (action, error)),
        EditChange::Device { handle, only_port } => Ok(Pending::Device { handle, only_port }),
    }
}

impl Services {
    pub(super) fn edit(&mut self, request: EditRequest) {
        let EditRequest {
            tag,
            preset,
            change,
            expected,
            confirmed,
        } = request;
        match parsed(change) {
            Ok(pending) => self.start_edit(tag, preset, pending, expected, confirmed),
            Err((action, error)) => self.edited(tag, action, None, &Err(error), None),
        }
    }

    /// A rule template for the port `port`, whose kernel names are `via`, at the top of the active preset in
    /// place of the port's old one (#21). The edit is made from the preset as it is now, so one changed on disk
    /// since is not overwritten; without an active preset it ends as a preset that is not found.
    pub(super) fn port_template(
        &mut self,
        tag: u64,
        (port, via): (PortId, Vec<String>),
        choice: Choice,
        confirmed: bool,
    ) {
        let presets = &self.library.presets;
        let active = self
            .active
            .tracker
            .shown(presets)
            .and_then(|id| presets.get(id))
            .map(|preset| (preset.id().to_owned(), preset.text()));
        let Some((preset, expected)) = active else {
            return self.edited(
                tag,
                Action::PortTemplate,
                None,
                &Err(EditError::NotFound),
                None,
            );
        };
        let pending = Pending::PortTemplate { port, via, choice };
        self.start_edit(tag, preset, pending, expected, confirmed);
    }

    /// Reads the connected devices, then makes the edit.
    fn start_edit(
        &mut self,
        tag: u64,
        preset: String,
        pending: Pending,
        expected: String,
        confirmed: bool,
    ) {
        self.editing.push((tag, pending_action(&pending)));
        let jobs = Arc::clone(&self.jobs);
        let kept = (preset.clone(), pending.clone(), expected.clone());
        let started = self.job(
            "usbguard-rule-edit",
            move || jobs.surroundings(),
            || None,
            move |s, around| s.make_edit(tag, preset, pending, (&expected, confirmed), around),
        );
        if !started {
            let (preset, pending, expected) = kept;
            self.make_edit(tag, preset, pending, (&expected, confirmed), None);
        }
    }

    /// Makes the edit, with the connected devices when they could be read.
    fn make_edit(
        &mut self,
        tag: u64,
        preset: String,
        pending: Pending,
        (expected, confirmed): (&str, bool),
        around: Option<Surroundings>,
    ) {
        if around.is_none() {
            log::warn!(
                "rule editor: the connected devices cannot be read; saving without the lock-out guard"
            );
        }
        let around = around.unwrap_or_default();
        let templating = matches!(pending, Pending::PortTemplate { .. });
        // the file may have changed since the list was made: edit what is on disk
        self.reopen();
        let edit = match pending {
            Pending::Edit(edit) => edit,
            Pending::PortTemplate { port, via, choice } => {
                let Some(document) = self.library.presets.get(&preset).map(Preset::document) else {
                    return self.edited(
                        tag,
                        Action::PortTemplate,
                        None,
                        &Err(EditError::NotFound),
                        None,
                    );
                };
                match templates::edited(document, (&port, &via, &choice), &around.devices) {
                    Ok(document) => Edit::Text(document),
                    Err(error) => {
                        return self.edited(tag, Action::PortTemplate, None, &Err(error), None);
                    }
                }
            }
            Pending::Device { handle, only_port } => {
                match rule_for_device(&around.devices, handle, only_port) {
                    Ok(rule) => Edit::Add(rule),
                    Err(error) => return self.edited(tag, Action::Add, None, &Err(error), None),
                }
            }
        };
        let request = Request {
            preset,
            edit,
            expected: expected.to_owned(),
            confirmed,
        };
        let count = self
            .library
            .presets
            .get(&request.preset)
            .map_or(0, Preset::entry_count);
        let result = apply_edit(&mut self.library.presets, &request, &around);
        let action = if templating {
            Action::PortTemplate
        } else {
            request.edit.action()
        };
        // a saved text says what it means for the rules in use and a template where it went; an edit of the list
        // shows in the list
        let saved = match action {
            Action::Text => {
                let presets = &self.library.presets;
                let active = self.active.tracker.shown(presets) == Some(request.preset.as_str());
                Some(Message::text_saved(active))
            }
            Action::PortTemplate => Some(Message::template_written(self.name_of(&request.preset))),
            _ => None,
        };
        self.edited(
            tag,
            action,
            position_after(&request.edit, count),
            &result,
            saved,
        );
    }

    /// After a panic on the services thread: each edit waited for ends as a failure.
    pub(super) fn editor_recover(&mut self) {
        for (tag, action) in std::mem::take(&mut self.editing) {
            let stopped = EditError::Unwritable("the change stopped unexpectedly".to_owned());
            self.edited(tag, action, None, &Err(stopped), None);
        }
    }

    fn edited(
        &mut self,
        tag: u64,
        action: Action,
        position: Option<usize>,
        result: &Result<(), EditError>,
        saved: Option<Message>,
    ) {
        self.editing.retain(|(waiting, _)| *waiting != tag);
        let (answer, names, position) = match result {
            Ok(()) => (Answer::done(saved), Vec::new(), position),
            Err(error) => {
                log::warn!(
                    "rule editor: {action:?}: {}: {}",
                    error.key(),
                    error.detail()
                );
                let names = match error {
                    EditError::Lockout { names, .. } => names.clone(),
                    _ => Vec::new(),
                };
                let message = if action == Action::PortTemplate {
                    Message::template_error(error)
                } else {
                    Message::edit_error(error, action == Action::Text)
                };
                (Answer::failed(error, message), names, None)
            }
        };
        self.presets_changed();
        self.emit(Event::Presets(PresetsEvent::Edited {
            tag,
            action,
            answer,
            names,
            position,
        }));
    }
}
