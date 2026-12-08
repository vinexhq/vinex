//! Expression tokenizer. Tokens record whether whitespace preceded them,
//! because units must follow a number after a space and contain no spaces.

use crate::dates;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(String),
    Str(String),
    Date(i64),
    Ident(String),
    /// `$name`: forces top-level resolution.
    Dollar(String),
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

pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    let mut toks: Vec<Token> = Vec::new();
    let chars: Vec<(usize, char)> = src.char_indices().collect();
    let at = |i: usize| chars.get(i).map(|c| c.1);
    let off = |i: usize| chars.get(i).map(|c| c.0).unwrap_or(src.len());
    let mut i = 0;
    let mut sp = false;
    while i < chars.len() {
        let c = chars[i].1;
        let start = chars[i].0;
        if c.is_whitespace() {
            sp = true;
            i += 1;
            continue;
        }
        // Date token: four or more digits, `-`, digits, `-`, digits, no spaces
        // (§4.4). Only valid `YYYY-MM-DD` dates are accepted.
        if c.is_ascii_digit() {
            if let Some(j) = date_token_end(&chars, i) {
                let end = off(j);
                let text = &src[start..end];
                let d = dates::parse_token(text).map_err(|msg| LexError {
                    msg,
                    pos: start,
                    end,
                    hint: Some(format!(
                        "for subtraction, put spaces around `-`: {}",
                        text.replace('-', " - ")
                    )),
                })?;
                toks.push(Token {
                    tok: Tok::Date(d),
                    start,
                    end,
                    sp,
                });
                i = j;
                sp = false;
                continue;
            }
        }
        let prev_is_operand = matches!(
            toks.last().map(|t| &t.tok),
            Some(Tok::Ident(_)) | Some(Tok::Num(_)) | Some(Tok::Sym(")")) | Some(Tok::Sym("]"))
        );
        let leading_dot =
            c == '.' && at(i + 1).map(|c| c.is_ascii_digit()).unwrap_or(false) && !prev_is_operand;
        if c.is_ascii_digit() || leading_dot {
            let mut j = i;
            while at(j)
                .map(|c| c.is_ascii_digit() || c == '_')
                .unwrap_or(false)
            {
                j += 1;
            }
            if at(j) == Some('.') && at(j + 1).map(|c| c.is_ascii_digit()).unwrap_or(false) {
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
            let text = &src[start..off(j)];
            toks.push(Token {
                tok: Tok::Num(text.to_string()),
                start,
                end: off(j),
                sp,
            });
            i = j;
            sp = false;
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            let dollar = c == '$';
            let mut j = if dollar { i + 1 } else { i };
            if dollar
                && !at(j)
                    .map(|c| c.is_alphabetic() || c == '_')
                    .unwrap_or(false)
            {
                return Err(LexError::at("expected a name after `$`", start, start + 1));
            }
            while at(j)
                .map(|c| c.is_alphanumeric() || c == '_')
                .unwrap_or(false)
            {
                j += 1;
            }
            let name_start = if dollar { off(i + 1) } else { start };
            let name = src[name_start..off(j)].to_string();
            let tok = if dollar {
                Tok::Dollar(name)
            } else {
                Tok::Ident(name)
            };
            toks.push(Token {
                tok,
                start,
                end: off(j),
                sp,
            });
            i = j;
            sp = false;
            continue;
        }
        if c == '"' {
            let mut j = i + 1;
            let mut s = String::new();
            loop {
                match at(j) {
                    None => return Err(LexError::at("unterminated string", start, start + 1)),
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
                        return Err(e);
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
                        let hex: String = (digits..k).filter_map(at).collect();
                        let c = (at(k) == Some('}'))
                            .then(|| u32::from_str_radix(&hex, 16).ok())
                            .flatten()
                            .filter(|_| (1..=6).contains(&hex.len()))
                            .and_then(char::from_u32);
                        let Some(c) = c else {
                            let end = if at(k) == Some('}') { k + 1 } else { k };
                            let mut e = LexError::at(
                                "invalid escape: `\\u{…}` takes 1 to 6 hex digits naming a Unicode character",
                                off(j),
                                off(end),
                            );
                            e.hint = Some("for example \"\\u{1b}\" or \"\\u{e9}\"".into());
                            return Err(e);
                        };
                        s.push(c);
                        j = k + 1;
                    }
                    Some('\\') => {
                        match at(j + 1) {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => {
                                return Err(LexError::at("unterminated string", start, start + 1))
                            }
                        }
                        j += 2;
                    }
                    Some(ch) => {
                        s.push(ch);
                        j += 1;
                    }
                }
            }
            toks.push(Token {
                tok: Tok::Str(s),
                start,
                end: off(j + 1),
                sp,
            });
            i = j + 1;
            sp = false;
            continue;
        }
        let rest = &src[start..];
        if let Some(sym) = SYMS.iter().find(|s| rest.starts_with(**s)) {
            let n = sym.chars().count();
            toks.push(Token {
                tok: Tok::Sym(sym),
                start,
                end: off(i + n),
                sp,
            });
            i += n;
            sp = false;
            continue;
        }
        let msg = if c == '$' || c == '€' || c == '£' {
            format!("unexpected `{c}`: currency symbols are not supported, use ISO codes such as USD or EUR")
        } else {
            format!("unexpected character `{c}`")
        };
        return Err(LexError::at(msg, start, start + c.len_utf8()));
    }
    Ok(toks)
}

/// End (char index) of a date-shaped token starting at `i`: `\d{4,}-\d+-\d+`.
fn date_token_end(chars: &[(usize, char)], i: usize) -> Option<usize> {
    let digits = |from: usize| {
        chars[from..]
            .iter()
            .take_while(|c| c.1.is_ascii_digit())
            .count()
    };
    let dash = |at: usize| chars.get(at).map(|c| c.1) == Some('-');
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
}
