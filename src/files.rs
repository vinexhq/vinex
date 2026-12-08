//! Loading `.vx` and Markdown files (§14.5) and writing line edits back.

use crate::doc::SrcLine;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Shared,
    Isolated,
}

#[derive(Clone, Debug)]
pub struct Unit {
    pub mode: Mode,
    /// 0-based line of the opening fence, for Markdown blocks.
    pub fence: Option<usize>,
    pub lines: Vec<SrcLine>,
}

#[derive(Clone, Debug)]
pub struct File {
    pub path: PathBuf,
    pub display: String,
    pub lines: Vec<String>,
    pub crlf: bool,
    pub trailing_newline: bool,
    pub markdown: bool,
    pub units: Vec<Unit>,
}

pub fn load(path: &Path) -> std::io::Result<File> {
    let text = if path.as_os_str() == "-" {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut s)?;
        s
    } else {
        std::fs::read_to_string(path)?
    };
    Ok(from_text(path, &text))
}

pub fn from_text(path: &Path, text: &str) -> File {
    let crlf = text.contains("\r\n");
    let trailing_newline = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(text);
    let lines: Vec<String> = if text.is_empty() {
        Vec::new()
    } else {
        body.split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
            .collect()
    };
    let markdown = matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("md" | "markdown")
    );
    let units = if markdown {
        markdown_units(&lines)
    } else {
        vec![Unit {
            mode: Mode::Shared,
            fence: None,
            lines: lines
                .iter()
                .enumerate()
                .map(|(no, t)| SrcLine {
                    no,
                    text: t.clone(),
                })
                .collect(),
        }]
    };
    File {
        path: path.to_path_buf(),
        display: path.display().to_string(),
        lines,
        crlf,
        trailing_newline,
        markdown,
        units,
    }
}

fn markdown_units(lines: &[String]) -> Vec<Unit> {
    let mut shared = Unit {
        mode: Mode::Shared,
        fence: None,
        lines: Vec::new(),
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        if let Some(info) = t.strip_prefix("```") {
            let info = info.trim();
            let mut j = i + 1;
            while j < lines.len() && !lines[j].trim_start().starts_with("```") {
                j += 1;
            }
            if let Some(attr) = info.strip_prefix("vinex") {
                if attr.is_empty() || attr.starts_with(' ') {
                    let body: Vec<SrcLine> = (i + 1..j)
                        .map(|no| SrcLine {
                            no,
                            text: lines[no].clone(),
                        })
                        .collect();
                    match attr.trim() {
                        "" => {
                            if !shared.lines.is_empty() {
                                shared.lines.push(SrcLine {
                                    no: i,
                                    text: String::new(),
                                });
                            }
                            shared.lines.extend(body);
                        }
                        "isolated" => out.push(Unit {
                            mode: Mode::Isolated,
                            fence: Some(i),
                            lines: body,
                        }),
                        _ => {} // `skip` and unknown attributes are not evaluated.
                    }
                }
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    if !shared.lines.is_empty() {
        out.insert(0, shared);
    }
    out
}

/// A replacement of bytes `start..end` on one line, or a whole new line
/// inserted before `line` when `insert` is set.
#[derive(Clone, Debug)]
pub struct Edit {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub insert: bool,
}

pub fn apply(file: &File, edits: &[Edit]) -> String {
    let mut lines = file.lines.clone();
    let mut by_line: Vec<&Edit> = edits.iter().filter(|e| !e.insert).collect();
    by_line.sort_by_key(|e| std::cmp::Reverse((e.line, e.start)));
    for e in by_line {
        let l = &mut lines[e.line];
        let end = e.end.min(l.len());
        let start = e.start.min(end);
        l.replace_range(start..end, &e.text);
    }
    let mut inserts: Vec<&Edit> = edits.iter().filter(|e| e.insert).collect();
    inserts.sort_by_key(|e| std::cmp::Reverse(e.line));
    for e in inserts {
        lines.insert(e.line, e.text.clone());
    }
    let nl = if file.crlf { "\r\n" } else { "\n" };
    let mut s = lines.join(nl);
    if file.trailing_newline {
        s.push_str(nl);
    }
    s
}
