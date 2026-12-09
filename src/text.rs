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

/// `Default_Ignorable_Code_Point` (DerivedCoreProperties.txt, Unicode
/// 18.0), as a `match` the compiler turns into a few comparisons: every
/// character of a file is classified.
fn is_default_ignorable(c: char) -> bool {
    matches!(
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
            | '\u{fff0}'..='\u{fff8}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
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
    if matches!(class, Class::Invisible | Class::MiddleDot) && place != Place::Code {
        return None;
    }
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
    candidates(line).find(|&(_, c)| {
        matches!(
            class(c),
            Some(Class::Reordering | Class::LineStructure | Class::Tag)
        )
    })
}

/// Whether a character whose UTF-8 encoding starts with `lead` can have a
/// [`Class`]: an ASCII control, or one of the lead bytes of the dangerous
/// code points. Lets a scan skip every other character without decoding it.
pub fn may_be_classed(lead: u8) -> bool {
    lead < 0x20
        || lead == 0x7f
        || matches!(
            lead,
            0xc2 | 0xcd | 0xce | 0xd8 | 0xe1 | 0xe2 | 0xe3 | 0xef | 0xf0 | 0xf3
        )
}

/// The characters of `s` that [`may_be_classed`], with their byte offsets.
fn candidates(s: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    s.bytes()
        .enumerate()
        .filter(|&(_, b)| may_be_classed(b) && b != b'\t')
        .filter_map(|(i, _)| s[i..].chars().next().map(|c| (i, c)))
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

/// Whether JSON output writes `c` as a `\uXXXX` escape: every control,
/// reordering, tag and invisible character, emoji joiners included (the
/// escape reads back as the same text).
pub fn is_json_escaped(c: char) -> bool {
    matches!(
        class(c),
        Some(Class::Reordering | Class::LineStructure | Class::Tag | Class::Invisible)
    )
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
    candidates(text).find(|&(_, c)| warned_in_text(c))
}

/// Like [`invisible_in`], in the strings of an expression only.
pub fn invisible_in_strings(code: &str) -> Option<(usize, char)> {
    let (mut in_str, mut escape) = (false, false);
    // Quotes and backslashes are ASCII, never part of another character.
    for (i, b) in code.bytes().enumerate() {
        if in_str && !escape && may_be_classed(b) {
            if let Some(c) = code[i..].chars().next().filter(|&c| warned_in_text(c)) {
                return Some((i, c));
            }
        }
        if b & 0xc0 == 0x80 {
            continue;
        }
        if escape {
            escape = false;
        } else if in_str && b == b'\\' {
            escape = true;
        } else if b == b'"' {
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

/// Whether `c` belongs to the run of characters read as a name, before
/// it is normalised (§4.3): letters, digits, marks, `_` and characters NFKC
/// changes (`²`, `ｐ`), but no space and none of the dangerous classes.
pub fn is_name_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    use unicode_normalization::{is_nfkc_quick, IsNormalized};
    (c.is_alphanumeric()
        || unicode_ident::is_xid_continue(c)
        || (!c.is_whitespace() && is_nfkc_quick(std::iter::once(c)) != IsNormalized::Yes))
        && class(c).is_none()
}

/// Whether a name can start with `c`: a name character other than an ASCII
/// digit, which starts a number.
pub fn is_name_start(c: char) -> bool {
    !c.is_ascii_digit() && is_name_char(c)
}

/// Reserved words and contextual keywords (§4.3). They are ASCII: a name
/// that only normalises to one is refused.
const KEYWORDS: &[&str] = &[
    "and", "or", "not", "true", "false", "blank", "table", "grid", "fn", "import", "unit", "rate",
    "to", "where", "sort", "by", "asc", "desc", "select", "limit",
];

/// The name `raw` stands for (§4.3): its NFKC form, which must be
/// `XID_Start` or `_` followed by `XID_Continue`, with no invisible
/// character or middle dot; a non-ASCII spelling of a keyword is refused.
/// The error says why `raw` isn't a name.
pub fn ident(raw: &str) -> Result<std::borrow::Cow<'_, str>, String> {
    if raw.is_ascii() {
        let mut chars = raw.chars();
        let ok = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
        return if ok {
            Ok(raw.into())
        } else {
            Err(format!(
                "`{raw}` is not a name: a name starts with a letter or `_`"
            ))
        };
    }
    use unicode_normalization::UnicodeNormalization;
    let name: String = raw.nfkc().collect();
    let mut chars = name.chars();
    let ok = chars
        .next()
        .is_some_and(|c| c == '_' || unicode_ident::is_xid_start(c))
        && chars.all(unicode_ident::is_xid_continue)
        && name.chars().all(|c| class(c).is_none());
    if !ok {
        return Err(if name == raw {
            format!("`{raw}` is not a name: a name starts with a letter or `_`")
        } else {
            format!("`{raw}` is not a name: as NFKC it is `{name}`, which isn't an identifier")
        });
    }
    if KEYWORDS.contains(&name.as_str()) {
        return Err(format!(
            "`{raw}` looks like the keyword `{name}`; keywords are ASCII"
        ));
    }
    Ok(name.into())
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

    #[test]
    fn unicode_versions_match_the_spec() {
        // Upgrading Unicode changes which names are valid and equal: it is
        // a deliberate change, made in SPEC §4.1 and here together.
        assert_eq!(unicode_ident::UNICODE_VERSION, (18, 0, 0));
        assert_eq!(unicode_normalization::UNICODE_VERSION, (18, 0, 0));
        let spec = include_str!("../SPEC.md");
        assert!(
            spec.contains("Unicode 18.0"),
            "SPEC §4.1 names Unicode 18.0"
        );
    }

    #[test]
    fn a_name_is_normalised_to_nfkc_then_checked() {
        for (raw, name) in [
            ("price", "price"),
            ("cafe\u{301}", "caf\u{e9}"),
            ("\u{ff50}\u{ff52}\u{ff49}\u{ff43}\u{ff45}", "price"),
            ("\u{1d45d}\u{1d45f}\u{1d456}\u{1d450}\u{1d452}", "price"),
            ("x\u{b2}", "x2"),
            ("\u{24d0}", "a"),
            ("\u{3371}", "hPa"),
            ("\u{b5}m", "\u{3bc}m"),
            ("\u{2126}", "\u{3a9}"),
            ("_1", "_1"),
            ("TRUE", "TRUE"),
        ] {
            assert_eq!(ident(raw).as_deref(), Ok(name), "{raw:?}");
        }
        let e = ident("\u{bd}").unwrap_err();
        assert_eq!(
            e,
            "`\u{bd}` is not a name: as NFKC it is `1\u{2044}2`, which isn't an identifier"
        );
        let e = ident("\u{1d42d}\u{1d42b}\u{1d42e}\u{1d41e}").unwrap_err();
        assert_eq!(e, "`\u{1d42d}\u{1d42b}\u{1d42e}\u{1d41e}` looks like the keyword `true`; keywords are ASCII");
        assert!(ident("\u{ff54}\u{ff4f}")
            .unwrap_err()
            .contains("keyword `to`"));
        assert!(ident("1x").is_err());
    }

    #[test]
    fn every_classed_character_has_a_lead_byte_that_may_be_classed() {
        let mut buf = [0; 4];
        for c in (0..=0x10ffff).filter_map(char::from_u32) {
            if class(c).is_some() {
                let lead = c.encode_utf8(&mut buf).as_bytes()[0];
                assert!(may_be_classed(lead), "{c:?}");
            }
        }
    }
}
