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
    Edit, EditError, Request, Surroundings, apply_edit, parse_one, parse_text, rule_for_device,
    split_list,
};
use usbguard_gui_core::ports::PortId;
use usbguard_gui_core::ports::templates;
use usbguard_gui_core::presets::Preset;
use usbguard_gui_core::text::Message;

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
    /// A rule template for the port `port`, whose kernel names are `via`, at the top of the
    /// preset in place of the port's old one (#21). `choice` is `block`, `devices` (the connected
    /// devices `handles`), `kind:<key>`, `regenerate` or `remove`.
    PortTemplate {
        port: PortId,
        via: Vec<String>,
        choice: String,
        handles: Vec<DeviceHandle>,
    },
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
            tag: NEXT_TAG.fetch_add(1, Ordering::Relaxed),
            preset,
            change,
            expected,
            confirmed,
        }
    }
}

impl EditChange {
    /// A template for the port `port`, from the texts a frontend has: `via` the port's kernel
    /// names and `handles` the chosen devices' handles, each list between commas; a handle that is
    /// no number is left out.
    #[must_use]
    pub fn port_template(port: &str, via: &str, choice: &str, handles: &str) -> Self {
        Self::PortTemplate {
            port: PortId::from_string(port.to_owned()),
            via: split_list(via),
            choice: choice.to_owned(),
            handles: split_list(handles)
                .iter()
                .filter_map(|handle| handle.parse().ok().map(DeviceHandle))
                .collect(),
        }
    }
}

const fn action_of(edit: &Edit) -> &'static str {
    match edit {
        Edit::Add(_) => "add",
        Edit::SetTarget { .. } => "target",
        Edit::Delete { .. } => "delete",
        Edit::SetEnabled { .. } => "enabled",
        Edit::MoveUp { .. } => "moveUp",
        Edit::MoveDown { .. } => "moveDown",
        Edit::Text(_) => "text",
    }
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
        choice: String,
        handles: Vec<DeviceHandle>,
    },
}

/// The action a page names an edit waiting for the connected devices by.
const fn pending_action(pending: &Pending) -> &'static str {
    match pending {
        Pending::Edit(edit) => action_of(edit),
        Pending::Device { .. } => "add",
        Pending::PortTemplate { .. } => "portTemplate",
    }
}

/// The edit `change` makes, its typed text parsed; the action and why when the text is no rule.
fn parsed(change: EditChange) -> Result<Pending, (&'static str, EditError)> {
    match change {
        EditChange::Rule(edit) => Ok(Pending::Edit(edit)),
        EditChange::Text(text) => parse_text(&text)
            .map(|document| Pending::Edit(Edit::Text(document)))
            .map_err(|error| ("text", error)),
        EditChange::Add(text) => parse_one(&text)
            .map(|rule| Pending::Edit(Edit::Add(rule)))
            .map_err(|error| ("add", error)),
        EditChange::Device { handle, only_port } => Ok(Pending::Device { handle, only_port }),
        EditChange::PortTemplate {
            port,
            via,
            choice,
            handles,
        } => Ok(Pending::PortTemplate {
            port,
            via,
            choice,
            handles,
        }),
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
        let pending = match parsed(change) {
            Ok(pending) => pending,
            Err((action, error)) => return self.edited(tag, action, None, &Err(error)),
        };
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
            Pending::PortTemplate {
                port,
                via,
                choice,
                handles,
            } => {
                let Some(document) = self.library.presets.get(&preset).map(Preset::document) else {
                    return self.edited(tag, "portTemplate", None, &Err(EditError::NotFound));
                };
                match templates::edited(document, (&port, &via, &choice, &handles), &around.devices)
                {
                    Ok(document) => Edit::Text(document),
                    Err(error) => return self.edited(tag, "portTemplate", None, &Err(error)),
                }
            }
            Pending::Device { handle, only_port } => {
                match rule_for_device(&around.devices, handle, only_port) {
                    Ok(rule) => Edit::Add(rule),
                    Err(error) => return self.edited(tag, "add", None, &Err(error)),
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
            "portTemplate"
        } else {
            action_of(&request.edit)
        };
        self.edited(tag, action, position_after(&request.edit, count), &result);
    }

    /// After a panic on the services thread: each edit waited for ends as a failure.
    pub(super) fn editor_recover(&mut self) {
        for (tag, action) in std::mem::take(&mut self.editing) {
            let stopped = EditError::Unwritable("the change stopped unexpectedly".to_owned());
            self.edited(tag, action, None, &Err(stopped));
        }
    }

    fn edited(
        &mut self,
        tag: u64,
        action: &'static str,
        position: Option<usize>,
        result: &Result<(), EditError>,
    ) {
        self.editing.retain(|(waiting, _)| *waiting != tag);
        let (answer, names, position) = match result {
            Ok(()) => (Answer::new("", None), Vec::new(), position),
            Err(error) => {
                log::warn!("rule editor: {action}: {}: {}", error.key(), error.detail());
                let names = match error {
                    EditError::Lockout { names, .. } => names.clone(),
                    _ => Vec::new(),
                };
                let message = Message::edit_error(error, action == "text");
                (Answer::new(error.key(), message), names, None)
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
