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
}
