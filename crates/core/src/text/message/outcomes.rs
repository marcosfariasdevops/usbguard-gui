//! Errors and outcomes of the devices, the rules, the first run and the settings, state and activity files.

use super::super::{Entry, tr};
use super::Message;
use crate::daemon::Error;
use crate::devices::Outcome;
use crate::first_run::Failure;
use crate::rules_view::RemoveOutcome;
use crate::store::Problem;

/// A file of the app that can be unusable, and what each of them means for the app when it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppFile {
    /// The settings of the Settings page.
    Settings,
    /// The activity log.
    Activity,
}

/// What went wrong with a call to the daemon, as far as the user is told: the kind of it, never the daemon's own text,
/// which only goes to the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DaemonFault {
    /// The password prompt was refused or cancelled, or the session may not do it at all.
    NotAuthorized,
    /// The service is not running.
    NotRunning,
    /// The D-Bus service is not connected to the daemon.
    NotReady,
    /// The service does not answer as the app expects.
    Incompatible,
    /// The daemon understood the call and refused it.
    Refused,
    /// The daemon holds something this app cannot read.
    Unreadable,
    /// Any other failure.
    Other,
}

impl From<&Error> for DaemonFault {
    fn from(error: &Error) -> Self {
        match error {
            Error::NotAuthorized => Self::NotAuthorized,
            Error::NotRunning => Self::NotRunning,
            Error::NotReady => Self::NotReady,
            Error::Incompatible(_) => Self::Incompatible,
            Error::Refused(_) => Self::Refused,
            Error::Unreadable(_) => Self::Unreadable,
            Error::Other(_) => Self::Other,
        }
    }
}

impl Message {
    /// The words for why a call to the daemon failed, to fill the `detail` of an outcome: a fragment, in the
    /// language of the catalog, with no capital and no full stop. The daemon's own text is not in it.
    #[must_use]
    pub fn explain(error: &Error) -> String {
        Self::explain_fault(DaemonFault::from(error))
    }

    /// As [`Message::explain`], for a kind of failure.
    #[must_use]
    pub fn explain_fault(fault: DaemonFault) -> String {
        super::super::show(&Self::Daemon(fault)).text
    }

    /// What happened to a device, for the outcomes that say anything; `device` is how it is named in a sentence.
    /// `None` for a change that went through, one that waits for the user's answer and one that never started.
    #[must_use]
    pub fn device_outcome(device: &str, outcome: &Outcome) -> Option<Self> {
        let device = device.to_owned();
        match outcome {
            Outcome::Done | Outcome::NeedsConfirmation { .. } | Outcome::Busy => None,
            Outcome::Gone => Some(Self::DeviceGone { device }),
            Outcome::Shadowed => Some(Self::DeviceShadowed { device }),
            Outcome::Failed {
                error: Error::NotAuthorized,
                policy_changed: true,
            } => Some(Self::DeviceRuleAddedNotAllowed { device }),
            Outcome::Failed {
                error: Error::NotAuthorized,
                ..
            } => Some(Self::DeviceDenied { device }),
            Outcome::Failed {
                error: Error::NotRunning | Error::NotReady,
                ..
            } => Some(Self::DeviceNotRunning { device }),
            Outcome::Failed { error, .. } => Some(Self::DeviceFailed {
                device,
                detail: Self::explain(error),
            }),
        }
    }

    /// What happened to a rule being deleted; `rule` is how it is named in a sentence. `None` as for
    /// [`Message::device_outcome`].
    #[must_use]
    pub fn removal_outcome(rule: &str, outcome: &RemoveOutcome) -> Option<Self> {
        let rule = rule.to_owned();
        match outcome {
            RemoveOutcome::Done | RemoveOutcome::NeedsConfirmation { .. } | RemoveOutcome::Busy => {
                None
            }
            RemoveOutcome::Changed => Some(Self::RuleChanged { rule }),
            RemoveOutcome::Failed(Error::NotAuthorized) => Some(Self::RuleDenied { rule }),
            RemoveOutcome::Failed(Error::NotRunning | Error::NotReady) => {
                Some(Self::RuleNotRunning { rule })
            }
            RemoveOutcome::Failed(error) => Some(Self::RuleFailed {
                rule,
                detail: Self::explain(error),
            }),
        }
    }

    /// Why the rules could not be listed.
    #[must_use]
    pub fn rules_not_listed_because(error: &Error) -> Self {
        match error {
            Error::NotAuthorized => Self::RulesNotListedDenied,
            _ => Self::RulesNotListed {
                detail: Self::explain(error),
            },
        }
    }

    /// Why the devices of the first run could not be listed; `None` when there is nothing to say (the daemon has
    /// rules by now, which the caller handles by reading the policy again).
    #[must_use]
    pub fn devices_not_listed_because(failure: &Failure) -> Option<Self> {
        match failure {
            Failure::NotEmpty => None,
            Failure::Daemon {
                error: Error::NotAuthorized,
                ..
            } => Some(Self::DevicesNotListedDenied),
            Failure::Daemon {
                error: Error::NotRunning | Error::NotReady,
                ..
            } => Some(Self::ServiceNotRunning),
            other => Some(Self::DevicesNotListed {
                detail: other.detail(),
            }),
        }
    }

    /// Why the rules of the first run were not (all) written, for a failure the page tells the user about. `None` for
    /// one that is handled by reading the policy again, and for a change that is left unfinished and is offered for
    /// settling instead (but a stopped service is always said).
    #[must_use]
    pub fn write_failed_because(failure: &Failure) -> Option<Self> {
        match failure {
            Failure::NotEmpty | Failure::Pending => None,
            Failure::Lockout(names) => Some(Self::WriteLockedOut {
                names: names.join("\n"),
            }),
            Failure::NothingChosen => Some(Self::WriteNothingChosen),
            Failure::Daemon {
                error: Error::NotRunning | Error::NotReady,
                ..
            } => Some(Self::WriteServiceStopped),
            other if other.unfinished() => None,
            Failure::Daemon {
                error: Error::NotAuthorized,
                ..
            } => Some(Self::WriteDenied),
            other => Some(Self::WriteFailed {
                detail: other.detail(),
            }),
        }
    }

    /// Why an unfinished change could not be settled; `None` for the lock-out question, which is asked instead.
    #[must_use]
    pub fn settle_failed_because(failure: &Failure) -> Option<Self> {
        match failure {
            Failure::Lockout(_) => None,
            Failure::Daemon {
                error: Error::NotAuthorized,
                ..
            } => Some(Self::SettleDenied),
            Failure::Daemon {
                error: Error::NotRunning | Error::NotReady,
                ..
            } => Some(Self::ServiceNotRunning),
            other => Some(Self::SettleFailed {
                detail: other.detail(),
            }),
        }
    }

    /// Why the settings file is not used.
    #[must_use]
    pub fn settings_problem(problem: &Problem, path: &str) -> Self {
        Self::file_problem(AppFile::Settings, problem, path)
    }

    /// Why the activity file is not used.
    #[must_use]
    pub fn activity_problem(problem: &Problem, path: &str) -> Self {
        Self::file_problem(AppFile::Activity, problem, path)
    }

    fn file_problem(file: AppFile, problem: &Problem, path: &str) -> Self {
        Self::FileProblem {
            file,
            problem: problem.clone(),
            path: path.to_owned(),
        }
    }

    /// Why the record of an unfinished change cannot be read; `None` for any other failure of looking for it.
    #[must_use]
    pub fn journal_unreadable_because(failure: &Failure) -> Option<Self> {
        match failure {
            Failure::Journal(detail) => Some(Self::JournalUnreadable {
                detail: detail.clone(),
            }),
            _ => None,
        }
    }
}

pub(super) fn device_without_name() -> Entry {
    tr("@item device without a name", "Unnamed device")
}

pub(super) fn rule_without_name() -> Entry {
    tr("@item a rule that names no device", "this rule")
}

pub(super) fn device_rule_added_not_allowed(device: &str) -> Entry {
    tr(
        "@info {device} is a device name",
        "The rule for “{device}” was added, but it was not allowed to work now: the password prompt was refused or cancelled. It is still blocked.",
    )
    .with("device", device)
}

pub(super) fn device_denied(device: &str) -> Entry {
    tr(
        "@info {device} is a device name",
        "“{device}” was not changed: the password prompt was refused or cancelled.",
    )
    .with("device", device)
}

pub(super) fn device_not_running(device: &str) -> Entry {
    tr(
        "@info {device} is a device name",
        "“{device}” was not changed: the USBGuard service is not running.",
    )
    .with("device", device)
}

pub(super) fn device_gone(device: &str) -> Entry {
    tr(
        "@info {device} is a device name",
        "“{device}” is no longer connected, so nothing was changed.",
    )
    .with("device", device)
}

pub(super) fn device_shadowed(device: &str) -> Entry {
    tr(
        "@info {device} is a device name",
        "“{device}” is allowed now, but an earlier rule still blocks it when it is plugged in again. Review the rules.",
    )
    .with("device", device)
}

pub(super) fn device_failed(device: &str, detail: &str) -> Entry {
    tr(
        "@info {device} is a device name, {detail} the system's error message",
        "“{device}” was not changed: {detail}",
    )
    .with("device", device)
    .with("detail", detail)
}

pub(super) fn rule_denied(rule: &str) -> Entry {
    tr(
        "@info {rule} is a device name",
        "The rule for “{rule}” was not deleted: the password prompt was refused or cancelled.",
    )
    .with("rule", rule)
}

pub(super) fn rule_not_running(rule: &str) -> Entry {
    tr(
        "@info {rule} is a device name",
        "The rule for “{rule}” was not deleted: the USBGuard service is not running.",
    )
    .with("rule", rule)
}

pub(super) fn rule_changed(rule: &str) -> Entry {
    tr(
        "@info {rule} is a device name",
        "The rules changed while the list was open, so the rule for “{rule}” was not deleted. The list is up to date now; delete it again if you still want to.",
    )
    .with("rule", rule)
}

pub(super) fn rule_failed(rule: &str, detail: &str) -> Entry {
    tr(
        "@info {rule} is a device name, {detail} the system's error message",
        "The rule for “{rule}” was not deleted: {detail}",
    )
    .with("rule", rule)
    .with("detail", detail)
}

pub(super) fn rules_not_listed_denied() -> Entry {
    tr(
        "@info",
        "The rules cannot be listed: the system refused to show them.",
    )
}

pub(super) fn daemon_fault(fault: DaemonFault) -> Entry {
    match fault {
        DaemonFault::NotAuthorized => tr(
            "@info a reason, in the middle of a sentence",
            "the system did not allow it",
        ),
        DaemonFault::NotRunning => tr(
            "@info a reason, in the middle of a sentence",
            "the USBGuard service is not running",
        ),
        DaemonFault::NotReady => tr(
            "@info a reason, in the middle of a sentence",
            "the USBGuard service is not connected to its daemon yet",
        ),
        DaemonFault::Incompatible => tr(
            "@info a reason, in the middle of a sentence",
            "the USBGuard service does not answer as this app expects",
        ),
        DaemonFault::Refused => tr(
            "@info a reason, in the middle of a sentence",
            "USBGuard refused it",
        ),
        DaemonFault::Unreadable => tr(
            "@info a reason, in the middle of a sentence",
            "USBGuard holds a rule or a device this app cannot read",
        ),
        DaemonFault::Other => tr(
            "@info a reason, in the middle of a sentence",
            "the system reported an error",
        ),
    }
}

pub(super) fn rules_not_listed(detail: &str) -> Entry {
    tr(
        "@info {detail} is the system's error message",
        "The rules cannot be listed: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn devices_not_listed_denied() -> Entry {
    tr("@info", "The system refused to list the USB devices.")
}

pub(super) fn service_not_running() -> Entry {
    tr("@info", "The USBGuard service is not running.")
}

pub(super) fn devices_not_listed(detail: &str) -> Entry {
    tr(
        "@info {detail} is the system's error message",
        "The USB devices could not be listed: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn write_locked_out(names: &str) -> Entry {
    tr(
        "@info {names} is a list of device names, one per line",
        "Nothing was changed: no keyboard or mouse would work after the next restart. These would stop working:\n{names}",
    )
    .with("names", names)
}

pub(super) fn write_nothing_chosen() -> Entry {
    tr("@info", "Nothing was changed: there is no device to allow.")
}

pub(super) fn write_denied() -> Entry {
    tr(
        "@info",
        "Nothing was changed: the password prompt was refused or cancelled.",
    )
}

pub(super) fn write_service_stopped() -> Entry {
    tr(
        "@info",
        "The USBGuard service stopped. Nothing more was changed.",
    )
}

pub(super) fn write_failed(detail: &str) -> Entry {
    tr(
        "@info {detail} is the system's error message",
        "Nothing was changed: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn settle_denied() -> Entry {
    tr(
        "@info",
        "Nothing more was changed: the password prompt was refused or cancelled. The change is still unfinished.",
    )
}

pub(super) fn settle_failed(detail: &str) -> Entry {
    tr(
        "@info {detail} is the system's error message",
        "The change is still unfinished: {detail}",
    )
    .with("detail", detail)
}

pub(super) fn journal_unreadable(detail: &str) -> Entry {
    tr(
        "@info {detail} is the system's error message, naming the file",
        "USBGuard's rules were not touched. Move or delete the file this message names, then press Retry. {detail}",
    )
    .with("detail", detail)
}

pub(super) fn file_problem(file: AppFile, problem: &Problem, path: &str) -> Entry {
    let detail = problem.detail();
    match (file, problem) {
        (AppFile::Settings, Problem::Newer(_)) => tr(
            "@info {path} is a file path",
            "The settings in {path} were saved by a newer version of the app. They are left as they are; changes made here last until the app quits.",
        )
        .with("path", path),
        (AppFile::Settings, Problem::Unwritable(_)) => tr(
            "@info {detail} is the system's error message",
            "The settings cannot be saved: {detail}. Changes made here last until the app quits.",
        )
        .with("detail", detail),
        (AppFile::Settings, Problem::Unreadable(_)) => tr(
            "@info {path} is a file path, {detail} the system's error message",
            "The settings in {path} cannot be read ({detail}). The file is left as it is and the defaults are used; changes made here last until the app quits. Fix or remove the file to save settings again.",
        )
        .with("path", path)
        .with("detail", detail),
        (AppFile::Activity, Problem::Newer(_)) => tr(
            "@info {path} is a file path",
            "The activity in {path} was saved by a newer version of the app. It is left as it is; what is recorded now lasts until the app quits.",
        )
        .with("path", path),
        (AppFile::Activity, Problem::Unwritable(_)) => tr(
            "@info {detail} is the system's error message",
            "The activity cannot be saved: {detail}. What is recorded now lasts until the app quits.",
        )
        .with("detail", detail),
        (AppFile::Activity, Problem::Unreadable(_)) => tr(
            "@info {path} is a file path, {detail} the system's error message",
            "The activity in {path} cannot be read ({detail}). The file is left as it is; what is recorded now lasts until the app quits. Fix or remove the file to save it again.",
        )
        .with("path", path)
        .with("detail", detail),
    }
}

/// One message of each of this file's variants, with values.
#[cfg(all(test, feature = "catalog"))]
pub fn samples() -> Vec<Message> {
    let device = || "Logitech Receiver".to_owned();
    let rule = || "Logitech Receiver".to_owned();
    let detail = || "The name is not known".to_owned();
    let path = || "/home/user/.config/usbguard-gui/settings.toml".to_owned();
    let mut all = vec![
        Message::DeviceWithoutName,
        Message::RuleWithoutName,
        Message::DeviceRuleAddedNotAllowed { device: device() },
        Message::DeviceDenied { device: device() },
        Message::DeviceNotRunning { device: device() },
        Message::DeviceGone { device: device() },
        Message::DeviceShadowed { device: device() },
        Message::DeviceFailed {
            device: device(),
            detail: detail(),
        },
        Message::RuleDenied { rule: rule() },
        Message::RuleNotRunning { rule: rule() },
        Message::RuleChanged { rule: rule() },
        Message::RuleFailed {
            rule: rule(),
            detail: detail(),
        },
        Message::RulesNotListedDenied,
        Message::RulesNotListed { detail: detail() },
        Message::DevicesNotListedDenied,
        Message::ServiceNotRunning,
        Message::DevicesNotListed { detail: detail() },
        Message::WriteLockedOut {
            names: "Keyboard\nMouse".to_owned(),
        },
        Message::WriteNothingChosen,
        Message::WriteDenied,
        Message::WriteServiceStopped,
        Message::WriteFailed { detail: detail() },
        Message::SettleDenied,
        Message::SettleFailed { detail: detail() },
        Message::Daemon(DaemonFault::NotAuthorized),
        Message::Daemon(DaemonFault::NotRunning),
        Message::Daemon(DaemonFault::NotReady),
        Message::Daemon(DaemonFault::Incompatible),
        Message::Daemon(DaemonFault::Refused),
        Message::Daemon(DaemonFault::Unreadable),
        Message::Daemon(DaemonFault::Other),
        Message::JournalUnreadable { detail: detail() },
    ];
    for file in [AppFile::Settings, AppFile::Activity] {
        for problem in [
            Problem::Unreadable(detail()),
            Problem::Newer(2),
            Problem::Unwritable(detail()),
        ] {
            all.push(Message::FileProblem {
                file,
                problem,
                path: path(),
            });
        }
    }
    all
}

#[cfg(all(test, feature = "catalog"))]
mod tests {
    use super::*;
    use crate::text::Text;

    fn said(message: Option<Message>) -> String {
        message.map_or_else(String::new, |m| Text::english().show(&m).text)
    }

    #[test]
    fn a_device_outcome_says_what_happened_to_the_device() {
        let failed = |error, policy_changed| Outcome::Failed {
            error,
            policy_changed,
        };
        let say = |outcome: &Outcome| said(Message::device_outcome("Stick", outcome));
        assert_eq!(say(&Outcome::Done), "");
        assert_eq!(say(&Outcome::Busy), "");
        assert_eq!(
            say(&Outcome::Gone),
            "“Stick” is no longer connected, so nothing was changed."
        );
        assert_eq!(
            say(&failed(Error::NotAuthorized, false)),
            "“Stick” was not changed: the password prompt was refused or cancelled."
        );
        assert!(
            say(&failed(Error::NotAuthorized, true)).starts_with("The rule for “Stick” was added")
        );
        assert_eq!(
            say(&failed(Error::NotReady, false)),
            "“Stick” was not changed: the USBGuard service is not running."
        );
    }

    #[test]
    fn a_stopped_service_is_said_even_when_the_change_is_unfinished() {
        let stopped = |unfinished| Failure::Daemon {
            error: Error::NotRunning,
            unfinished,
        };
        let denied = |unfinished| Failure::Daemon {
            error: Error::NotAuthorized,
            unfinished,
        };
        assert!(
            said(Message::write_failed_because(&stopped(true)))
                .starts_with("The USBGuard service stopped")
        );
        assert_eq!(said(Message::write_failed_because(&denied(true))), "");
        assert!(said(Message::write_failed_because(&denied(false))).contains("password prompt"));
        assert_eq!(said(Message::write_failed_because(&Failure::NotEmpty)), "");
        assert_eq!(
            said(Message::write_failed_because(&Failure::Lockout(vec![
                "A".into(),
                "B".into()
            ]))),
            "Nothing was changed: no keyboard or mouse would work after the next restart. These would stop working:\nA\nB"
        );
    }

    #[test]
    fn settling_leaves_the_lock_out_to_its_question() {
        assert_eq!(
            said(Message::settle_failed_because(
                &Failure::Lockout(Vec::new())
            )),
            ""
        );
        assert_eq!(
            said(Message::settle_failed_because(&Failure::Journal(
                "x".into()
            ))),
            "The change is still unfinished: x"
        );
    }

    #[test]
    fn a_file_problem_names_the_file_and_what_follows() {
        let text = Text::english();
        let shown = |file, problem| {
            text.show(&Message::FileProblem {
                file,
                problem,
                path: "/a/b".into(),
            })
            .text
        };
        assert_eq!(
            shown(AppFile::Activity, Problem::Unreadable("bad".into())),
            "The activity in /a/b cannot be read (bad). The file is left as it is; what is recorded now lasts until the app quits. Fix or remove the file to save it again."
        );
    }

    #[test]
    fn the_daemons_own_text_is_not_in_what_the_user_reads() {
        let raw = "value of InsertedDevicePolicy: 0xdead";
        for error in [
            Error::Incompatible(raw.to_owned()),
            Error::Refused(raw.to_owned()),
            Error::Unreadable(raw.to_owned()),
            Error::Other(raw.to_owned()),
        ] {
            let said = Message::explain(&error);
            assert!(!said.contains("InsertedDevicePolicy"), "{said}");
            let outcome = Outcome::Failed {
                error,
                policy_changed: false,
            };
            let shown = Message::device_outcome("Keyboard", &outcome).expect("a message");
            assert!(!crate::text::show(&shown).text.contains("0xdead"));
            assert!(outcome.detail().eq(&said));
        }
    }

    #[test]
    fn every_kind_of_failure_has_its_own_words() {
        let all = [
            Error::NotAuthorized,
            Error::NotRunning,
            Error::NotReady,
            Error::Incompatible(String::new()),
            Error::Refused(String::new()),
            Error::Unreadable(String::new()),
            Error::Other(String::new()),
        ];
        let mut said: Vec<_> = all.iter().map(Message::explain).collect();
        said.sort();
        said.dedup();
        assert_eq!(said.len(), all.len());
    }
}
