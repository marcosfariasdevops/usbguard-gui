//! The text module against catalogs built here, in two languages with different plural rules.
#![cfg(feature = "catalog")]

use super::mo::build;
use super::{Entry, Role, Shown, Text, placeholders, render, title_case, tr, trn};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The tags `scripts/check/i18n.sh` holds to a mnemonic, read from its `MNEMONIC_TAGS` line.
fn checked_mnemonic_tags() -> Vec<String> {
    let script = include_str!("../../../../scripts/check/i18n.sh");
    let line = script
        .lines()
        .find_map(|line| line.strip_prefix("MNEMONIC_TAGS = "))
        .unwrap_or_default();
    line.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

#[test]
fn paused_words_count_the_minutes_and_say_when_it_ended_late() {
    use super::Message;
    let english = Text::english();
    let quit = |minutes, background| {
        english
            .show(&Message::QuitExplained {
                minutes,
                background,
            })
            .text
    };
    assert!(quit(1, true).contains("in 1 minute."), "{}", quit(1, true));
    assert!(quit(5, true).contains("in 5 minutes."), "{}", quit(5, true));
    // only the app that runs in the background says the notifications stop
    for minutes in [0, 5] {
        assert!(quit(minutes, true).contains("no notifications"));
        assert!(!quit(minutes, false).contains("no notifications"));
        assert!(quit(minutes, false).contains("keeps sending the notifications"));
    }
    let ended = |late| english.show(&Message::PausedEnded { late }).text;
    assert!(ended(true).starts_with("Paused ended while the app was not running."));
    assert_eq!(
        ended(false),
        "Devices that no rule matches are blocked again."
    );
}

#[test]
fn the_i18n_check_and_the_roles_agree_on_which_tags_take_a_mnemonic() {
    let checked = checked_mnemonic_tags();
    assert!(!checked.is_empty(), "no MNEMONIC_TAGS line in i18n.sh");
    let tags = [
        "@action",
        "@action:button",
        "@action:inmenu",
        "@action:intoolbar",
        "@option:check",
        "@option:switch",
        "@option:radio",
        "@option:combobox",
        "@option:slider",
        "@title",
        "@title:window",
        "@title:group",
        "@title:notification",
        "@info",
        "@info:tooltip",
        "@info:placeholder",
        "@item",
        "@item:inlistbox",
        "@label",
        "@label:",
    ];
    for tag in tags {
        let takes = Role::of_context(tag).is_some_and(Role::takes_mnemonic);
        assert_eq!(checked.iter().any(|t| t == tag), takes, "{tag}");
    }
    for tag in ["@label:textbox", "@label:chooser", "@label:spinbox"] {
        assert!(
            Role::of_context(tag).is_some_and(Role::takes_mnemonic),
            "{tag}"
        );
    }
}

const GERMAN: &str =
    "Content-Type: text/plain; charset=UTF-8\nPlural-Forms: nplurals=2; plural=(n != 1);\n";
const POLISH: &str = "Content-Type: text/plain; charset=UTF-8\nPlural-Forms: nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);\n";

const NOT_CHANGED: &str = "“{device}” was not changed: USBGuard is not running.";
const SAVED: (&str, &str) = ("{count} preset is saved.", "{count} presets are saved.");
const REMOVED: (&str, &str) = (
    "{count} rule of “{preset}” is removed.",
    "{count} rules of “{preset}” are removed.",
);

/// A directory of its own under the system's temporary one, holding `<lang>/LC_MESSAGES/usbguard-gui.mo` for each
/// catalog given.
fn directory(catalogs: &[(&str, Vec<u8>)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "usbguard-gui-text-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    for (language, bytes) in catalogs {
        let messages = dir.join(language).join("LC_MESSAGES");
        std::fs::create_dir_all(&messages).unwrap();
        std::fs::write(messages.join("usbguard-gui.mo"), bytes).unwrap();
    }
    dir
}

fn german() -> Vec<u8> {
    build(
        GERMAN,
        &[
            (
                "@info",
                NOT_CHANGED,
                "",
                &["„{device}“ wurde nicht geändert: Der USBGuard-Dienst läuft nicht."],
            ),
            (
                "@info",
                SAVED.0,
                SAVED.1,
                &[
                    "{count} Voreinstellung wurde gespeichert.",
                    "{count} Voreinstellungen wurden gespeichert.",
                ],
            ),
            (
                "@info",
                REMOVED.0,
                REMOVED.1,
                &[
                    "Eine Regel von „{preset}“ wurde entfernt.",
                    "{count} Regeln von „{preset}“ wurden entfernt.",
                ],
            ),
            ("@action:button", "_Block", "", &["_Sperren"]),
            ("@action:button", "_Allow", "", &["Zulassen"]),
            ("@info", "Hello {device}", "", &["Hallo {gerät}"]),
            ("@info", "Hello {name}", "", &["Hallo"]),
        ],
    )
}

fn polish() -> Vec<u8> {
    build(
        POLISH,
        &[
            (
                "@info",
                NOT_CHANGED,
                "",
                &["Nie zmieniono „{device}”: usługa USBGuard nie działa."],
            ),
            (
                "@info",
                SAVED.0,
                SAVED.1,
                &[
                    "Zapisano {count} ustawienie.",
                    "Zapisano {count} ustawienia.",
                    "Zapisano {count} ustawień.",
                ],
            ),
        ],
    )
}

fn text(languages: &[&str]) -> Text {
    let dir = directory(&[("de", german()), ("pl", polish())]);
    Text::load(
        languages.iter().map(|l| (*l).to_owned()).collect(),
        &[PathBuf::from("/nonexistent"), dir],
    )
}

fn shown(text: &Text, entry: &Entry) -> String {
    text.finish(entry).text
}

#[test]
fn fills_named_placeholders_after_translation_in_each_language() {
    let entry = tr("@info", NOT_CHANGED).with("device", "Stick {count} _X");
    assert_eq!(
        shown(&text(&["de"]), &entry),
        "„Stick {count} _X“ wurde nicht geändert: Der USBGuard-Dienst läuft nicht."
    );
    assert_eq!(
        shown(&text(&["pl"]), &entry),
        "Nie zmieniono „Stick {count} _X”: usługa USBGuard nie działa."
    );
    assert_eq!(
        shown(&Text::english(), &entry),
        "“Stick {count} _X” was not changed: USBGuard is not running."
    );
}

#[test]
fn picks_the_plural_form_by_each_languages_rule() {
    let saved = |n| trn("@info", SAVED.0, SAVED.1, n);
    let polish = text(&["pl"]);
    let forms: Vec<String> = [1, 3, 5, 22, 25]
        .into_iter()
        .map(|n| shown(&polish, &saved(n)))
        .collect();
    assert_eq!(
        forms,
        [
            "Zapisano 1 ustawienie.",
            "Zapisano 3 ustawienia.",
            "Zapisano 5 ustawień.",
            "Zapisano 22 ustawienia.",
            "Zapisano 25 ustawień."
        ]
    );
    let german = text(&["de"]);
    assert_eq!(
        shown(&german, &saved(1)),
        "1 Voreinstellung wurde gespeichert."
    );
    assert_eq!(
        shown(&german, &saved(0)),
        "0 Voreinstellungen wurden gespeichert."
    );
    assert_eq!(shown(&Text::english(), &saved(1)), "1 preset is saved.");
    assert_eq!(shown(&Text::english(), &saved(2)), "2 presets are saved.");
}

#[test]
fn a_plural_form_may_leave_out_the_count_but_nothing_else() {
    let removed = |n| trn("@info", REMOVED.0, REMOVED.1, n).with("preset", "Home");
    let german = text(&["de"]);
    assert_eq!(
        shown(&german, &removed(1)),
        "Eine Regel von „Home“ wurde entfernt."
    );
    assert_eq!(
        shown(&german, &removed(4)),
        "4 Regeln von „Home“ wurden entfernt."
    );
    // a translation with a name the message lacks, or without one it has, is not used
    assert_eq!(
        shown(
            &german,
            &tr("@info", "Hello {device}").with("device", "Stick")
        ),
        "Hello Stick"
    );
    assert_eq!(
        shown(&german, &tr("@info", "Hello {name}").with("name", "Stick")),
        "Hello Stick"
    );
}

#[test]
fn falls_back_language_by_language_then_to_english() {
    let both = text(&["pl", "de"]);
    let removed = trn("@info", REMOVED.0, REMOVED.1, 2).with("preset", "Home");
    assert_eq!(
        shown(&both, &removed),
        "2 Regeln von „Home“ wurden entfernt."
    );
    assert!(!both.finish(&tr("@info", "Untranslated")).translated);
    assert_eq!(text(&["fr"]).languages(), ["fr"]);
    assert_eq!(
        shown(&text(&["fr"]), &tr("@info", "Untranslated")),
        "Untranslated"
    );
}

#[test]
fn reports_the_mnemonic_and_keeps_a_translation_only_with_one() {
    let german = text(&["de"]);
    assert_eq!(
        german.finish(&tr("@action:button", "_Block")),
        Shown {
            text: "Sperren".into(),
            role: Role::Button,
            mnemonic: Some(0),
            translated: true,
            asks: false,
            filled: vec![]
        }
    );
    // the translation lost its mnemonic, so the English is shown
    assert_eq!(german.finish(&tr("@action:button", "_Allow")).text, "Allow");
    assert_eq!(
        render("Save _All", &[], true),
        ("Save All".into(), Some(5), vec![])
    );
    assert_eq!(
        render("snake__case _Now", &[], true),
        ("snake_case Now".into(), Some(11), vec![])
    );
    assert_eq!(
        render("_Name {x}", &[("x", "_y".into(), true)], false),
        ("_Name _y".into(), None, vec![Range { start: 6, end: 8 }])
    );
    assert_eq!(
        render("{{literal}} {missing} }}", &[], false),
        ("{literal} {missing} }".into(), None, vec![])
    );
}

#[test]
fn every_context_names_a_role() {
    let cases = [
        ("@title", Role::Title),
        ("@title:window", Role::Title),
        ("@title:group", Role::Heading),
        ("@title:notification", Role::NotificationTitle),
        ("@action:button", Role::Button),
        ("@action:inmenu", Role::MenuItem),
        ("@label:textbox", Role::FormLabel),
        ("@label kind of USB device", Role::Sentence),
        ("@option:check", Role::Option),
        ("@info:placeholder", Role::Placeholder),
        ("@info:tooltip", Role::Tooltip),
        ("@info %1 is", Role::Sentence),
        ("@item", Role::Sentence),
    ];
    for (context, role) in cases {
        assert_eq!(Role::of_context(context), Some(role), "{context}");
    }
    assert_eq!(Role::of_context("info"), None);
    assert_eq!(Role::of_context("@option"), None);
    for message in super::message::samples() {
        let entry = message.entry();
        assert!(
            Role::of_context(entry.context).is_some(),
            "{message:?}: {}",
            entry.context
        );
        assert!(
            entry.context.contains(' ') || entry.values.is_empty(),
            "{message:?}: say what its placeholders stand for"
        );
        let names = entry.names();
        let filled: Vec<&str> = entry.values.iter().map(|(n, _)| *n).collect();
        assert!(
            names.iter().all(|n| filled.contains(&n.as_str())),
            "{message:?}: a placeholder without a value"
        );
    }
}

#[test]
fn a_value_can_be_another_message_finished_in_the_same_language() {
    use super::Message;
    use crate::devices::Kind;
    let kinds = Message::DeviceKinds {
        kind: Kind::Keyboard,
        also: vec![Kind::Storage, Kind::Audio],
    };
    assert_eq!(
        Text::english().show(&kinds).text,
        "Keyboard, also Storage, Audio"
    );
    let dir = directory(&[(
        "de",
        build(
            GERMAN,
            &[
                ("@label kind of USB device", "Keyboard", "", &["Tastatur"]),
                ("@label kind of USB device", "Storage", "", &["Speicher"]),
                (
                    "@info what separates the items of a list in running text",
                    ", ",
                    "",
                    &[" und "],
                ),
                (
                    "@info {kind} is the kind of device, {also} a list of more kinds",
                    "{kind}, also {also}",
                    "",
                    &["{kind}, auch {also}"],
                ),
            ],
        ),
    )]);
    let german = Text::load(vec!["de".into()], &[dir]);
    assert_eq!(
        german.show(&kinds).text,
        "Tastatur, auch Speicher und Audio"
    );
}

/// What `scripts/i18n/pseudo.sh` makes of an English message: accented vowels between brackets, placeholders kept.
fn pseudo(english: &str) -> String {
    let mut out = String::from("⟦");
    let mut in_name = false;
    for c in english.chars() {
        in_name = (in_name || c == '{') && c != '}';
        out.push(match c {
            'a' if !in_name => 'á',
            'e' if !in_name => 'é',
            'o' if !in_name => 'ö',
            _ => c,
        });
    }
    out.push('⟧');
    out
}

#[test]
fn a_pseudo_translation_shows_in_an_error_a_kind_and_a_lockout_warning() {
    use super::Message;
    use crate::devices::Kind;
    use crate::guard::Certainty;
    let messages = [
        Message::ApplyNotRunning,
        Message::DeviceKind(Kind::Keyboard),
        Message::LockoutBlockWhy {
            certainty: Certainty::Certain,
            device: Box::new(super::RowText::Own("Stick {count}".into())),
        },
    ];
    let entries: Vec<Entry> = messages.iter().map(Message::entry).collect();
    let forms: Vec<[String; 1]> = entries.iter().map(|e| [pseudo(e.id)]).collect();
    let forms: Vec<[&str; 1]> = forms.iter().map(|[f]| [f.as_str()]).collect();
    let rows: Vec<(&str, &str, &str, &[&str])> = entries
        .iter()
        .zip(&forms)
        .map(|(e, f)| (e.context, e.id, "", f.as_slice()))
        .collect();
    let dir = directory(&[("qps", build(GERMAN, &rows))]);
    let shown = Text::load(vec!["qps".into()], &[dir]);
    let texts: Vec<String> = messages.iter().map(|m| shown.show(m).text).collect();
    assert_eq!(
        texts[0],
        "⟦Nöt áppliéd: thé USBGuárd sérvicé is nöt running.⟧"
    );
    assert_eq!(texts[1], "⟦Kéyböárd⟧");
    assert!(
        texts[2].starts_with("⟦Blöcking “Stick {count}” léávés nö kéyböárd"),
        "{}",
        texts[2]
    );
}

#[test]
fn reads_placeholders() {
    assert_eq!(
        placeholders("{a} and {b} {{c}} {a} {} {not a name}"),
        ["a", "b"]
    );
}

#[test]
fn title_case_is_for_english() {
    assert_eq!(title_case("allow always"), "Allow Always");
    assert_eq!(
        title_case("end paused for the USB devices"),
        "End Paused for the USB Devices"
    );
    assert_eq!(title_case("save into preset"), "Save into Preset");
    assert_eq!(title_case("open in USBGuard"), "Open in USBGuard");
    assert_eq!(
        title_case("delete the rule for your only keyboard or mouse?"),
        "Delete the Rule for Your Only Keyboard or Mouse?"
    );
    assert_eq!(
        title_case("Save rules that stop every keyboard and mouse?"),
        "Save Rules That Stop Every Keyboard and Mouse?"
    );
}

#[test]
fn title_case_leaves_the_filled_values_alone() {
    let english = Text::english();
    let shown = english.finish(
        &tr(
            "@title {preset} is the name of a preset",
            "rules of “{preset}” for {kind}",
        )
        .with("preset", "home dock")
        .with(
            "kind",
            super::Message::DeviceKind(crate::devices::Kind::Keyboard),
        ),
    );
    assert_eq!(shown.filled, vec![Range { start: 10, end: 19 }]);
    assert_eq!(shown.title_case(), "Rules of “home dock” for Keyboard");
    let shown = english.finish(&tr("@title", "{name} and the rest").with("name", "a b"));
    assert_eq!(shown.title_case(), "a b and the Rest");
}
