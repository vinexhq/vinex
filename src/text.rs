//! Which characters may appear where (SPEC §4.2–§4.4): code points that
//! reorder, break or hide text, and how they are named in messages.

/// A kind of code point that can make text display differently than it
/// reads (design `plans/m2-text-safety.md` §1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Bidirectional embeddings, overrides and isolates: U+202A–U+202E,
    /// U+2066–U+2069.
    Reordering,
    /// C0 controls except tab, DEL, C1 (NEL among them), U+2028, U+2029.
    LineStructure,
    /// Tag characters U+E0000–U+E007F: invisible copies of ASCII.
    Tag,
    /// Every other `Default_Ignorable_Code_Point`.
    Invisible,
    /// Middle dots, which read as multiplication in a name.
    MiddleDot,
}

/// `Default_Ignorable_Code_Point` (DerivedCoreProperties.txt, Unicode 18.0).
const DEFAULT_IGNORABLE: &[(char, char)] = &[
    ('\u{ad}', '\u{ad}'),
    ('\u{34f}', '\u{34f}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{115f}', '\u{1160}'),
    ('\u{17b4}', '\u{17b5}'),
    ('\u{180b}', '\u{180f}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{fe00}', '\u{fe0f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{ffa0}', '\u{ffa0}'),
    ('\u{fff0}', '\u{fff8}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0000}', '\u{e0fff}'),
];

/// The class of `c`, if it is one of the dangerous code points.
pub fn class(c: char) -> Option<Class> {
    if c.is_ascii() {
        return (c.is_ascii_control() && c != '\t').then_some(Class::LineStructure);
    }
    match c {
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => Some(Class::Reordering),
        '\u{80}'..='\u{9f}' | '\u{2028}' | '\u{2029}' => Some(Class::LineStructure),
        '\u{e0000}'..='\u{e007f}' => Some(Class::Tag),
        '\u{b7}' | '\u{387}' | '\u{30fb}' | '\u{ff65}' => Some(Class::MiddleDot),
        _ if is_default_ignorable(c) => Some(Class::Invisible),
        _ => None,
    }
}

fn is_default_ignorable(c: char) -> bool {
    DEFAULT_IGNORABLE
        .binary_search_by(|&(lo, hi)| {
            if hi < c {
                std::cmp::Ordering::Less
            } else if lo > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Where a character is: code (names, numbers, operators), a comment
/// (descriptions, headings and row comments too), or text (a string or a
/// bare text cell).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Code,
    Comment,
    Text,
}

/// Why `c` isn't allowed in `place`, and a hint: `None` when it is
/// allowed (an invisible character in text is, with a warning).
pub fn refused(c: char, place: Place) -> Option<(String, String)> {
    let class = class(c)?;
    let n = char_name(c);
    let escape = || {
        format!(
            "to keep it in text, write `{}`; otherwise delete it",
            escaped_char(c)
        )
    };
    Some(match class {
        Class::Reordering => (
            format!("{n} can make code display differently than it runs"),
            escape(),
        ),
        Class::LineStructure => (
            format!("{n} can make text display differently than it reads"),
            escape(),
        ),
        Class::Tag => (format!("{n} is invisible and can hide text"), escape()),
        Class::Invisible if place == Place::Code => (
            format!("{n} is invisible: it isn't allowed outside text and comments"),
            "delete it".into(),
        ),
        Class::MiddleDot if place == Place::Code => (
            format!("{n} reads as multiplication: it isn't allowed in names"),
            "write `*` to multiply, or `_` inside a name".into(),
        ),
        Class::Invisible | Class::MiddleDot => return None,
    })
}

/// The first character of `line` that is refused wherever it is (a
/// reordering, line-structure or tag character), with its byte offset.
pub fn refused_anywhere(line: &str) -> Option<(usize, char)> {
    if line
        .bytes()
        .all(|b| (b' '..0x7f).contains(&b) || b == b'\t')
    {
        return None;
    }
    line.char_indices().find(|&(_, c)| {
        matches!(
            class(c),
            Some(Class::Reordering | Class::LineStructure | Class::Tag)
        )
    })
}

/// Whether output shows `c` as its `\u{…}` escape: a reordering,
/// line-structure or tag character, or an invisible one other than the
/// zero width joiner and variation selectors (SPEC §11, §14.6).
pub fn is_escaped(c: char) -> bool {
    match class(c) {
        Some(Class::Reordering | Class::LineStructure | Class::Tag) => true,
        Some(Class::Invisible) => !joins_or_selects(c),
        Some(Class::MiddleDot) | None => false,
    }
}

/// Whether `c` in text gets a warning: an invisible character other than
/// the zero width joiner and variation selectors, which join and select
/// visible emoji.
pub fn warned_in_text(c: char) -> bool {
    class(c) == Some(Class::Invisible) && !joins_or_selects(c)
}

/// The zero width joiner and the variation selectors.
fn joins_or_selects(c: char) -> bool {
    matches!(
        c,
        '\u{200d}'
            | '\u{180b}'..='\u{180d}'
            | '\u{180f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{e0100}'..='\u{e01ef}'
    )
}

/// The first character of `text` that [`warned_in_text`], with its byte
/// offset.
pub fn invisible_in(text: &str) -> Option<(usize, char)> {
    if text.is_ascii() {
        return None;
    }
    text.char_indices().find(|&(_, c)| warned_in_text(c))
}

/// Like [`invisible_in`], in the strings of an expression only.
pub fn invisible_in_strings(code: &str) -> Option<(usize, char)> {
    if code.is_ascii() {
        return None;
    }
    let (mut in_str, mut escape) = (false, false);
    for (i, c) in code.char_indices() {
        if in_str && !escape && warned_in_text(c) {
            return Some((i, c));
        }
        if escape {
            escape = false;
        } else if in_str && c == '\\' {
            escape = true;
        } else if c == '"' {
            in_str = !in_str;
        }
    }
    None
}

/// The `invisible-text` warning for `c`: message and hint.
pub fn invisible_warning(c: char) -> (String, String) {
    (
        format!("text contains {}, which is invisible", char_name(c)),
        format!(
            "if it is meant to be there, write it as `{}`",
            escaped_char(c)
        ),
    )
}

/// `\u{202e}`: how `c` is written escaped.
pub fn escaped_char(c: char) -> String {
    format!("\\u{{{:x}}}", c as u32)
}

/// `U+202E RIGHT-TO-LEFT OVERRIDE`: a code point and, for the dangerous
/// ones people meet, its Unicode name.
pub fn char_name(c: char) -> String {
    let code = format!("U+{:04X}", c as u32);
    match unicode_name(c) {
        Some(name) => format!("{code} {name}"),
        None => code,
    }
}

fn unicode_name(c: char) -> Option<String> {
    const C0: [&str; 32] = [
        "NULL",
        "START OF HEADING",
        "START OF TEXT",
        "END OF TEXT",
        "END OF TRANSMISSION",
        "ENQUIRY",
        "ACKNOWLEDGE",
        "BELL",
        "BACKSPACE",
        "CHARACTER TABULATION",
        "LINE FEED",
        "LINE TABULATION",
        "FORM FEED",
        "CARRIAGE RETURN",
        "SHIFT OUT",
        "SHIFT IN",
        "DATA LINK ESCAPE",
        "DEVICE CONTROL ONE",
        "DEVICE CONTROL TWO",
        "DEVICE CONTROL THREE",
        "DEVICE CONTROL FOUR",
        "NEGATIVE ACKNOWLEDGE",
        "SYNCHRONOUS IDLE",
        "END OF TRANSMISSION BLOCK",
        "CANCEL",
        "END OF MEDIUM",
        "SUBSTITUTE",
        "ESCAPE",
        "INFORMATION SEPARATOR FOUR",
        "INFORMATION SEPARATOR THREE",
        "INFORMATION SEPARATOR TWO",
        "INFORMATION SEPARATOR ONE",
    ];
    let name = match c {
        '\0'..='\u{1f}' => C0[c as usize],
        '\u{7f}' => "DELETE",
        '\u{85}' => "NEXT LINE",
        '\u{ad}' => "SOFT HYPHEN",
        '\u{b7}' => "MIDDLE DOT",
        '\u{34f}' => "COMBINING GRAPHEME JOINER",
        '\u{387}' => "GREEK ANO TELEIA",
        '\u{61c}' => "ARABIC LETTER MARK",
        '\u{115f}' => "HANGUL CHOSEONG FILLER",
        '\u{1160}' => "HANGUL JUNGSEONG FILLER",
        '\u{180e}' => "MONGOLIAN VOWEL SEPARATOR",
        '\u{200b}' => "ZERO WIDTH SPACE",
        '\u{200c}' => "ZERO WIDTH NON-JOINER",
        '\u{200d}' => "ZERO WIDTH JOINER",
        '\u{200e}' => "LEFT-TO-RIGHT MARK",
        '\u{200f}' => "RIGHT-TO-LEFT MARK",
        '\u{2028}' => "LINE SEPARATOR",
        '\u{2029}' => "PARAGRAPH SEPARATOR",
        '\u{202a}' => "LEFT-TO-RIGHT EMBEDDING",
        '\u{202b}' => "RIGHT-TO-LEFT EMBEDDING",
        '\u{202c}' => "POP DIRECTIONAL FORMATTING",
        '\u{202d}' => "LEFT-TO-RIGHT OVERRIDE",
        '\u{202e}' => "RIGHT-TO-LEFT OVERRIDE",
        '\u{2060}' => "WORD JOINER",
        '\u{2061}' => "FUNCTION APPLICATION",
        '\u{2062}' => "INVISIBLE TIMES",
        '\u{2063}' => "INVISIBLE SEPARATOR",
        '\u{2064}' => "INVISIBLE PLUS",
        '\u{2066}' => "LEFT-TO-RIGHT ISOLATE",
        '\u{2067}' => "RIGHT-TO-LEFT ISOLATE",
        '\u{2068}' => "FIRST STRONG ISOLATE",
        '\u{2069}' => "POP DIRECTIONAL ISOLATE",
        '\u{30fb}' => "KATAKANA MIDDLE DOT",
        '\u{3164}' => "HANGUL FILLER",
        '\u{feff}' => "ZERO WIDTH NO-BREAK SPACE",
        '\u{ff65}' => "HALFWIDTH KATAKANA MIDDLE DOT",
        '\u{ffa0}' => "HALFWIDTH HANGUL FILLER",
        '\u{e0001}' => "LANGUAGE TAG",
        '\u{e0020}' => "TAG SPACE",
        '\u{e007f}' => "CANCEL TAG",
        '\u{e0030}'..='\u{e0039}' => {
            const DIGITS: [&str; 10] = [
                "ZERO", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE",
            ];
            return Some(format!("TAG DIGIT {}", DIGITS[c as usize - 0xe0030]));
        }
        '\u{e0041}'..='\u{e005a}' | '\u{e0061}'..='\u{e007a}' => {
            let letter = char::from((c as u32 - 0xe0000) as u8);
            let case = if letter.is_ascii_uppercase() {
                "CAPITAL"
            } else {
                "SMALL"
            };
            return Some(format!(
                "TAG LATIN {case} LETTER {}",
                letter.to_ascii_uppercase()
            ));
        }
        '\u{fe00}'..='\u{fe0f}' => {
            return Some(format!("VARIATION SELECTOR-{}", c as u32 - 0xfe00 + 1))
        }
        '\u{e0100}'..='\u{e01ef}' => {
            return Some(format!("VARIATION SELECTOR-{}", c as u32 - 0xe0100 + 17))
        }
        _ => return None,
    };
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_characters_fall_in_five_classes() {
        use Class::*;
        for (c, want) in [
            ('\u{202e}', Reordering),
            ('\u{2066}', Reordering),
            ('\u{1b}', LineStructure),
            ('\u{7f}', LineStructure),
            ('\u{85}', LineStructure),
            ('\u{2028}', LineStructure),
            ('\u{e0041}', Tag),
            ('\u{200b}', Invisible),
            ('\u{200d}', Invisible),
            ('\u{feff}', Invisible),
            ('\u{3164}', Invisible),
            ('\u{fe0f}', Invisible),
            ('\u{e0100}', Invisible),
            ('\u{b7}', MiddleDot),
            ('\u{ff65}', MiddleDot),
        ] {
            assert_eq!(class(c), Some(want), "{c:?}");
        }
        for c in ['a', '\t', ' ', 'é', '\u{a0}', '‰'] {
            assert_eq!(class(c), None, "{c:?}");
        }
    }

    #[test]
    fn a_refused_character_is_named_and_escaped_in_the_hint() {
        let (msg, hint) = refused('\u{202e}', Place::Comment).unwrap();
        assert_eq!(
            msg,
            "U+202E RIGHT-TO-LEFT OVERRIDE can make code display differently than it runs"
        );
        assert_eq!(
            hint,
            "to keep it in text, write `\\u{202e}`; otherwise delete it"
        );
        assert!(refused('\u{200c}', Place::Comment).is_none());
        assert!(refused('\u{b7}', Place::Text).is_none());
        let (msg, _) = refused('\u{200c}', Place::Code).unwrap();
        assert_eq!(
            msg,
            "U+200C ZERO WIDTH NON-JOINER is invisible: it isn't allowed outside text and comments"
        );
        let (msg, hint) = refused('\u{b7}', Place::Code).unwrap();
        assert_eq!(
            msg,
            "U+00B7 MIDDLE DOT reads as multiplication: it isn't allowed in names"
        );
        assert_eq!(hint, "write `*` to multiply, or `_` inside a name");
        let (msg, _) = refused('\u{e0041}', Place::Text).unwrap();
        assert_eq!(
            msg,
            "U+E0041 TAG LATIN CAPITAL LETTER A is invisible and can hide text"
        );
        let (msg, _) = refused('\u{1b}', Place::Text).unwrap();
        assert_eq!(
            msg,
            "U+001B ESCAPE can make text display differently than it reads"
        );
        let (msg, _) = refused('\u{2065}', Place::Code).unwrap();
        assert!(msg.starts_with("U+2065 is invisible"), "{msg}");
    }
}
