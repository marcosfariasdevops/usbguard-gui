# 0021: Disabled rules in presets, preset file version 2

Status: accepted, 2026-12-02. Amends [ADR 0012](0012-presets-one-file-each.md) (the file format).

## Context
A rule in a preset can be turned off and on again (#71): it stays in the preset, where it was, and is not sent to the daemon. A rule file has no such thing, so the preset has to hold it apart from the text USBGuard reads. A marker comment inside `rules` would have kept the format as it is, but a rule file read by anything else (the helper that will read presets, [ADR 0020](0020-presets-in-a-root-owned-store.md), an administrator with an editor) would take a rule turned off for a comment by accident, and a comment that looks like a marker for a rule turned off.

## Decision
- Version 2 of the preset file ([ADR 0012](0012-presets-one-file-each.md)) adds an optional key `disabled`: an array of tables `{ line = <n>, rule = "<rule>" }`. `rules` holds the enabled lines only, so it is still a rule file USBGuard reads whole. `line` is the place the rule has among all the lines of the preset (0-based, disabled rules counted) when they are put back, in ascending order of `line`; a `line` past the end puts the rule last. A disabled rule keeps its position among the others, which the list shows, and moves with them.
- Writing: version 1 when the preset has no disabled rule, 2 when it has one. A preset that never uses the feature stays readable by the version before, and nothing else about the file changes.
- Reading: versions 1 and 2. A `disabled` key in a version 1 file is ignored, as any key this version does not know. A newer version is damaged as before. A disabled rule that does not parse makes the file damaged with the reason: it is never read without it and never rewritten.
- The caps ([ADR 0015](0015-apply-rules-with-one-prompt.md)) count disabled rules with the others: the file's text, put together, is within 1 MiB and 10 000 rules.
- A disabled rule is never applied and counts for nothing that decides the policy: `core::presets::Preset::rules` and `rule_count` leave it out, so the apply plan, the lock-out guard and the active preset's modified comparison never see it. `Preset::disabled_count` and `entry_count` tell about the rest. The helper of ADR 0020 reads the same file with `core::presets` and gets the enabled rules from `rules()`, nothing to do for it.
- Rule text (the text view, an export, an import) writes a disabled rule as the comment `# off: <rule>`, in its place. It is a comment to USBGuard, so an exported file is a rule file that applies without it. The app reads the same comment back as a disabled rule when text is saved or a file is imported, so Edit as Text and export then import lose nothing. A comment of this form that does not parse as a rule is an ordinary comment. This is the form of the text only: the stored file never has it.

## Consequences
- Turning a rule off saves the preset and can lock the user out like any edit, so the guard runs on it ([ADR 0012](0012-presets-one-file-each.md), #24).
- A rule file made by another tool with a `# off: ` comment of a valid rule has it imported turned off, which is what the comment says.
- Older versions of the app cannot read a preset with disabled rules: it is listed as damaged with the newer version, and left as it is.

## Alternatives
- A marker comment in `rules`: see Context.
- A per-rule flag, with `rules` as a list of tables: the text would no longer be a rule file, and unknown clauses and comments would need a place of their own.
- A `disabled` list without a position: the order the user sees would be lost, and a rule turned on would land last.
