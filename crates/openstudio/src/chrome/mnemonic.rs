//! Menu access keys (mnemonics), Windows style.
//!
//! A label may mark its access key with `&` ("E&xit" -> X); `&&` is a literal `&`.
//! Labels without a mark get one assigned: the first unused letter that starts a word,
//! else any unused letter or digit. Keys are unique within one menu level.

/// A label with its `&` marks removed and the access key position (char index).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mnemonic {
    pub text: String,
    pub key: Option<usize>,
}

impl Mnemonic {
    /// The access key, lowercase.
    pub fn key_char(&self) -> Option<char> {
        let i = self.key?;
        self.text.chars().nth(i).map(|c| c.to_ascii_lowercase())
    }
}

/// Removes `&` marks; returns the text and the char index of an explicit key.
pub(crate) fn parse(raw: &str) -> Mnemonic {
    let mut text = String::with_capacity(raw.len());
    let mut key = None;
    let mut chars = raw.chars().peekable();
    let mut n = 0;
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.peek() {
                Some('&') => {
                    chars.next();
                    text.push('&');
                    n += 1;
                }
                Some(next) if key.is_none() && next.is_alphanumeric() => key = Some(n),
                _ => {}
            }
            continue;
        }
        text.push(c);
        n += 1;
    }
    Mnemonic { text, key }
}

/// Parses every label of one menu level and gives each a unique access key.
pub(crate) fn assign<S: AsRef<str>>(labels: &[S]) -> Vec<Mnemonic> {
    let mut out: Vec<Mnemonic> = labels.iter().map(|l| parse(l.as_ref())).collect();
    let mut used: Vec<char> = Vec::new();
    // Explicit keys first; a duplicate explicit key falls back to automatic.
    for m in &mut out {
        match m.key_char() {
            Some(c) if !used.contains(&c) => used.push(c),
            Some(_) => m.key = None,
            None => {}
        }
    }
    for m in out.iter_mut().filter(|m| m.key.is_none()) {
        let chars: Vec<char> = m.text.chars().collect();
        let word_starts = (0..chars.len())
            .filter(|&i| chars[i].is_alphanumeric() && (i == 0 || !chars[i - 1].is_alphanumeric()));
        let others = (0..chars.len()).filter(|&i| chars[i].is_alphanumeric());
        if let Some(i) = word_starts
            .chain(others)
            .find(|&i| !used.contains(&chars[i].to_ascii_lowercase()))
        {
            m.key = Some(i);
            used.push(chars[i].to_ascii_lowercase());
        }
    }
    out
}

/// The letter or digit typed by `key`, lowercase.
pub(crate) fn key_to_char(key: egui::Key) -> Option<char> {
    let name = key.symbol_or_name();
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(c.to_ascii_lowercase()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_marks() {
        assert_eq!(
            parse("E&xit"),
            Mnemonic {
                text: "Exit".into(),
                key: Some(1)
            }
        );
        assert_eq!(
            parse("Save && Close"),
            Mnemonic {
                text: "Save & Close".into(),
                key: None
            }
        );
        assert_eq!(parse("&File").key_char(), Some('f'));
        assert_eq!(parse("Save Project &As...").text, "Save Project As...");
    }

    #[test]
    fn automatic_keys_are_unique() {
        let m = assign(&[
            "&New Project",
            "Open Project...",
            "Save Project",
            "Save Project &As...",
            "Recent Projects",
            "Import",
            "E&xit",
        ]);
        let keys: Vec<char> = m.iter().map(|m| m.key_char().unwrap()).collect();
        assert_eq!(keys, vec!['n', 'o', 's', 'a', 'r', 'i', 'x']);
        // Word starts first, then any letter.
        let m = assign(&["Audio Trace", "AI", "Aaa"]);
        let keys: Vec<Option<char>> = m.iter().map(Mnemonic::key_char).collect();
        // "AI" has no free word start, so it takes its next letter; "Aaa" has nothing left.
        assert_eq!(keys, vec![Some('a'), Some('i'), None]);
        // Duplicate explicit keys: the second becomes automatic.
        let m = assign(&["&Copy", "&Cut"]);
        assert_eq!(m[0].key_char(), Some('c'));
        assert_eq!(m[1].key_char(), Some('u'));
    }

    #[test]
    fn keys_map_to_chars() {
        assert_eq!(key_to_char(egui::Key::X), Some('x'));
        assert_eq!(key_to_char(egui::Key::Num1), Some('1'));
        assert_eq!(key_to_char(egui::Key::Enter), None);
    }
}
