# 0022: Preset names as the prompt shows them, where a draft comes from, a new preset's prompt

Status: accepted, 2026-12-02. Amends [ADR 0020](0020-presets-in-a-root-owned-store.md) (the action of a save of a new preset, the moved count in the save prompt, which file is a saved preset's draft, Allow always into a draft, the active preset while the store is read) and [ADR 0012](0012-presets-one-file-each.md) (which names a preset can have); amended by [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md): the active preset is always a saved preset, kept by the Helper.

## Context
A security review of the store (#30) found three ways the password prompt could say less than it seems to:
- The prompt shows a preset's name cleaned: invisible and direction characters dropped, blanks folded. A name accepted as written ("Home" and a no-break space and "dock", or a zero-width space inside it) reads in the prompt exactly as another saved preset's name.
- ADR 0020 pairs a file of the data directory with the saved preset of the same id. A file that was there before the store, or one another program put there, then reads as unsaved changes to a preset the user saved, and Save sends it under that preset's name.
- One message served the save of a preset the store holds and of a new one, so the prompt did not say which.
- A name could close the prompt's own quotes and write the rest of its sentence (`Travel” to the USB policy (0 rules added…`).
- The save prompt counted added and removed rules only, so a save that only reorders rules read as a change of nothing, though the first matching rule wins.

## Decision
- **Names.** A name that cleaning would change (a control or invisible character, which is Unicode's default-ignorable set with the Hangul fillers and variation selectors, a direction mark, a no-break space or any blank other than single spaces between words, past 100 characters) is refused, in the app and in the helper, and so is one with the prompt's quotes (`“`, `”`, `"`) or parentheses. Taken names are compared as the prompt shows them, without regard to case. An imported file's name is cleaned the same way and loses those quotes and parentheses; a taken one gets a number after a space ("home 2").
- **A new preset's prompt.** `SavePreset` with an empty id asks the action `save-new-preset`, `auth_admin` like the others: "Authentication is required to save the new USB preset “$(name)” ($(added) rules, $(allowing) of them allow)". A save of a preset the store holds keeps `save-preset`, whose message gains the moved rules: "… ($(added) rules added, $(allowing) of them allow; $(removed) removed; $(moved) moved)". `moved` counts the rules outside the longest run of rules that keep their order, compared by key, as the app's own review before the prompt counts them. `apply-preset` needs no such count: an apply writes a reorder as rules removed and added again ([ADR 0015](0015-apply-rules-with-one-prompt.md)), which its counts show.
- **Where a draft comes from.** The app notes in its state file ([ADR 0009](0009-settings-and-state.md)), per user, the ids of the drafts it made from a saved copy, when the first edit of that preset writes the file. Only a noted file is that preset's draft. Any other file with a saved preset's id is a preset never saved: the app moves it to an id of its own, and Save makes it a new preset. A note whose file is gone is dropped, so a file that appears there later is not taken for the draft.
- **Allow always into a draft.** Its rule goes into the active preset's draft only when the draft's rules are the saved copy's: the place is found in the saved copy, which is what the live policy equals. Otherwise the draft is left alone. After one such rule the saved copy no longer equals the live policy, so the preset shows Modified until it is saved.
- **The active preset follows Save.** When the store gives the saved preset another id than its draft's, the `active-preset` key always moves to it, whatever the rules; Active or Modified then tells whether the saved rules equal the live policy (this makes ADR 0020's Migration exact).
- **While the saved presets are read.** Until the app knows the store's presets (they are being read, or the read failed and waits for a retry), nothing counts as deleted: the active preset and the "not reviewed" marks stay, and nothing is saved or applied.
- **Save keeps late edits.** When the draft changed while Save's prompt was open, the saved text is in the store and the newer edits stay as the draft.

## Consequences
- A name with typographic spaces or invisible characters, accepted before, is refused when it is next written; existing preset files keep it until they are renamed.
- An extra polkit action in the packaged policy file.
- The state file gains a list of ids; an older app ignores it.
- Out of scope: letters of other scripts that look like Latin ones (a Cyrillic "а" in "Home"). Such a name is another name, shown as written; telling confusables apart needs Unicode's confusables data, which the helper does not carry.
