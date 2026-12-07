//! Making a string a device reported about itself safe to show.
//!
//! A device chooses its own name, vendor and serial, so they are untrusted input. The UI shows them
//! as plain text (never rich text or markup); this makes the text itself harmless too: no control
//! characters (so no line breaks or escape sequences), no bidirectional or other invisible format
//! characters (which can reorder or hide text), whitespace folded to single spaces, and a length cap.

/// The longest a device string is shown, in characters.
pub const LIMIT: usize = 64;

/// Characters that draw nothing or change how the text around them is drawn: controls, Unicode's
/// `Default_Ignorable_Code_Point` set (which holds the Hangul fillers and the variation selectors),
/// and the interlinear annotation marks.
const fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

/// `text` without control and invisible characters, whitespace folded, trimmed, and cut to `limit`
/// characters with a trailing "…" when it was longer.
#[must_use]
pub fn sanitize(text: &str, limit: usize) -> String {
    let mut clean = String::new();
    let mut gap = false;
    for c in text.chars() {
        if c.is_whitespace() {
            gap = !clean.is_empty();
        } else if !is_invisible(c) {
            if gap {
                clean.push(' ');
                gap = false;
            }
            clean.push(c);
        }
    }
    if clean.chars().count() <= limit {
        return clean;
    }
    let mut cut: String = clean.chars().take(limit.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

/// A device's maker, as a list names it: its vendor and its product from the USB ID database, the ones that are
/// known, with a space between them; empty when neither is.
#[must_use]
pub fn maker(vendor: &str, product: &str) -> String {
    [vendor, product]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
