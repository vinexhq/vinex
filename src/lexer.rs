//! Expression tokenizer. Tokens record whether whitespace preceded them,
//! because units must follow a number after a space and contain no spaces.

use crate::dates;
use crate::text::{ident, is_name_char, is_name_start, may_be_classed, refused, Place};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(String),
    Str(String),
    Date(i64),
    Ident(String),
    /// `$name`: forces top-level resolution.
    Dollar(String),
    /// `@name`: a column of an enclosing row.
    At(String),
    Sym(&'static str),
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub start: usize,
    pub end: usize,
    /// Whitespace immediately before this token.
    pub sp: bool,
}

#[derive(Debug)]
pub struct LexError {
    pub msg: String,
    /// Byte span of the offending text.
    pub pos: usize,
    pub end: usize,
    pub hint: Option<String>,
}

impl LexError {
    fn at(msg: impl Into<String>, pos: usize, end: usize) -> LexError {
        LexError {
            msg: msg.into(),
            pos,
            end,
            hint: None,
        }
    }
}

const SYMS: &[&str] = &[
    "==", "!=", "<>", "<=", ">=", "??", "<", ">", "+", "-", "*", "/", "^", "&", "(", ")", "[", "]",
    ",", ".", ":", "=", "%", "‰",
];

/// Lexes a whole expression.
pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    Lexer::new(src).collect()
}

/// A declaration's tokens up to and including its first `=`, after checking
/// that the whole text lexes: the head is all a declaration reader needs
/// before the parser takes over at the `=` (`parse_from`).
pub fn lex_head(src: &str) -> Result<Vec<Token>, LexError> {
    let mut lx = Lexer::new(src);
    let mut head = Vec::new();
    for t in lx.by_ref() {
        let t = t?;
        let eq = t.tok == Tok::Sym("=");
        head.push(t);
        if eq {
            break;
        }
    }
    match lx.first_error() {
        Some(e) => Err(e),
        None => Ok(head),
    }
}

/// How many tokens are lexed between two checks of the resource limits.
const CHECK_EVERY: u32 = 4096;

/// Yields an expression's tokens one at a time, so a parser never holds them
/// all (a long expression's tokens would outweigh its syntax tree). Stops
/// after the first error.
pub struct Lexer<'s> {
    src: &'s str,
    /// Byte offset of the next character.
    pos: usize,
    /// The last token can end an operand (`-` after it subtracts, `.` reads a member).
    prev_operand: bool,
    failed: bool,
    /// Tokens until the resource limits are checked again.
    until_check: u32,
}

impl<'s> Lexer<'s> {
    pub fn new(src: &'s str) -> Lexer<'s> {
        Lexer::at(src, 0)
    }

    /// Lexes `src` from byte `pos`, as if a non-operand token (`=`) ended there.
    pub fn at(src: &'s str, pos: usize) -> Lexer<'s> {
        Lexer {
            src,
            pos,
            prev_operand: false,
            failed: false,
            until_check: CHECK_EVERY,
        }
    }

    /// Byte offset of the next character: where the rest of the text starts.
    pub fn offset(&self) -> usize {
        self.pos
    }

    /// The first error in the rest of the text, if any.
    pub fn first_error(&mut self) -> Option<LexError> {
        self.find_map(Result::err)
    }

    fn at_byte(&self, b: usize) -> Option<char> {
        self.src.get(b..).and_then(|s| s.chars().next())
    }

    fn token(&mut self) -> Option<Result<Token, LexError>> {
        let src = self.src;
        let at = |b: usize| self.at_byte(b);
        let mut i = self.pos;
        let mut sp = false;
        let tok = loop {
            let c = at(i)?;
            let start = i;
            // A line break between the lines of a declaration is whitespace;
            // any other dangerous character is an error here (§4.3).
            let line_break = c == '\n' || (c == '\r' && at(i + 1) == Some('\n'));
            if let Some((msg, hint)) = refused(c, Place::Code).filter(|_| !line_break) {
                return Some(Err(LexError {
                    msg,
                    pos: start,
                    end: start + c.len_utf8(),
                    hint: Some(hint),
                }));
            }
            if c.is_whitespace() {
                sp = true;
                i += c.len_utf8();
                continue;
            }
            // Date token: four or more digits, `-`, digits, `-`, digits, no spaces
            // (§4.4). Only valid `YYYY-MM-DD` dates are accepted.
            if c.is_ascii_digit() {
                if let Some(j) = date_token_end(src.as_bytes(), i) {
                    let text = &src[start..j];
                    let d = match dates::parse_token(text) {
                        Ok(d) => d,
                        Err(msg) => {
                            return Some(Err(LexError {
                                msg,
                                pos: start,
                                end: j,
                                hint: Some(format!(
                                    "for subtraction, put spaces around `-`: {}",
                                    text.replace('-', " - ")
                                )),
                            }))
                        }
                    };
                    break (Tok::Date(d), start, j);
                }
            }
            let leading_dot = c == '.'
                && at(i + 1).map(|c| c.is_ascii_digit()).unwrap_or(false)
                && !self.prev_operand;
            if c.is_ascii_digit() || leading_dot {
                let mut j = i;
                while at(j)
                    .map(|c| c.is_ascii_digit() || c == '_')
                    .unwrap_or(false)
                {
                    j += 1;
                }
                // `1._5` is one (invalid) number, not a member `_5` of `1`.
                let fraction = |k: usize| at(k).is_some_and(|c| c.is_ascii_digit());
                if at(j) == Some('.')
                    && (fraction(j + 1) || (at(j + 1) == Some('_') && fraction(j + 2)))
                {
                    j += 1;
                    while at(j)
                        .map(|c| c.is_ascii_digit() || c == '_')
                        .unwrap_or(false)
                    {
                        j += 1;
                    }
                }
                if matches!(at(j), Some('e') | Some('E')) {
                    let k = if matches!(at(j + 1), Some('+') | Some('-')) {
                        j + 2
                    } else {
                        j + 1
                    };
                    if at(k).map(|c| c.is_ascii_digit()).unwrap_or(false) {
                        j = k;
                        while at(j).map(|c| c.is_ascii_digit()).unwrap_or(false) {
                            j += 1;
                        }
                    }
                }
                break (Tok::Num(src[start..j].to_string()), start, j);
            }
            if c == '$' || c == '@' || is_name_start(c) {
                let dollar = c == '$' || c == '@';
                let name_start = if dollar { i + 1 } else { start };
                // `$5`, `5 $`: a currency symbol, not a `$name` (§4.4).
                if c == '$'
                    && at(name_start).is_none_or(|c| c.is_ascii_digit() || c.is_whitespace())
                {
                    return Some(Err(LexError::at(CURRENCY_SYMBOL, start, start + 1)));
                }
                if dollar && !at(name_start).is_some_and(is_name_start) {
                    return Some(Err(LexError::at(
                        format!("expected a name after `{c}`"),
                        start,
                        start + 1,
                    )));
                }
                let mut j = name_start;
                while let Some(c) = at(j).filter(|&c| is_name_char(c)) {
                    j += c.len_utf8();
                }
                // The name is the run's NFKC form (§4.3); the span is the
                // text as written.
                let name = match ident(&src[name_start..j]) {
                    Ok(name) => name.into_owned(),
                    Err(msg) => return Some(Err(LexError::at(msg, name_start, j))),
                };
                let tok = match c {
                    '$' => Tok::Dollar(name),
                    '@' => Tok::At(name),
                    _ => Tok::Ident(name),
                };
                break (tok, start, j);
            }
            if c == '"' {
                let mut j = i + 1;
                let mut s = String::new();
                loop {
                    // Raw text that reorders, breaks or hides what is shown
                    // is refused; its `\u{…}` escape is not (§4.4).
                    let bytes = src.as_bytes();
                    let raw = if bytes.get(j) == Some(&b'\\') {
                        j + 1
                    } else {
                        j
                    };
                    if let Some(c) = bytes
                        .get(raw)
                        .filter(|&&b| may_be_classed(b))
                        .and_then(|_| at(raw))
                        // A line break ends the string (an error of its
                        // own); a lone CR is refused like any control.
                        .filter(|&c| c != '\n' && !(c == '\r' && at(raw + 1) == Some('\n')))
                    {
                        if let Some((msg, hint)) = refused(c, Place::Text) {
                            return Some(Err(LexError {
                                msg,
                                pos: raw,
                                end: raw + c.len_utf8(),
                                hint: Some(hint),
                            }));
                        }
                    }
                    match at(j) {
                        None => {
                            return Some(Err(LexError::at("unterminated string", start, start + 1)))
                        }
                        Some('"') => break,
                        // A string ends on its line: `calc` annotates and splits
                        // comments line by line.
                        Some('\n' | '\r') => {
                            let mut e = LexError::at(
                                "unterminated string: text can't span lines",
                                start,
                                start + 1,
                            );
                            e.hint = Some("write a line break as `\\n`".into());
                            return Some(Err(e));
                        }
                        Some('\\') if matches!(at(j + 1), Some('\n' | '\r')) => {
                            j += 1;
                            continue;
                        }
                        Some('\\') if at(j + 1) == Some('u') && at(j + 2) == Some('{') => {
                            // `\u{…}`: 1–6 hex digits naming a Unicode scalar value.
                            let digits = j + 3;
                            let mut k = digits;
                            while k < digits + 7 && at(k).is_some_and(|c| c.is_ascii_hexdigit()) {
                                k += 1;
                            }
                            let hex = &src[digits..k];
                            let c = (at(k) == Some('}'))
                                .then(|| u32::from_str_radix(hex, 16).ok())
                                .flatten()
                                .filter(|_| (1..=6).contains(&hex.len()))
                                .and_then(char::from_u32);
                            let Some(c) = c else {
                                let end = if at(k) == Some('}') { k + 1 } else { k };
                                let mut e = LexError::at(
                                    "invalid escape: `\\u{…}` takes 1 to 6 hex digits naming a Unicode character",
                                    j,
                                    end,
                                );
                                e.hint = Some("for example \"\\u{1b}\" or \"\\u{e9}\"".into());
                                return Some(Err(e));
                            };
                            s.push(c);
                            j = k + 1;
                        }
                        Some('\\') => {
                            match at(j + 1) {
                                Some('n') => s.push('\n'),
                                Some('t') => s.push('\t'),
                                Some(c @ ('"' | '\\' | '|')) => s.push(c),
                                Some(other) => {
                                    let mut e = LexError::at(
                                        if other.is_alphanumeric() || other.is_ascii_graphic() {
                                            format!("unknown escape `\\{other}`")
                                        } else {
                                            format!(
                                                "unknown escape: `\\` before U+{:04X}",
                                                other as u32
                                            )
                                        },
                                        j,
                                        j + 1 + other.len_utf8(),
                                    );
                                    e.hint = Some(
                                        "escapes are \\\" \\\\ \\n \\t \\| and \\u{…}; write \\\\ for a backslash"
                                            .into(),
                                    );
                                    return Some(Err(e));
                                }
                                None => {
                                    return Some(Err(LexError::at(
                                        "unterminated string",
                                        start,
                                        start + 1,
                                    )))
                                }
                            }
                            j += 1 + at(j + 1).map_or(1, char::len_utf8);
                        }
                        Some(ch) => {
                            s.push(ch);
                            j += ch.len_utf8();
                        }
                    }
                }
                break (Tok::Str(s), start, j + 1);
            }
            let rest = &src[start..];
            if let Some(sym) = SYMS.iter().find(|s| rest.starts_with(**s)) {
                break (Tok::Sym(sym), start, start + sym.len());
            }
            let msg = if is_currency_symbol(c) {
                CURRENCY_SYMBOL.to_string()
            } else {
                format!("unexpected character `{c}`")
            };
            return Some(Err(LexError::at(msg, start, start + c.len_utf8())));
        };
        let (tok, start, end) = tok;
        self.pos = end;
        self.prev_operand = matches!(
            tok,
            Tok::Ident(_) | Tok::Num(_) | Tok::Sym(")") | Tok::Sym("]")
        );
        Some(Ok(Token {
            tok,
            start,
            end,
            sp,
        }))
    }
}

impl Iterator for Lexer<'_> {
    type Item = Result<Token, LexError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        // A long text is lexed within the time and memory limits (§14.6):
        // once one is exceeded it ends here, and the command fails.
        self.until_check -= 1;
        if self.until_check == 0 {
            self.until_check = CHECK_EVERY;
            if !crate::limits::check() {
                self.failed = true;
                return None;
            }
        }
        let t = self.token();
        if matches!(t, Some(Err(_))) {
            self.failed = true;
        }
        t
    }
}

const CURRENCY_SYMBOL: &str = "currency symbols are not supported; use ISO codes such as USD";

/// A currency symbol: Unicode general category `Sc` (Unicode 18.0).
fn is_currency_symbol(c: char) -> bool {
    const SC: &[(u32, u32)] = &[
        (0x24, 0x24),
        (0xA2, 0xA5),
        (0x58F, 0x58F),
        (0x60B, 0x60B),
        (0x7FE, 0x7FF),
        (0x9F2, 0x9F3),
        (0x9FB, 0x9FB),
        (0xAF1, 0xAF1),
        (0xBF9, 0xBF9),
        (0xE3F, 0xE3F),
        (0x17DB, 0x17DB),
        (0x20A0, 0x20C1),
        (0xA838, 0xA838),
        (0xFDFC, 0xFDFC),
        (0xFE69, 0xFE69),
        (0xFF04, 0xFF04),
        (0xFFE0, 0xFFE1),
        (0xFFE5, 0xFFE6),
        (0x11FDD, 0x11FE0),
        (0x1E2FF, 0x1E2FF),
        (0x1ECB0, 0x1ECB0),
    ];
    let c = c as u32;
    SC.iter().any(|&(lo, hi)| (lo..=hi).contains(&c))
}

/// End (byte offset) of a date-shaped token starting at `i`: `\d{4,}-\d+-\d+`.
fn date_token_end(bytes: &[u8], i: usize) -> Option<usize> {
    let digits = |from: usize| {
        bytes
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let dash = |at: usize| bytes.get(at) == Some(&b'-');
    let y = digits(i);
    if y < 4 || !dash(i + y) {
        return None;
    }
    let m = digits(i + y + 1);
    if m == 0 || !dash(i + y + 1 + m) {
        return None;
    }
    let d = digits(i + y + m + 2);
    if d == 0 {
        return None;
    }
    Some(i + y + m + d + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex_err(src: &str) -> LexError {
        match lex(src) {
            Err(e) => e,
            Ok(t) => panic!(
                "{src}: lexed as {:?}",
                t.iter().map(|t| &t.tok).collect::<Vec<_>>()
            ),
        }
    }

    fn text(src: &str) -> String {
        match lex(src).map(|t| t.into_iter().next().map(|t| t.tok)) {
            Ok(Some(Tok::Str(s))) => s,
            Ok(other) => panic!("{src}: lexed as {other:?}"),
            Err(e) => panic!("{src}: {}", e.msg),
        }
    }

    #[test]
    fn currency_symbols_are_refused_at_the_symbol() {
        for (src, at) in [
            ("$5", 0),
            ("5 $", 2),
            ("$ 5", 0),
            ("\u{a5}5", 0),
            ("1 + \u{20b9}", 4),
        ] {
            let e = lex_err(src);
            assert_eq!(
                e.msg, "currency symbols are not supported; use ISO codes such as USD",
                "{src}"
            );
            assert_eq!(e.pos, at, "{src}");
        }
        assert_eq!(lex_err("$(").msg, "expected a name after `$`");
    }

    #[test]
    fn an_unknown_escape_is_an_error() {
        for (src, at) in [(r#""a\qb""#, 2), (r#""\r""#, 1), ("\"\\\u{e9}\"", 1)] {
            let e = lex_err(src);
            assert!(e.msg.starts_with("unknown escape"), "{src}: {}", e.msg);
            assert_eq!(e.pos, at, "{src}");
        }
        assert_eq!(text(r#""\"\\\n\t\|""#), "\"\\\n\t|");
    }

    #[test]
    fn a_misplaced_underscore_stays_in_its_number() {
        for src in ["1._5", "1_.5", "1_", "1__2", "1_e5"] {
            let toks = lex(src).unwrap();
            assert_eq!(toks.len(), 1, "{src}");
            assert_eq!(toks[0].tok, Tok::Num(src.into()));
        }
    }

    #[test]
    fn text_escapes_unicode_scalar_values() {
        assert_eq!(text(r#""a\u{1b}b""#), "a\u{1b}b");
        assert_eq!(text(r#""\u{10FFFF}\u{e9}""#), "\u{10ffff}é");
    }

    #[test]
    fn a_malformed_unicode_escape_is_an_error() {
        for (src, span) in [
            (r#""\u{}""#, (1, 5)),
            (r#""\u{1234567}""#, (1, 12)),
            (r#""\u{0000041}""#, (1, 12)),
            (r#""\u{d800}""#, (1, 9)),
            (r#""\u{110000}""#, (1, 11)),
            (r#""\u{zz}""#, (1, 4)),
            (r#""\u{1b""#, (1, 6)),
        ] {
            let e = lex_err(src);
            assert!(e.msg.starts_with("invalid escape"), "{src}: {}", e.msg);
            assert_eq!((e.pos, e.end), span, "{src}");
        }
    }

    #[test]
    fn an_invalid_calendar_date_is_an_error_not_subtraction() {
        let e = lex_err("2026-02-29");
        assert_eq!(
            e.msg,
            "2026-02-29 is not a valid date (February 2026 has 28 days)"
        );
        assert_eq!((e.pos, e.end), (0, 10));
        assert_eq!(
            e.hint.as_deref(),
            Some("for subtraction, put spaces around `-`: 2026 - 02 - 29")
        );
    }

    #[test]
    fn text_cannot_span_lines() {
        for src in ["\"a\nb\"", "\"a\\\nb\"", "\"a\r\nb\""] {
            let e = lex(src).unwrap_err();
            assert_eq!(
                e.msg, "unterminated string: text can't span lines",
                "{src:?}"
            );
            assert_eq!(e.hint.as_deref(), Some("write a line break as `\\n`"));
        }
        assert!(lex("\"a\\nb\"").is_ok());
    }

    #[test]
    fn the_lexer_yields_tokens_one_at_a_time() {
        let mut lx = Lexer::new("1 + é_x \"ü\"");
        let mut next = || {
            let t = lx.next().unwrap().unwrap();
            (t.tok, t.start, t.end, t.sp)
        };
        assert_eq!(next(), (Tok::Num("1".into()), 0, 1, false));
        assert_eq!(next(), (Tok::Sym("+"), 2, 3, true));
        assert_eq!(next(), (Tok::Ident("é_x".into()), 4, 8, true));
        assert_eq!(next(), (Tok::Str("ü".into()), 9, 13, true));
        assert!(lx.next().is_none());
        let mut lx = Lexer::new("1 # 2");
        assert!(lx.next().unwrap().is_ok());
        assert!(lx.next().unwrap().is_err());
        assert!(lx.next().is_none(), "nothing after an error");
    }

    #[test]
    fn a_dangerous_character_in_code_is_named_at_its_place() {
        for (src, at, says) in [
            ("a\u{200c}b", 1, "U+200C ZERO WIDTH NON-JOINER is invisible"),
            ("price\u{3164} + 1", 5, "U+3164 HANGUL FILLER"),
            ("a\u{b7}b", 1, "U+00B7 MIDDLE DOT reads as multiplication"),
            ("1 +\u{2028}2", 3, "U+2028 LINE SEPARATOR"),
            ("1 +\u{85}2", 3, "U+0085 NEXT LINE"),
            ("1\u{c}+ 2", 1, "U+000C FORM FEED"),
            ("x\u{202e} + 1", 1, "U+202E RIGHT-TO-LEFT OVERRIDE"),
        ] {
            let e = lex_err(src);
            assert!(e.msg.starts_with(says), "{src:?}: {}", e.msg);
            let len = src[at..].chars().next().unwrap().len_utf8();
            assert_eq!((e.pos, e.end), (at, at + len), "{src:?}");
        }
    }

    #[test]
    fn text_refuses_characters_that_reorder_break_or_hide_it() {
        for (src, at, says) in [
            ("\"ab\u{202e}cd\"", 3, "U+202E RIGHT-TO-LEFT OVERRIDE"),
            ("\"a\u{2028}b\"", 2, "U+2028 LINE SEPARATOR"),
            ("\"a\u{e0041}\"", 2, "U+E0041 TAG LATIN CAPITAL LETTER A"),
            ("\"a\\\u{202e}\"", 3, "U+202E"),
        ] {
            let e = lex_err(src);
            assert!(e.msg.starts_with(says), "{src:?}: {}", e.msg);
            assert_eq!(e.pos, at, "{src:?}");
            assert!(e.hint.unwrap().contains("`\\u{"), "{src:?}");
        }
        assert_eq!(
            text("\"a\u{200b}\u{b7}\u{200d}\""),
            "a\u{200b}\u{b7}\u{200d}"
        );
    }

    #[test]
    fn names_are_lexed_as_their_nfkc_form() {
        let toks =
            |src: &str| -> Vec<Tok> { lex(src).unwrap().into_iter().map(|t| t.tok).collect() };
        assert_eq!(
            toks("x\u{b2} + $\u{ff50}\u{ff52}\u{ff49}\u{ff43}\u{ff45} * @\u{3371}"),
            [
                Tok::Ident("x2".into()),
                Tok::Sym("+"),
                Tok::Dollar("price".into()),
                Tok::Sym("*"),
                Tok::At("hPa".into()),
            ]
        );
        let t = &lex("cafe\u{301} ").unwrap()[0];
        assert_eq!((t.start, t.end), (0, 6), "the span is the text as written");
        let e = lex_err("1 + \u{1d42d}\u{1d42b}\u{1d42e}\u{1d41e}");
        assert!(e.msg.contains("looks like the keyword `true`"), "{}", e.msg);
        assert_eq!((e.pos, e.end), (4, 20));
        let e = lex_err("y = \u{bd}");
        assert!(e.msg.starts_with("`\u{bd}` is not a name"), "{}", e.msg);
        // A space is not part of a name, whatever its form.
        assert_eq!(toks("x\u{a0}y").len(), 2);
    }
}
