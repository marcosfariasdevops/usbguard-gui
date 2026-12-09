//! The bridge of the `Words` object, `words.rs`, from core's page messages without values
//! (`usbguard_gui_core::text::pages::Fixed::all`), less the ones the shared code or a row says finished: a constant property each, named after its group and variant
//! (`app::Fixed::Quit` is `Words.appQuit`), its value the message in KDE's form. A test, since only Rust can list
//! the enum: it fails while `words.rs` is not what it gives, and with `UPDATE_WORDS` set prints it between two marks
//! for `scripts/i18n/words.sh`, which writes it (a frontend reads no file, `scripts/check/boundary.sh`).

use std::fmt::Write as _;

/// The lines around the bridge that `scripts/i18n/words.sh` cuts it out by.
const BEGIN: &str = "// BEGIN words.rs";
const END: &str = "// END words.rs";
/// Clippy's `too-many-lines-threshold` in `clippy.toml`.
const TOO_MANY_LINES: usize = 100;
use usbguard_gui_core::text::pages::{Fixed, GROUPS, app, devices, guide, ports_settings, presets};

/// The words the shared code hands the QML finished, so no page names them and they have no property: a banner's text
/// and a choice's hint (`variant.rs`), what a guide page says with its commands (`PolicySetup.explained`), which rules
/// an interrupted change left live (`PolicySetup.pending`), what the Rules page says in place of its list (`RulesModel.statusText`), the warning of a port's kind (`portKinds`), the note of the
/// screen lock's option (`AppSettings.lockNote`), the title and the word of the button of a question the session asks
/// before a change (`SessionQuestion.title`, `SessionQuestion.confirm`), the facts in the line of
/// a rule (`RulesModel`'s `details`) and of a port (`facts` of a port in `variant.rs`), the line of the list of layouts
/// while there is none (`choices`), what the Presets page waits for (`PresetLibrary.busyText`), why a change of the
/// protection state changed nothing (`DaemonConnection.protectFinished`), what a saved rule text means for the rules
/// in use (`PresetRules.edited`), the targets Change to offers (`PresetRules`' `targets`), the lines of the Apply and
/// Save reviews and of the broad rules (`ActivePreset.reviewLines`, `PresetLibrary.saveReview`, `saveAllReview` and
/// `importedBroad`), and what the dialogs of the Ports page and the preset names say (`port_details`,
/// `layout_dialog`, `PresetLibrary.nameDialog`, `Outline`'s `unplacedTitle`, a port's `sideChoices` and `moves`).
const SAID_FINISHED: [Fixed; 117] = [
    Fixed::App(app::Fixed::NoProtected),
    Fixed::App(app::Fixed::BroadBare),
    Fixed::App(app::Fixed::BroadInterfaceOnly),
    Fixed::App(app::Fixed::BroadNoId),
    Fixed::App(app::Fixed::BroadCondition),
    Fixed::App(app::Fixed::BroadUnappliable),
    Fixed::App(app::Fixed::BroadInPolicy),
    Fixed::Presets(presets::Fixed::ImportedBroad),
    Fixed::Presets(presets::Fixed::BroadBeforeApply),
    Fixed::Presets(presets::Fixed::RemovesEverything),
    Fixed::Presets(presets::Fixed::SaveNew),
    Fixed::Presets(presets::Fixed::SaveChanged),
    Fixed::App(app::Fixed::LockedBanner),
    Fixed::App(app::Fixed::PausedBanner),
    Fixed::App(app::Fixed::PausedNoHelper),
    Fixed::App(app::Fixed::CustomBanner),
    Fixed::App(app::Fixed::CustomNoProtected),
    Fixed::App(app::Fixed::Connecting),
    Fixed::App(app::Fixed::NotRunning),
    Fixed::App(app::Fixed::NotInstalled),
    Fixed::App(app::Fixed::ReadsDenied),
    Fixed::App(app::Fixed::NoAnswer),
    Fixed::App(app::Fixed::NotChangedDenied),
    Fixed::App(app::Fixed::NotChangedNotRunning),
    Fixed::App(app::Fixed::NotChangedBusy),
    Fixed::App(app::Fixed::NotChangedNoHelper),
    Fixed::Devices(devices::Fixed::RulesNotConnected),
    Fixed::Devices(devices::Fixed::LoadingRules),
    Fixed::Devices(devices::Fixed::NoRules),
    Fixed::Devices(devices::Fixed::NoRulesExplained),
    Fixed::Devices(devices::Fixed::UnderCondition),
    Fixed::Presets(presets::Fixed::ReadingDevices),
    Fixed::Presets(presets::Fixed::Working),
    Fixed::Presets(presets::Fixed::ReadingSaved),
    Fixed::PortsSettings(ports_settings::Fixed::Internal),
    Fixed::PortsSettings(ports_settings::Fixed::OnHub),
    Fixed::PortsSettings(ports_settings::Fixed::Hidden),
    Fixed::PortsSettings(ports_settings::Fixed::Usb3),
    Fixed::PortsSettings(ports_settings::Fixed::AsTheFirmwareSays),
    Fixed::PortsSettings(ports_settings::Fixed::KeyboardWarning),
    Fixed::PortsSettings(ports_settings::Fixed::LockUnavailable),
    Fixed::PortsSettings(ports_settings::Fixed::LockHelperOld),
    Fixed::PortsSettings(ports_settings::Fixed::LockNote),
    Fixed::Guide(guide::Fixed::InstallTitle),
    Fixed::Guide(guide::Fixed::NotInstalled),
    Fixed::Guide(guide::Fixed::NotInstalledText),
    Fixed::Guide(guide::Fixed::Fedora),
    Fixed::Guide(guide::Fixed::DebianUbuntu),
    Fixed::Guide(guide::Fixed::Arch),
    Fixed::Guide(guide::Fixed::StartTitle),
    Fixed::Guide(guide::Fixed::NotRunning),
    Fixed::Guide(guide::Fixed::NotRunningText),
    Fixed::Guide(guide::Fixed::CreateThenStart),
    Fixed::Guide(guide::Fixed::WhenDone),
    Fixed::Guide(guide::Fixed::UpdateTitle),
    Fixed::Guide(guide::Fixed::Incompatible),
    Fixed::Guide(guide::Fixed::IncompatibleText),
    Fixed::Guide(guide::Fixed::ShowVersion),
    Fixed::Guide(guide::Fixed::AllowReadingTitle),
    Fixed::Guide(guide::Fixed::ReadsDenied),
    Fixed::Guide(guide::Fixed::ReadsDeniedText),
    Fixed::Guide(guide::Fixed::AllowReading),
    Fixed::Guide(guide::Fixed::StillOld),
    Fixed::Guide(guide::Fixed::AtTarget),
    Fixed::Guide(guide::Fixed::Mixed),
    Fixed::Presets(presets::Fixed::Allow),
    Fixed::Presets(presets::Fixed::Block),
    Fixed::Presets(presets::Fixed::Reject),
    Fixed::Presets(presets::Fixed::SavedActive),
    Fixed::Presets(presets::Fixed::SavedInactive),
    Fixed::Presets(presets::Fixed::DeleteAnyway),
    Fixed::Presets(presets::Fixed::EnableAnyway),
    Fixed::Presets(presets::Fixed::DisableAnyway),
    Fixed::Presets(presets::Fixed::MoveAnyway),
    Fixed::Presets(presets::Fixed::ChangeAnyway),
    Fixed::Presets(presets::Fixed::SaveAnyway),
    Fixed::PortsSettings(ports_settings::Fixed::WriteAnyway),
    Fixed::App(app::Fixed::LockedTitle),
    Fixed::App(app::Fixed::LockAnyway),
    Fixed::Devices(devices::Fixed::BlockAnyway),
    Fixed::Devices(devices::Fixed::DeleteAnyway),
    Fixed::Guide(guide::Fixed::ContinueAnyway),
    Fixed::Presets(presets::Fixed::Apply),
    Fixed::Presets(presets::Fixed::ApplyAnyway),
    Fixed::PortsSettings(ports_settings::Fixed::BlockEverything),
    Fixed::PortsSettings(ports_settings::Fixed::Create),
    Fixed::PortsSettings(ports_settings::Fixed::DuplicateLayoutTitle),
    Fixed::PortsSettings(ports_settings::Fixed::MoveDown),
    Fixed::PortsSettings(ports_settings::Fixed::MoveLeft),
    Fixed::PortsSettings(ports_settings::Fixed::MoveRight),
    Fixed::PortsSettings(ports_settings::Fixed::MoveUp),
    Fixed::PortsSettings(ports_settings::Fixed::NewLayoutHint),
    Fixed::PortsSettings(ports_settings::Fixed::NewLayoutTitle),
    Fixed::PortsSettings(ports_settings::Fixed::NoActivePreset),
    Fixed::PortsSettings(ports_settings::Fixed::NoFirmwareSide),
    Fixed::PortsSettings(ports_settings::Fixed::NoTemplate),
    Fixed::PortsSettings(ports_settings::Fixed::OnlyDevices),
    Fixed::PortsSettings(ports_settings::Fixed::OnlyKind),
    Fixed::PortsSettings(ports_settings::Fixed::OtherPorts),
    Fixed::PortsSettings(ports_settings::Fixed::Regenerate),
    Fixed::PortsSettings(ports_settings::Fixed::RemoveTemplate),
    Fixed::PortsSettings(ports_settings::Fixed::Rename),
    Fixed::PortsSettings(ports_settings::Fixed::RenameLayoutHint),
    Fixed::PortsSettings(ports_settings::Fixed::RenameLayoutTitle),
    Fixed::PortsSettings(ports_settings::Fixed::TemplateStale),
    Fixed::Presets(presets::Fixed::Create),
    Fixed::Presets(presets::Fixed::DefaultCurrent),
    Fixed::Presets(presets::Fixed::DefaultGenerated),
    Fixed::Presets(presets::Fixed::Duplicate),
    Fixed::Presets(presets::Fixed::DuplicateTitle),
    Fixed::Presets(presets::Fixed::Generate),
    Fixed::Presets(presets::Fixed::GenerateExplained),
    Fixed::Presets(presets::Fixed::GenerateTitle),
    Fixed::Presets(presets::Fixed::NewTitle),
    Fixed::Presets(presets::Fixed::Rename),
    Fixed::Presets(presets::Fixed::RenameTitle),
    Fixed::Presets(presets::Fixed::SaveLiveTitle),
];

/// The words core says as what heads a row and as how a sentence names a device or a rule (`RowText`), which a model
/// hands the QML finished: no page names them either.
const SAID_BY_A_ROW: [Fixed; 10] = [
    Fixed::Devices(devices::Fixed::UnnamedDevice),
    Fixed::Devices(devices::Fixed::UnreadableDevice),
    Fixed::Devices(devices::Fixed::ThisRule),
    Fixed::Presets(presets::Fixed::ThisRule),
    Fixed::Devices(devices::Fixed::RuleNotUnderstood),
    Fixed::Devices(devices::Fixed::EveryDevice),
    Fixed::Devices(devices::Fixed::MatchingDevices),
    Fixed::Presets(presets::Fixed::EveryDevice),
    Fixed::Presets(presets::Fixed::MatchingDevices),
    Fixed::Guide(guide::Fixed::UnnamedDevice),
];

/// `ports_settings` as `PortsSettings`.
fn camel(snake: &str) -> String {
    snake
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect()
}

/// `PortsSettings` as `ports_settings`.
fn snake(camel: &str) -> String {
    let mut out = String::new();
    for (index, c) in camel.chars().enumerate() {
        if c.is_uppercase() && index > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// The QML name, the Rust field and the path of each message, in core's order.
fn names() -> Vec<(String, String, String, &'static str)> {
    Fixed::all()
        .into_iter()
        .filter(|fixed| !SAID_FINISHED.contains(fixed))
        .filter(|fixed| !SAID_BY_A_ROW.contains(fixed))
        .map(|fixed| {
            let (group, variant) = fixed.name();
            let property = format!("{}{variant}", camel(group));
            let property = property.chars().next().map_or_else(String::new, |first| {
                first
                    .to_lowercase()
                    .chain(property.chars().skip(1))
                    .collect()
            });
            let field = format!("{group}_{}", snake(variant));
            let path = format!("Fixed::{}(pages::{group}::Fixed::{variant})", camel(group));
            (property, field, path, group)
        })
        .collect()
}

/// The lines of each group after a comment that names it, every group's even when it has none, so that two groups'
/// additions are never next to each other.
fn by_group(
    out: &mut String,
    names: &[(String, String, String, &str)],
    indent: &str,
    line: impl Fn(&(String, String, String, &str)) -> String,
) {
    for group in GROUPS {
        let _ = writeln!(out, "{indent}// {group}");
        for name in names.iter().filter(|name| name.3 == group) {
            let _ = writeln!(out, "{indent}{}", line(name));
        }
    }
}

fn generate() -> String {
    let names = names();
    let mut out = String::from(
        "//! Generated by `words_bridge.rs` from core's page messages without values: do not edit. After adding one, run\n\
         //! `sh scripts/dev/box sh scripts/i18n/words.sh`.\n\
         //!\n\
         //! `Words`: a constant property for each message, named after its group and variant (`app::Fixed::Quit` is\n\
         //! `Words.appQuit`), the message in KDE's form (ADR 0026), so `qmllint` fails on a name that does not exist.\n\n\
         use cxx_qt_lib::QString;\n",
    );
    out.push_str(
        "use usbguard_gui_core::text::Message;\n\
         use usbguard_gui_core::text::pages::{self, Fixed};\n\n\
         #[cxx_qt::bridge]\n\
         mod ffi {\n    \
         unsafe extern \"C++\" {\n        \
         include!(\"cxx-qt-lib/qstring.h\");\n        \
         type QString = cxx_qt_lib::QString;\n    \
         }\n\n    \
         extern \"RustQt\" {\n        \
         /// Core's words without values, in KDE's form, one property each.\n        \
         #[qobject]\n        \
         #[qml_element]\n        \
         #[qml_singleton]\n",
    );
    by_group(&mut out, &names, "        ", |(property, field, ..)| {
        format!("#[qproperty(QString, {field}, cxx_name = \"{property}\", READ, CONSTANT)]")
    });
    out.push_str("        type Words = super::WordsRust;\n    }\n}\n\n");
    // why: clippy reads fields that all start with one group's name as a redundant prefix, which they are only while one
    // group has messages
    if names
        .iter()
        .all(|name| name.3 == names.first().map_or("", |first| first.3))
    {
        out.push_str(
            "#[expect(\n    clippy::struct_field_names,\n    reason = \"a field is named after its group, and one group has messages so far\"\n)]\n",
        );
    }
    out.push_str("pub struct WordsRust {\n");
    by_group(&mut out, &names, "    ", |(_, field, ..)| {
        format!("{field}: QString,")
    });
    out.push_str("}\n\nimpl Default for WordsRust {\n");
    // why: the constructor is a line per message, which clippy counts as a long function once there are as many as
    // its threshold (clippy.toml), less the two lines of `Self {` and `}`
    if names.len() + 2 > TOO_MANY_LINES {
        out.push_str(
            "    #[expect(\n        clippy::too_many_lines,\n        reason = \"a line per message, generated\"\n    )]\n",
        );
    }
    out.push_str("    fn default() -> Self {\n        Self {\n");
    by_group(&mut out, &names, "            ", |(_, field, path, _)| {
        format!("{field}: say({path}),")
    });
    out.push_str(
        "        }\n    }\n}\n\n\
         fn say(fixed: Fixed) -> QString {\n    \
         QString::from(crate::text::show(&Message::Fixed(fixed)).as_str())\n\
         }\n",
    );
    out
}

#[test]
fn words_rs_is_what_core_s_messages_give() {
    let wanted = generate();
    if std::env::var_os("UPDATE_WORDS").is_some() {
        print!("{BEGIN}\n{wanted}{END}\n");
        return;
    }
    assert!(
        include_str!("words.rs") == wanted,
        "words.rs is out of date: run sh scripts/dev/box sh scripts/i18n/words.sh"
    );
}

#[test]
fn every_message_has_a_name_of_its_own() {
    let mut properties: Vec<String> = names().into_iter().map(|n| n.0).collect();
    let count = properties.len();
    properties.sort();
    properties.dedup();
    assert_eq!(properties.len(), count);
}
