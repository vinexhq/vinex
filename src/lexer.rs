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
    pub pos: usize,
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
        // Date: YYYY-MM-DD with no spaces.
        if c.is_ascii_digit() && i + 10 <= chars.len() {
            let s: String = chars[i..i + 10].iter().map(|c| c.1).collect();
            let next_ok = at(i + 10).map(|c| !c.is_alphanumeric()).unwrap_or(true);
            if next_ok {
                if let Some(d) = dates::parse_iso(&s) {
                    toks.push(Token {
                        tok: Tok::Date(d),
                        start,
                        end: off(i + 10),
                        sp,
                    });
                    i += 10;
                    sp = false;
                    continue;
                }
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
                return Err(LexError {
                    msg: "expected a name after `$`".into(),
                    pos: start,
                });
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
                    None => {
                        return Err(LexError {
                            msg: "unterminated string".into(),
                            pos: start,
                        })
                    }
                    Some('"') => break,
                    Some('\\') => {
                        match at(j + 1) {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => {
                                return Err(LexError {
                                    msg: "unterminated string".into(),
                                    pos: start,
                                })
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
        return Err(LexError { msg, pos: start });
    }
    Ok(toks)
}
