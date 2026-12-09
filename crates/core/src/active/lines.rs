//! A review as the lines a frontend shows: the sections of the Apply review and of the Save reviews, each finished
//! and present only when it shows, so a frontend binds them and decides nothing about which appear.

use super::{Diff, HeldBack, Review};
use crate::rule::{Broad, BroadRule};
use crate::text::Message;
use crate::text::pages::{
    Fixed,
    app::{Fixed as AppFixed, Page as AppPage},
    presets::{Fixed as PresetsFixed, Page as PresetsPage},
};

/// The rules a change adds, removes or moves, under a heading with their number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeList {
    pub heading: Message,
    /// One rule per entry, as the daemon lists it.
    pub rules: Vec<String>,
}

/// One broad rule: why it is broad and, when the live policy has it already, that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadLine {
    pub rule: String,
    /// "Already in the policy", when it is.
    pub in_policy: Option<Message>,
    /// The reasons, as sentences one after the other.
    pub why: Message,
}

/// The broad rules among some rules, shown apart: a heading, what to do about them, each rule and, when the list was
/// cut short, how many are not listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadLines {
    pub heading: Message,
    pub intro: Message,
    pub rules: Vec<BroadLine>,
    /// "and N more", when `rules` leaves some out.
    pub more: Option<Message>,
}

/// What the Apply review shows, in order. A section that does not show is `None` or empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewLines {
    /// The devices that would stop working.
    pub lockout: Option<Message>,
    /// The devices the change leaves as they are, a line per reason that has some.
    pub held: Vec<Message>,
    pub broad: Option<BroadLines>,
    /// The lists of rules the change adds, removes and moves, the ones that are not empty.
    pub changes: Vec<ChangeList>,
    /// The note that every rule `USBGuard` has that the preset lacks goes, when the change removes rules.
    pub removes_everything: Option<Message>,
}

fn presets_fixed(fixed: PresetsFixed) -> Message {
    Message::Fixed(Fixed::Presets(fixed))
}

fn presets_page(page: PresetsPage) -> Message {
    Message::Page(crate::text::pages::Page::Presets(page))
}

fn app_page(page: AppPage) -> Message {
    Message::Page(crate::text::pages::Page::App(page))
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Why a rule is broad, in a sentence.
fn reason(kind: Broad) -> Message {
    Message::Fixed(Fixed::App(match kind {
        Broad::Bare => AppFixed::BroadBare,
        Broad::InterfaceOnly => AppFixed::BroadInterfaceOnly,
        Broad::NoId => AppFixed::BroadNoId,
        Broad::Condition => AppFixed::BroadCondition,
        Broad::Unappliable => AppFixed::BroadUnappliable,
    }))
}

impl Diff {
    /// The lists a review shows under a heading each: the rules added, removed and moved, leaving out the empty ones.
    #[must_use]
    pub fn lists(&self) -> Vec<ChangeList> {
        let make = |rules: &Vec<String>, heading: fn(u64) -> PresetsPage| ChangeList {
            heading: presets_page(heading(count(rules.len()))),
            rules: rules.clone(),
        };
        [
            (
                &self.added,
                (|count| PresetsPage::RulesAdded { count }) as fn(u64) -> PresetsPage,
            ),
            (&self.removed, |count| PresetsPage::RulesRemoved { count }),
            (&self.moved, |count| PresetsPage::RulesMoved { count }),
        ]
        .into_iter()
        .filter(|(rules, _)| !rules.is_empty())
        .map(|(rules, heading)| make(rules, heading))
        .collect()
    }
}

impl BroadLines {
    /// The lines for `rules`, `intro` under the heading; `limit` > 0 lists only that many rules and counts the rest.
    /// `None` for no broad rule.
    #[must_use]
    pub fn of(rules: &[BroadRule], intro: PresetsFixed, limit: usize) -> Option<Self> {
        if rules.is_empty() {
            return None;
        }
        let shown = if limit > 0 {
            limit.min(rules.len())
        } else {
            rules.len()
        };
        Some(Self {
            heading: app_page(AppPage::BroadRules {
                count: count(rules.len()),
            }),
            intro: presets_fixed(intro),
            rules: rules
                .iter()
                .take(shown)
                .map(|rule| BroadLine {
                    rule: rule.rule.clone(),
                    in_policy: rule
                        .live
                        .then_some(Message::Fixed(Fixed::App(AppFixed::BroadInPolicy))),
                    why: app_page(AppPage::Sentences {
                        parts: rule.kinds.iter().copied().map(reason).collect(),
                    }),
                })
                .collect(),
            more: (rules.len() > shown).then(|| {
                app_page(AppPage::BroadRulesMore {
                    count: count(rules.len() - shown),
                })
            }),
        })
    }
}

impl BroadLines {
    /// The broad rules of a preset just imported: the first few, the rest counted.
    #[must_use]
    pub fn imported(rules: &[BroadRule]) -> Option<Self> {
        Self::of(rules, PresetsFixed::ImportedBroad, 5)
    }
}

impl HeldBack {
    /// A line for each reason that holds devices back, with their names.
    #[must_use]
    pub fn lines(&self) -> Vec<Message> {
        [
            (!self.hub.is_empty()).then(|| PresetsPage::HeldHub {
                names: self.hub.clone(),
            }),
            (!self.condition.is_empty()).then(|| PresetsPage::HeldCondition {
                names: self.condition.clone(),
            }),
            (!self.unapplicable.is_empty()).then(|| PresetsPage::HeldUnapplicable {
                names: self.unapplicable.clone(),
            }),
        ]
        .into_iter()
        .flatten()
        .map(presets_page)
        .collect()
    }
}

impl Review {
    /// The sections the Apply review shows.
    #[must_use]
    pub fn lines(&self) -> ReviewLines {
        ReviewLines {
            lockout: Message::apply_warning(self.lockout.as_deref()),
            held: self.held_back.lines(),
            broad: BroadLines::of(&self.broad, PresetsFixed::BroadBeforeApply, 0),
            changes: self.diff.lists(),
            removes_everything: (!self.diff.removed.is_empty())
                .then(|| presets_fixed(PresetsFixed::RemovesEverything)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Text;

    fn say(message: &Message) -> String {
        Text::english().show(message).text
    }

    fn broad(rule: &str, kinds: &[Broad], live: bool) -> BroadRule {
        BroadRule {
            rule: rule.into(),
            kinds: kinds.to_vec(),
            live,
        }
    }

    fn review(diff: Diff, held_back: HeldBack, broad: Vec<BroadRule>) -> Review {
        Review {
            diff,
            prompts: 1,
            lockout: None,
            held_back,
            broad,
        }
    }

    #[test]
    fn only_the_lists_with_rules_show_each_under_its_heading() {
        let diff = Diff {
            added: vec!["allow a".into(), "allow b".into()],
            removed: vec![],
            moved: vec!["allow c".into()],
        };
        let lists = diff.lists();
        assert_eq!(
            lists
                .iter()
                .map(|list| (say(&list.heading), list.rules.len()))
                .collect::<Vec<_>>(),
            [
                ("2 rules added".to_owned(), 2),
                ("1 rule moved".to_owned(), 1)
            ]
        );
        assert_eq!(Diff::default().lists(), []);
    }

    #[test]
    fn a_broad_rule_says_why_in_sentences_one_after_the_other_and_the_rest_is_counted() {
        let rules = [
            broad("allow", &[Broad::Bare, Broad::NoId], true),
            broad(
                "allow with-interface 03:*:*",
                &[Broad::InterfaceOnly],
                false,
            ),
            broad(
                "allow with-interface 08:*:*",
                &[Broad::InterfaceOnly],
                false,
            ),
        ];
        let lines = BroadLines::of(&rules, PresetsFixed::BroadBeforeApply, 2).expect("broad rules");
        assert_eq!(say(&lines.heading), "3 broad rules");
        assert_eq!(lines.rules.len(), 2);
        let first = &lines.rules[0];
        assert!(first.in_policy.is_some());
        assert_eq!(
            say(&first.why),
            format!(
                "{} {}",
                say(&reason(Broad::Bare)),
                say(&reason(Broad::NoId))
            )
        );
        assert_eq!(say(&lines.rules[1].why), say(&reason(Broad::InterfaceOnly)));
        assert!(lines.rules[1].in_policy.is_none());
        assert_eq!(
            lines.more.as_ref().map(say).as_deref(),
            Some("and 1 more broad rule")
        );
        let all = BroadLines::of(&rules, PresetsFixed::BroadBeforeApply, 0).expect("broad rules");
        assert_eq!((all.rules.len(), all.more), (3, None));
        assert_eq!(BroadLines::of(&[], PresetsFixed::BroadBeforeApply, 0), None);
    }

    #[test]
    fn the_held_back_lines_are_the_reasons_that_hold_devices() {
        let held = HeldBack {
            hub: vec!["Stick".into()],
            condition: vec![],
            unapplicable: vec!["A".into(), "B".into()],
        };
        let lines = held.lines();
        assert_eq!(lines.len(), 2);
        assert!(
            say(&lines[0]).ends_with("blocked: the hub it is plugged into is not allowed:\nStick")
        );
        assert!(say(&lines[1]).ends_with("decides these devices, which USBGuard cannot apply, so Apply leaves them as they are:\nA\nB"));
        assert_eq!(HeldBack::default().lines(), []);
    }

    #[test]
    fn the_removes_everything_note_shows_only_when_rules_go() {
        let none = review(Diff::default(), HeldBack::default(), vec![]).lines();
        assert_eq!(none.removes_everything, None);
        assert_eq!((none.lockout, none.broad, none.held.len()), (None, None, 0));
        let diff = Diff {
            removed: vec!["allow x".into()],
            ..Diff::default()
        };
        let lines = review(diff, HeldBack::default(), vec![]).lines();
        assert!(lines.removes_everything.is_some());
        assert_eq!(lines.changes.len(), 1);
    }
}
