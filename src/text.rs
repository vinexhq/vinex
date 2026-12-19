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

/// Whether output shows `c` as its `\u{…}` escape when nothing around it
/// is known: every control, reordering, tag and invisible character (SPEC
/// §11, §14.6). In text, [`escaped_at`] spares emoji joiners and selectors.
pub fn is_escaped(c: char) -> bool {
    matches!(
        class(c),
        Some(Class::Reordering | Class::LineStructure | Class::Tag | Class::Invisible)
    )
}

/// The columns `c` takes on a terminal, for lining up carets (§12.3): 0
/// for a combining mark, 2 for an East Asian wide or fullwidth character
/// (UAX #11, its main blocks), 1 otherwise.
pub fn display_width(c: char) -> usize {
    let u = c as u32;
    if u < 0x300 {
        return 1;
    }
    if matches!(u, 0x200D | 0xFE00..=0xFE0F | 0x1160..=0x11FF)
        || unicode_normalization::char::is_combining_mark(c)
    {
        return 0;
    }
    let k = WIDE.partition_point(|&(_, hi)| hi < u);
    if WIDE.get(k).is_some_and(|&(lo, _)| lo <= u) {
        2
    } else {
        1
    }
}

/// The columns `s` takes on a terminal: the sum of [`display_width`], with
/// a fast path for ASCII.
pub fn width(s: &str) -> usize {
    if s.is_ascii() {
        return s.len();
    }
    s.chars().map(display_width).sum()
}

/// East Asian Wide and Fullwidth ranges (UAX #11): CJK, Hangul, kana,
/// fullwidth forms and the emoji presented wide. In order.
const WIDE: &[(u32, u32)] = &[
    (0x1100, 0x115F),
    (0x231A, 0x231B),
    (0x2329, 0x232A),
    (0x23E9, 0x23EC),
    (0x23F0, 0x23F0),
    (0x23F3, 0x23F3),
    (0x25FD, 0x25FE),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267F, 0x267F),
    (0x2693, 0x2693),
    (0x26A1, 0x26A1),
    (0x26AA, 0x26AB),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26CE, 0x26CE),
    (0x26D4, 0x26D4),
    (0x26EA, 0x26EA),
    (0x26F2, 0x26F3),
    (0x26F5, 0x26F5),
    (0x26FA, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2705, 0x2705),
    (0x270A, 0x270B),
    (0x2728, 0x2728),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x2E80, 0x303E),
    (0x3041, 0x33FF),
    (0x3400, 0x4DBF),
    (0x4E00, 0x9FFF),
    (0xA000, 0xA4CF),
    (0xA960, 0xA97F),
    (0xAC00, 0xD7A3),
    (0xF900, 0xFAFF),
    (0xFE10, 0xFE19),
    (0xFE30, 0xFE6F),
    (0xFF00, 0xFF60),
    (0xFFE0, 0xFFE6),
    (0x16FE0, 0x16FE4),
    (0x17000, 0x18CFF),
    (0x1B000, 0x1B2FF),
    (0x1F004, 0x1F004),
    (0x1F0CF, 0x1F0CF),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F200, 0x1F251),
    (0x1F300, 0x1F64F),
    (0x1F680, 0x1F6FF),
    (0x1F7E0, 0x1F7EB),
    (0x1F90C, 0x1F9FF),
    (0x1FA70, 0x1FAFF),
    (0x20000, 0x2FFFD),
    (0x30000, 0x3FFFD),
];

/// Whether JSON output writes `c` as a `\uXXXX` escape: the characters
/// [`is_escaped`], emoji joiners included (the escape reads back as the
/// same text).
pub fn is_json_escaped(c: char) -> bool {
    is_escaped(c)
}

/// Whether `c`, at byte `i` of `s`, is shown as its `\u{…}` escape: as
/// [`is_escaped`], except a zero width joiner or an emoji variation
/// selector inside an emoji sequence (SPEC §4.4).
pub fn escaped_at(s: &str, i: usize, c: char) -> bool {
    is_escaped(c) && !in_emoji(s, i, c)
}

/// Whether `c`, at byte `i` of `s`, gets an `invisible-text` warning in
/// text: an invisible character, except a zero width joiner or an emoji
/// variation selector inside an emoji sequence.
pub fn warned_at(s: &str, i: usize, c: char) -> bool {
    class(c) == Some(Class::Invisible) && !in_emoji(s, i, c)
}

/// `s` with every character [`escaped_at`] its place shown as `\u{…}`.
pub fn escape(s: &str) -> std::borrow::Cow<'_, str> {
    let mut at = candidates(s)
        .filter(|&(i, c)| escaped_at(s, i, c))
        .peekable();
    if at.peek().is_none() {
        return s.into();
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut from = 0;
    for (i, c) in at {
        out.push_str(&s[from..i]);
        out.push_str(&escaped_char(c));
        from = i + c.len_utf8();
    }
    out.push_str(&s[from..]);
    out.into()
}

/// Whether some character of `s` is [`escaped_at`] its place.
pub fn needs_escape(s: &str) -> bool {
    candidates(s).any(|(i, c)| escaped_at(s, i, c))
}

/// Whether `c` at byte `i` of `s` joins or selects an emoji (UTS #51): a
/// zero width joiner inside a recognised emoji ZWJ sequence
/// ([`in_zwj_sequence`]), or VS15/VS16 right
/// after an `Extended_Pictographic` character or a keycap base (`#`, `*`,
/// a digit) that U+20E3 follows.
fn in_emoji(s: &str, i: usize, c: char) -> bool {
    let next = s[i + c.len_utf8()..].chars().next();
    let mut before = s[..i].chars().rev();
    match c {
        '\u{200d}' => in_zwj_sequence(s, i),
        '\u{fe0e}' | '\u{fe0f}' => match before.next() {
            Some(p) if is_pictographic(p) => true,
            Some('#' | '*' | '0'..='9') => next == Some('\u{20e3}'),
            _ => false,
        },
        _ => false,
    }
}
/// A variation selector or a skin tone: part of the emoji before it.
fn is_emoji_modifier(c: char) -> bool {
    matches!(c, '\u{fe0e}' | '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
}

/// Whether the zero width joiner at byte `i` of `s` is inside a recognised
/// emoji ZWJ sequence: the emoji it joins, and those joined to them, are
/// one of [`crate::emoji::SEQUENCES`], variation selectors and skin tones
/// aside. At most [`crate::emoji::MOST`] emoji are looked at on each side,
/// so a long run costs no more.
fn in_zwj_sequence(s: &str, i: usize) -> bool {
    use crate::emoji::{takes_skin_tone, MOST, SEQUENCES};
    const ZWJ: char = '\u{200d}';
    // An emoji's modifiers, if they keep it in a sequence: VS16, and a skin
    // tone on an emoji that takes one; VS15 (text presentation) breaks it.
    let fits = |base: char, modifier: char| match modifier {
        '\u{fe0f}' => true,
        '\u{fe0e}' => false,
        _ => takes_skin_tone(base),
    };
    let mut seq: Vec<u32> = Vec::with_capacity(MOST + 1);
    // Before the joiner, nearest first: each emoji with its modifiers
    // after it, joined to the one before by a joiner.
    let mut before = s[..i].chars().rev().peekable();
    loop {
        let mut modifiers = Vec::new();
        while let Some(m) = before.next_if(|&c| is_emoji_modifier(c)) {
            modifiers.push(m);
        }
        match before.next() {
            Some(c) if c != ZWJ && seq.len() < MOST && modifiers.iter().all(|&m| fits(c, m)) => {
                seq.push(c as u32)
            }
            _ => return false,
        }
        if before.next_if_eq(&ZWJ).is_none() {
            break;
        }
    }
    seq.reverse();
    // After it: an emoji right after each joiner.
    let mut after = s[i + ZWJ.len_utf8()..].chars().peekable();
    loop {
        let base = match after.next() {
            Some(c) if c != ZWJ && !is_emoji_modifier(c) && seq.len() < MOST => c,
            _ => return false,
        };
        seq.push(base as u32);
        while let Some(m) = after.next_if(|&c| is_emoji_modifier(c)) {
            if !fits(base, m) {
                return false;
            }
        }
        if after.next_if_eq(&ZWJ).is_none() {
            break;
        }
    }
    let mut key = [0; MOST];
    key[..seq.len()].copy_from_slice(&seq);
    SEQUENCES.binary_search(&key).is_ok()
}

/// The first character of `text` that is [`warned_at`] its place, with its
/// byte offset.
pub fn invisible_in(text: &str) -> Option<(usize, char)> {
    candidates(text).find(|&(i, c)| warned_at(text, i, c))
}

/// Like [`invisible_in`], in the strings of an expression only.
pub fn invisible_in_strings(code: &str) -> Option<(usize, char)> {
    let (mut in_str, mut escape) = (false, false);
    // Quotes and backslashes are ASCII, never part of another character.
    for (i, b) in code.bytes().enumerate() {
        // After a backslash too: `\` + U+200B is kept as U+200B.
        if in_str && may_be_classed(b) {
            if let Some(c) = code[i..].chars().next().filter(|&c| warned_at(code, i, c)) {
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

/// `Extended_Pictographic` (emoji-data.txt, Unicode 18.0): the characters emoji
/// sequences are made of, and the code points reserved for future emoji.
fn is_pictographic(c: char) -> bool {
    matches!(c, '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}' | '\u{2194}'..='\u{2199}' | '\u{21a9}'..='\u{21aa}' | '\u{231a}'..='\u{231b}' | '\u{2328}' | '\u{23cf}' | '\u{23e9}'..='\u{23f3}' | '\u{23f8}'..='\u{23fa}' | '\u{24c2}' | '\u{25aa}'..='\u{25ab}' | '\u{25b6}' | '\u{25c0}' | '\u{25fb}'..='\u{25fe}' | '\u{2600}'..='\u{2604}' | '\u{260e}' | '\u{2611}' | '\u{2614}'..='\u{2615}' | '\u{2618}' | '\u{261d}' | '\u{2620}' | '\u{2622}'..='\u{2623}' | '\u{2626}' | '\u{262a}' | '\u{262e}'..='\u{262f}' | '\u{2638}'..='\u{263a}' | '\u{2640}' | '\u{2642}' | '\u{2648}'..='\u{2653}' | '\u{265f}'..='\u{2660}' | '\u{2663}' | '\u{2665}'..='\u{2666}' | '\u{2668}' | '\u{267b}' | '\u{267e}'..='\u{267f}' | '\u{2692}'..='\u{2697}' | '\u{2699}' | '\u{269b}'..='\u{269c}' | '\u{26a0}'..='\u{26a1}' | '\u{26a7}' | '\u{26aa}'..='\u{26ab}' | '\u{26b0}'..='\u{26b1}' | '\u{26bd}'..='\u{26be}' | '\u{26c4}'..='\u{26c5}' | '\u{26c8}' | '\u{26ce}'..='\u{26cf}' | '\u{26d1}' | '\u{26d3}'..='\u{26d4}' | '\u{26e9}'..='\u{26ea}' | '\u{26f0}'..='\u{26f5}' | '\u{26f7}'..='\u{26fa}' | '\u{26fd}' | '\u{2702}' | '\u{2705}' | '\u{2708}'..='\u{270d}' | '\u{270f}' | '\u{2712}' | '\u{2714}' | '\u{2716}' | '\u{271d}' | '\u{2721}' | '\u{2728}' | '\u{2733}'..='\u{2734}' | '\u{2744}' | '\u{2747}' | '\u{274c}' | '\u{274e}' | '\u{2753}'..='\u{2755}' | '\u{2757}' | '\u{2763}'..='\u{2764}' | '\u{2795}'..='\u{2797}' | '\u{27a1}' | '\u{27b0}' | '\u{27bf}' | '\u{2934}'..='\u{2935}' | '\u{2b05}'..='\u{2b07}' | '\u{2b1b}'..='\u{2b1c}' | '\u{2b50}' | '\u{2b55}' | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}' | '\u{1f004}' | '\u{1f02c}'..='\u{1f02f}' | '\u{1f094}'..='\u{1f09f}' | '\u{1f0af}'..='\u{1f0b0}' | '\u{1f0c0}' | '\u{1f0cf}'..='\u{1f0d0}' | '\u{1f0f6}'..='\u{1f0ff}' | '\u{1f170}'..='\u{1f171}' | '\u{1f17e}'..='\u{1f17f}' | '\u{1f18e}' | '\u{1f191}'..='\u{1f19a}' | '\u{1f1af}'..='\u{1f1e5}' | '\u{1f201}'..='\u{1f20f}' | '\u{1f21a}' | '\u{1f22f}' | '\u{1f232}'..='\u{1f23a}' | '\u{1f23c}'..='\u{1f23f}' | '\u{1f249}'..='\u{1f25f}' | '\u{1f266}'..='\u{1f321}' | '\u{1f324}'..='\u{1f393}' | '\u{1f396}'..='\u{1f397}' | '\u{1f399}'..='\u{1f39b}' | '\u{1f39e}'..='\u{1f3f0}' | '\u{1f3f3}'..='\u{1f3f5}' | '\u{1f3f7}'..='\u{1f3fa}' | '\u{1f400}'..='\u{1f4fd}' | '\u{1f4ff}'..='\u{1f53d}' | '\u{1f549}'..='\u{1f54e}' | '\u{1f550}'..='\u{1f567}' | '\u{1f56f}'..='\u{1f570}' | '\u{1f573}'..='\u{1f57a}' | '\u{1f587}' | '\u{1f58a}'..='\u{1f58d}' | '\u{1f590}' | '\u{1f595}'..='\u{1f596}' | '\u{1f5a4}'..='\u{1f5a5}' | '\u{1f5a8}' | '\u{1f5b1}'..='\u{1f5b2}' | '\u{1f5bc}' | '\u{1f5c2}'..='\u{1f5c4}' | '\u{1f5d1}'..='\u{1f5d3}' | '\u{1f5dc}'..='\u{1f5de}' | '\u{1f5e1}' | '\u{1f5e3}' | '\u{1f5e8}' | '\u{1f5ef}' | '\u{1f5f3}' | '\u{1f5fa}'..='\u{1f64f}' | '\u{1f680}'..='\u{1f6c5}' | '\u{1f6cb}'..='\u{1f6d2}' | '\u{1f6d5}'..='\u{1f6e5}' | '\u{1f6e9}' | '\u{1f6eb}'..='\u{1f6f0}' | '\u{1f6f3}'..='\u{1f6ff}' | '\u{1f7dc}'..='\u{1f7f0}' | '\u{1f80c}'..='\u{1f80f}' | '\u{1f848}'..='\u{1f84f}' | '\u{1f85a}'..='\u{1f85f}' | '\u{1f888}'..='\u{1f88f}' | '\u{1f8ae}'..='\u{1f8af}' | '\u{1f8bc}'..='\u{1f8bf}' | '\u{1f8c2}'..='\u{1f8cf}' | '\u{1f8d9}'..='\u{1f8ff}' | '\u{1f90c}'..='\u{1f93a}' | '\u{1f93c}'..='\u{1f945}' | '\u{1f947}'..='\u{1f9ff}' | '\u{1fa58}'..='\u{1fa5f}' | '\u{1fa6e}'..='\u{1faff}' | '\u{1fc00}'..='\u{1fffd}')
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
                "`{}` is not a name: a name starts with a letter or `_`",
                brief(raw)
            ))
        };
    }
    use unicode_normalization::UnicodeNormalization;
    // Checked as it is normalised, so a name that fails stops there, and
    // within the resource limits: NFKC can make a name many times longer.
    let mut name = String::new();
    for (k, c) in raw.nfkc().enumerate() {
        let ok = if k == 0 {
            c == '_' || unicode_ident::is_xid_start(c)
        } else {
            unicode_ident::is_xid_continue(c)
        };
        if !ok || class(c).is_some() {
            let shown: String = raw.nfkc().take(SHOWN_NAME + 1).collect();
            return Err(if shown == raw {
                format!(
                    "`{}` is not a name: a name starts with a letter or `_`",
                    brief(raw)
                )
            } else {
                format!(
                    "`{}` is not a name: as NFKC it is `{}`, which isn't an identifier",
                    brief(raw),
                    brief(&shown)
                )
            });
        }
        if k % 65_536 == 65_535 && !crate::limits::check() {
            return Err("the name is too long for the resource limits".into());
        }
        name.push(c);
    }
    if let Some(kw) = KEYWORDS
        .iter()
        .find(|&&k| k == name)
        .or_else(|| keyword_like(&name))
    {
        return Err(format!(
            "`{raw}` looks like the keyword `{kw}`; keywords are ASCII"
        ));
    }
    Ok(name.into())
}

/// The keyword whose UTS #39 skeleton `name`'s is (`truе`, with a Cyrillic
/// `е`, looks like `true`), for a name that isn't ASCII.
fn keyword_like(name: &str) -> Option<&'static &'static str> {
    use std::sync::OnceLock;
    static SKELETONS: OnceLock<Vec<String>> = OnceLock::new();
    let skeletons = SKELETONS.get_or_init(|| KEYWORDS.iter().map(|k| skeleton(k)).collect());
    // A skeleton is never shorter than its name (no character of a name is
    // ignorable): a long name can't look like a keyword, and most names are
    // only measured.
    let most = skeletons
        .iter()
        .map(|k| k.chars().count())
        .max()
        .unwrap_or(0);
    if name.is_ascii() || name.chars().nth(most).is_some() {
        return None;
    }
    // Nor can a name with an ASCII character whose skeleton is in none of
    // theirs (a digit, `_`, an uppercase letter): cheap, and it is most
    // names that get this far (`α2`).
    static ASCII: OnceLock<[bool; 128]> = OnceLock::new();
    let ascii = ASCII.get_or_init(|| {
        let mut ok = [false; 128];
        for (b, ok) in ok.iter_mut().enumerate() {
            let k = skeleton(&char::from(b as u8).to_string());
            *ok = k.chars().all(|c| skeletons.iter().any(|s| s.contains(c)));
        }
        ok
    });
    if name.bytes().any(|b| b < 128 && !ascii[b as usize]) {
        return None;
    }
    let s = skeleton(name);
    KEYWORDS
        .iter()
        .zip(skeletons)
        .find(|(_, k)| **k == s)
        .map(|(kw, _)| kw)
}

/// The UTS #39 skeleton of `s`.
fn skeleton(s: &str) -> String {
    unicode_security::skeleton(s).collect()
}

/// The most characters of a name or text a message quotes.
const SHOWN_NAME: usize = 200;

/// `s` cut to [`SHOWN_NAME`] characters, with `…` where it was cut: a
/// message quotes a name, not a megabyte.
pub fn brief(s: &str) -> std::borrow::Cow<'_, str> {
    match s.char_indices().nth(SHOWN_NAME) {
        Some((at, _)) => format!("{}…", &s[..at]).into(),
        None => s.into(),
    }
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
        assert_eq!(unicode_security::UNICODE_VERSION, (18, 0, 0));
        // `case-name` folds with the standard library's case tables.
        assert_eq!(char::UNICODE_VERSION, (18, 0, 0));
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
        // A look-alike of a keyword (UTS #39 skeleton) is the same error:
        // `truе` (Cyrillic е) reads as `true`.
        for (raw, kw) in [
            ("tru\u{435}", "true"),
            ("bl\u{430}nk", "blank"),
            ("\u{43e}r", "or"),
            ("l\u{456}mit", "limit"),
            ("t\u{430}ble", "table"),
            ("\u{455}ort", "sort"),
        ] {
            let e = ident(raw).unwrap_err();
            assert_eq!(
                e,
                format!("`{raw}` looks like the keyword `{kw}`; keywords are ASCII")
            );
        }
        for raw in [
            "\u{394}price",
            "\u{3c3}",
            "pre\u{e7}o",
            "tru\u{435}x",
            "T\u{3a1}UE",
        ] {
            assert!(ident(raw).is_ok(), "{raw:?}");
        }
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

    #[test]
    fn joiners_and_selectors_are_exempt_only_inside_emoji() {
        for emoji in [
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "\u{2764}\u{fe0f}",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",
            "\u{1f9d1}\u{1f3fd}\u{200d}\u{1f4bb}",
            "1\u{fe0f}\u{20e3}",
            "a \u{2764}\u{fe0f} b",
        ] {
            assert_eq!(escape(emoji), emoji);
            assert_eq!(invisible_in(emoji), None, "{emoji:?}");
        }
        for (text, shown) in [
            ("admin\u{200d}", "admin\\u{200d}"),
            ("admin\u{fe0f}", "admin\\u{fe0f}"),
            ("a\u{200d}b", "a\\u{200d}b"),
            ("\u{1f468}\u{200d}x", "\u{1f468}\\u{200d}x"),
            // Two emoji that no recognised ZWJ sequence joins show as two.
            ("\u{1f44d}\u{200d}\u{1f44d}", "\u{1f44d}\\u{200d}\u{1f44d}"),
            // Nor does a family of five, or a skin tone make one.
            (
                "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}\u{200d}\u{1f466}",
                "\u{1f468}\\u{200d}\u{1f469}\\u{200d}\u{1f467}\\u{200d}\u{1f466}\\u{200d}\u{1f466}",
            ),
            (
                "\u{1f44d}\u{1f3fb}\u{200d}\u{1f44d}",
                "\u{1f44d}\u{1f3fb}\\u{200d}\u{1f44d}",
            ),
            // Text presentation (VS15) or a skin tone on an emoji that takes
            // none breaks a sequence: the two show as two.
            (
                "\u{1f3f3}\u{fe0e}\u{200d}\u{1f308}",
                "\u{1f3f3}\u{fe0e}\\u{200d}\u{1f308}",
            ),
            (
                "\u{1f3f3}\u{1f3fb}\u{200d}\u{1f308}",
                "\u{1f3f3}\u{1f3fb}\\u{200d}\u{1f308}",
            ),
            ("1\u{fe0f}", "1\\u{fe0f}"),
            ("\u{6f22}\u{e0100}", "\u{6f22}\\u{e0100}"),
        ] {
            assert_eq!(escape(text), shown, "{text:?}");
            assert!(invisible_in(text).is_some(), "{text:?}");
        }
        // Alone, with nothing around it, a joiner is escaped.
        assert!(is_escaped('\u{200d}'));
    }

    #[test]
    fn a_long_name_is_cut_in_messages() {
        let raw = "\u{fdfa}".repeat(100_000);
        let e = ident(&raw).unwrap_err();
        assert!(e.chars().count() < 600, "{} characters", e.chars().count());
        assert!(e.contains('…'), "{e}");
        let long = "x".repeat(300);
        let (msg, hint) = crate::resolve::unknown_name(&long, [long[1..].to_string()].iter());
        assert!(msg.chars().count() < 300, "{msg}");
        assert_eq!(hint, None, "no suggestions for a name this long");
        assert_eq!(brief("abc"), "abc");
    }

    #[test]
    fn the_ignorable_table_is_unicode_18() {
        // A UTS #39 skeleton drops exactly the Default_Ignorable_Code_Point
        // characters (unicode-security, Unicode 18.0).
        assert_eq!(unicode_security::UNICODE_VERSION, (18, 0, 0));
        // `case-name` folds with the standard library's case tables.
        assert_eq!(char::UNICODE_VERSION, (18, 0, 0));
        for c in (0..=0x10ffff).filter_map(char::from_u32) {
            let dropped = unicode_security::skeleton(c.encode_utf8(&mut [0; 4]))
                .next()
                .is_none();
            assert_eq!(is_default_ignorable(c), dropped, "{c:?}");
        }
    }
}
