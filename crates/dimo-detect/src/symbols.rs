//! Symbol sets and token dictionaries (FR-REC-12, spec 08 stage 2): what the frame grammar of
//! `dimo-notation` does not know by itself.
//!
//! - **Symbol fonts.** Some fonts draw geometric tolerance symbols with letters or private
//!   code points. A [`SymbolSets`] maps the characters of a text run in such a font, found by
//!   its font name, to the Unicode characters the grammar reads.
//! - **Tokens.** Other spellings of a symbol or modifier (words of another language, a company
//!   abbreviation) are replaced where they stand as whole words.
//!
//! The data lives in `data/symbols/gdt.toml`, not in code. The shipped file is embedded; a user
//! file in the same format adds entries ([`SymbolSets::extend`]). The format is described in
//! `data/symbols/README.md`.

use serde::Deserialize;

const SHIPPED: &str = include_str!("../../../data/symbols/gdt.toml");

/// The format version this code reads.
pub const SYMBOL_SETS_FORMAT_VERSION: u32 = 1;

/// Why a symbol file was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SymbolSetsError {
    /// The file is not valid TOML or has unknown keys.
    #[error("symbol file: {0}")]
    Parse(String),
    /// The file has a format version this build cannot read.
    #[error("symbol file has format version {found}, this version reads {expected}")]
    Version {
        /// Version in the file.
        found: u32,
        /// Version this build reads.
        expected: u32,
    },
    /// A `char` entry is neither one character nor a code point written as `U+E000`.
    #[error("symbol file: `{0}` is not one character or a code point such as U+E000")]
    Char(String),
    /// An entry has an empty name, token or meaning.
    #[error("symbol file: empty {0}")]
    Empty(&'static str),
}

/// One symbol font: how to find it and what its characters mean.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FontMap {
    /// Upper case parts of a font name; one of them must occur in the name of the run's font.
    name_contains: Vec<String>,
    /// Character to replacement text, sorted by character.
    map: Vec<(char, String)>,
}

/// The symbol fonts and tokens used when reading frames. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SymbolSets {
    /// Later fonts win: user files are appended.
    fonts: Vec<FontMap>,
    /// Token (upper case characters) and what it means, longest token first.
    tokens: Vec<(Vec<char>, String)>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format_version: u32,
    #[serde(default)]
    font: Vec<FontEntry>,
    #[serde(default)]
    token: Vec<TokenEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FontEntry {
    name_contains: Vec<String>,
    map: Vec<CharEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CharEntry {
    char: String,
    means: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TokenEntry {
    means: String,
    tokens: Vec<String>,
}

impl SymbolSets {
    /// The shipped sets. The shipped file is checked by a test; if it were broken, the result
    /// is empty and an error is logged.
    pub fn shipped() -> Self {
        Self::from_toml(SHIPPED).unwrap_or_else(|e| {
            tracing::error!("shipped symbol sets are invalid: {e}");
            Self::default()
        })
    }

    /// Reads a symbol file.
    pub fn from_toml(text: &str) -> Result<Self, SymbolSetsError> {
        let file: File = toml::from_str(text).map_err(|e| SymbolSetsError::Parse(e.to_string()))?;
        if file.format_version != SYMBOL_SETS_FORMAT_VERSION {
            return Err(SymbolSetsError::Version {
                found: file.format_version,
                expected: SYMBOL_SETS_FORMAT_VERSION,
            });
        }
        let mut sets = Self::default();
        for entry in file.font {
            let name_contains: Vec<String> = entry
                .name_contains
                .iter()
                .map(|name| name.trim().to_uppercase())
                .collect();
            if name_contains.is_empty() || name_contains.iter().any(String::is_empty) {
                return Err(SymbolSetsError::Empty("font name"));
            }
            let mut map = Vec::with_capacity(entry.map.len());
            for item in entry.map {
                if item.means.trim().is_empty() {
                    return Err(SymbolSetsError::Empty("meaning"));
                }
                map.push((code_point(&item.char)?, item.means.trim().to_owned()));
            }
            // Of two entries for one character the later one wins.
            map.reverse();
            map.sort_by_key(|(ch, _)| *ch);
            map.dedup_by_key(|(ch, _)| *ch);
            sets.fonts.push(FontMap { name_contains, map });
        }
        for entry in file.token {
            let means = entry.means.trim();
            if means.is_empty() {
                return Err(SymbolSetsError::Empty("meaning"));
            }
            for token in entry.tokens {
                let chars: Vec<char> = token.trim().to_uppercase().chars().collect();
                if chars.is_empty() {
                    return Err(SymbolSetsError::Empty("token"));
                }
                sets.tokens.push((chars, means.to_owned()));
            }
        }
        sets.sort();
        Ok(sets)
    }

    /// Adds the entries of `other` (a user file). Its fonts are asked first and its tokens win
    /// over equal tokens of `self`.
    pub fn extend(&mut self, other: Self) {
        self.fonts.extend(other.fonts);
        let mut tokens = other.tokens;
        tokens.extend(std::mem::take(&mut self.tokens));
        self.tokens = tokens;
        self.sort();
    }

    /// Longest token first, so that a longer word is tried before a word it starts with. The
    /// sort is stable: of equal tokens the first one stays.
    fn sort(&mut self) {
        self.tokens
            .sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        self.tokens.dedup_by(|later, first| later.0 == first.0);
    }

    /// Number of symbol fonts.
    pub fn font_count(&self) -> usize {
        self.fonts.len()
    }

    /// Number of tokens.
    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }

    /// Whether `font_name` is one of the symbol fonts.
    pub fn is_symbol_font(&self, font_name: &str) -> bool {
        self.font(font_name).is_some()
    }

    fn font(&self, font_name: &str) -> Option<&FontMap> {
        let name = font_name.to_uppercase();
        self.fonts
            .iter()
            .rev()
            .find(|font| font.name_contains.iter().any(|part| name.contains(part)))
    }

    /// The text of a run in the font `font_name` with the characters of a symbol font replaced.
    /// Unchanged for any other font.
    pub fn translate_font(&self, font_name: &str, text: &str) -> String {
        let Some(font) = self.font(font_name) else {
            return text.to_owned();
        };
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            match font.map.binary_search_by_key(&ch, |(c, _)| *c) {
                Ok(index) => out.push_str(&font.map[index].1),
                Err(_) => out.push(ch),
            }
        }
        out
    }

    /// `text` with every token that stands as a whole word replaced by its meaning. Case is
    /// ignored. Text typed by the user and the text of a frame cell both pass through here.
    pub fn replace_tokens(&self, text: &str) -> String {
        if self.tokens.is_empty() {
            return text.to_owned();
        }
        let chars: Vec<char> = text.chars().collect();
        let same = |a: char, b: char| a == b || a.to_uppercase().eq(b.to_uppercase());
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while at < chars.len() {
            let starts_word = at == 0 || !chars[at - 1].is_alphanumeric();
            let hit = starts_word
                .then(|| {
                    self.tokens.iter().find(|(token, _)| {
                        chars.len() - at >= token.len()
                            && token.iter().zip(&chars[at..]).all(|(t, c)| same(*c, *t))
                            && !chars
                                .get(at + token.len())
                                .is_some_and(|c| c.is_alphanumeric())
                    })
                })
                .flatten();
            match hit {
                Some((token, means)) => {
                    out.push_str(means);
                    at += token.len();
                }
                None => {
                    out.push(chars[at]);
                    at += 1;
                }
            }
        }
        out
    }
}

/// One character, or a code point written as `U+E000`.
fn code_point(text: &str) -> Result<char, SymbolSetsError> {
    let bad = || SymbolSetsError::Char(text.to_owned());
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => Ok(ch),
        (Some('U' | 'u'), Some('+')) => u32::from_str_radix(chars.as_str(), 16)
            .ok()
            .and_then(char::from_u32)
            .ok_or_else(bad),
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimo_notation::{frame_to_canonical, parse_frame};

    fn sets(text: &str) -> SymbolSets {
        SymbolSets::from_toml(text).unwrap_or_else(|e| panic!("{e}"))
    }

    // FR-REC-12: the shipped file follows its format, and everything it maps to is text the
    // frame grammar reads.
    #[test]
    fn shipped_sets_load_and_mean_something_the_grammar_reads() {
        let shipped = sets(SHIPPED);
        assert_eq!(shipped, SymbolSets::shipped());
        assert!(shipped.font_count() >= 1);
        assert!(shipped.token_count() >= 14);
        for (token, means) in &shipped.tokens {
            let word: String = token.iter().collect();
            let frame = parse_frame(&format!("{means} 0.1 A"));
            assert!(frame.is_ok(), "{word}: {means:?} is no symbol");
            assert_eq!(
                shipped.replace_tokens(&format!("{word} 0.1 A")),
                format!("{means} 0.1 A")
            );
        }
        for font in &shipped.fonts {
            for (ch, means) in &font.map {
                let as_symbol = parse_frame(&format!("{means} 0.1 A")).is_ok();
                let as_modifier = parse_frame(&format!("⌖|{means}0.1 {means}|A")).is_ok()
                    || parse_frame(&format!("⌖|0.1 {means}|A")).is_ok();
                assert!(as_symbol || as_modifier, "{ch:?}: {means:?}");
            }
        }
    }

    #[test]
    fn a_symbol_font_is_found_by_its_name_and_translated() {
        let shipped = SymbolSets::shipped();
        assert!(shipped.is_symbol_font("ABCDEF+GDT"));
        assert!(shipped.is_symbol_font("gdt-regular"));
        assert!(!shipped.is_symbol_font("Helvetica"));
        assert_eq!(shipped.translate_font("GDT", "j"), "⌖");
        assert_eq!(shipped.translate_font("GDT", "n0.05m"), "Ø0.05Ⓜ");
        assert_eq!(shipped.translate_font("GDT", "A"), "A");
        assert_eq!(shipped.translate_font("Helvetica", "j"), "j");
        let cells = vec![vec![
            shipped.translate_font("GDT", "j"),
            shipped.translate_font("GDT", "n0.05m"),
            "A".to_owned(),
        ]];
        let frame = dimo_notation::parse_frame_cells(&cells).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(frame_to_canonical(&frame), "⌖|Ø0.05 Ⓜ|A");
    }

    // FR-REC-12: a user file adds a font with private code points and a company token.
    #[test]
    fn user_files_extend_and_override() {
        let mut all = SymbolSets::shipped();
        all.extend(sets(
            r#"
format_version = 1
[[font]]
name_contains = ["WerkSymbols"]
map = [{ char = "U+E001", means = "⌖" }, { char = "U+E002", means = "Ⓜ" }, { char = "U+E001", means = "⏥" }]
[[token]]
means = "⌖"
tokens = ["TP", "Lage"]
[[token]]
means = "⏥"
tokens = ["ORT"]
"#,
        ));
        // The later entry for a character wins.
        assert_eq!(all.translate_font("XY+WERKSYMBOLS-Bold", "\u{e001}"), "⏥");
        assert_eq!(all.translate_font("WerkSymbols", "0.1\u{e002}"), "0.1Ⓜ");
        assert_eq!(all.replace_tokens("tp 0.1 A"), "⌖ 0.1 A");
        assert_eq!(all.replace_tokens("Lage|0.1|A"), "⌖|0.1|A");
        // Whole words only.
        assert_eq!(all.replace_tokens("TPX 0.1"), "TPX 0.1");
        assert_eq!(all.replace_tokens("XTP 0.1"), "XTP 0.1");
        // The user token wins over the shipped one; longer tokens are tried first.
        assert_eq!(all.replace_tokens("ORT 0.1"), "⏥ 0.1");
        assert_eq!(all.replace_tokens("Gesamtlauf 0.1 A"), "⌰ 0.1 A");
        assert_eq!(all.replace_tokens("Parallelität 0,1 A"), "∥ 0,1 A");
    }

    #[test]
    fn broken_files_are_refused() {
        let error = |text: &str| SymbolSets::from_toml(text).unwrap_err();
        assert!(matches!(
            error("format_version = 2"),
            SymbolSetsError::Version { found: 2, .. }
        ));
        assert!(matches!(
            error("format_version = 1\nextra = 1"),
            SymbolSetsError::Parse(_)
        ));
        assert!(matches!(
            error(
                "format_version = 1\n[[font]]\nname_contains = [\"X\"]\nmap = [{ char = \"ab\", means = \"⌖\" }]"
            ),
            SymbolSetsError::Char(_)
        ));
        assert!(matches!(
            error(
                "format_version = 1\n[[font]]\nname_contains = [\"X\"]\nmap = [{ char = \"U+110000\", means = \"⌖\" }]"
            ),
            SymbolSetsError::Char(_)
        ));
        assert!(matches!(
            error("format_version = 1\n[[font]]\nname_contains = []\nmap = []"),
            SymbolSetsError::Empty(_)
        ));
        assert!(matches!(
            error("format_version = 1\n[[token]]\nmeans = \" \"\ntokens = [\"X\"]"),
            SymbolSetsError::Empty(_)
        ));
        assert_eq!(sets("format_version = 1"), SymbolSets::default());
    }
}
