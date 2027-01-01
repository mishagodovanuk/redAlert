use unicode_normalization::UnicodeNormalization;

/// Invisible control and bidi characters. Can be used to spoof names.
const fn is_hidden(c: char) -> bool {
    (c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
        || matches!(c, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// NFC, single spaces, no invisible characters.
#[must_use]
pub fn tidy(s: &str) -> String {
    let composed: String = s.chars().filter(|c| !is_hidden(*c)).nfc().collect();
    let mut out = String::with_capacity(composed.len());
    for word in composed.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Like [`tidy`], but keeps line breaks. Trims trailing spaces and collapses blank lines.
#[must_use]
pub fn clean_text(s: &str) -> String {
    let composed: String = s.chars().filter(|c| !is_hidden(*c)).nfc().collect();
    let mut out = String::with_capacity(composed.len());
    let mut empty = 0;
    // A lone CR is a line break as well.
    for line in composed
        .replace("\r\n", "\n")
        .split(['\n', '\r'])
        .map(str::trim_end)
    {
        if line.is_empty() {
            empty += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if empty > 0 { "\n\n" } else { "\n" });
        }
        empty = 0;
        out.push_str(line);
    }
    out
}

/// Search form. Must be identical for indexing and querying.
///
/// Ignores case and apostrophes, as Ukrainian texts use three different ones.
#[must_use]
pub fn fold(s: &str) -> String {
    // Tidy last: removing an apostrophe may leave a space.
    let plain: String = s
        .chars()
        .filter(|c| !matches!(c, '\'' | '\u{2019}' | '\u{02BC}'))
        .flat_map(char::to_lowercase)
        .collect();
    tidy(&plain)
}
