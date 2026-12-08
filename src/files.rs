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

/// Why a file argument couldn't be read or written.
#[derive(Debug)]
pub enum FileError {
    /// Not a file vinex reads (SPEC §14.6): `error[path]`, exit 2.
    Path(String),
    /// Larger than [`MAX_INPUT`]: `error[limit]` at line 1, exit 1.
    TooLarge,
    /// Missing or unreadable: exit 2.
    Io(std::io::Error),
    /// Can't be written: exit 2.
    Write(std::io::Error),
}

/// The most vinex reads from a file or stdin (SPEC §14.6).
pub const MAX_INPUT: u64 = 50 * 1024 * 1024;
pub const TOO_LARGE: &str = "the input is larger than 50 MB, the most vinex reads";

/// Reads at most [`MAX_INPUT`] bytes (one more to tell that there is more).
fn read_bounded(r: impl std::io::Read) -> Result<String, FileError> {
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut r.take(MAX_INPUT + 1), &mut buf).map_err(FileError::Io)?;
    if buf.len() as u64 > MAX_INPUT {
        return Err(FileError::TooLarge);
    }
    String::from_utf8(buf)
        .map_err(|e| FileError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))
}

/// For a name ending in `.vx`, `.md` or `.markdown` (in any case), whether
/// it is Markdown; `None` for any other name.
pub fn markdown_name(path: &Path) -> Option<bool> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "vx" => Some(false),
        "md" | "markdown" => Some(true),
        _ => None,
    }
}

fn refuse(path: &Path) -> FileError {
    FileError::Path(format!(
        "vinex reads .vx and Markdown files; refusing `{}`",
        path.display()
    ))
}

/// Whether `calc` or `set --write` may write `path` (not stdin): never
/// through a symlink, and only when the current user may write it, even if
/// nothing would change.
pub fn check_writable(path: &Path) -> Result<(), FileError> {
    let meta = std::fs::symlink_metadata(path).map_err(FileError::Write)?;
    if meta.file_type().is_symlink() {
        return Err(FileError::Path(format!(
            "refusing to write through the symlink `{}`; run vinex on its target",
            path.display()
        )));
    }
    // Opening for writing (without truncating) changes nothing; it asks the
    // OS whether this user may write the file, ACLs included.
    match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Err(FileError::Path(
            format!("`{}` is read-only", path.display()),
        )),
        Err(e) => Err(FileError::Write(e)),
    }
}

/// Loads a file argument; `-` reads stdin, as Markdown when `stdin_markdown`.
pub fn load(path: &Path, stdin_markdown: bool) -> Result<File, FileError> {
    if path.as_os_str() == "-" {
        let s = read_bounded(std::io::stdin().lock())?;
        return Ok(from_text(path, &s, stdin_markdown));
    }
    markdown_name(path).ok_or_else(|| refuse(path))?;
    // The type is checked before opening, so a FIFO or device never blocks,
    // and symlinks are resolved: the target decides what is read.
    if !std::fs::metadata(path).map_err(FileError::Io)?.is_file() {
        return Err(refuse(path));
    }
    let link = std::fs::symlink_metadata(path).map_err(FileError::Io)?;
    let resolved = if link.file_type().is_symlink() {
        std::fs::canonicalize(path).map_err(FileError::Io)?
    } else {
        path.to_path_buf()
    };
    let markdown = markdown_name(&resolved).ok_or_else(|| refuse(path))?;
    let f = std::fs::File::open(&resolved).map_err(FileError::Io)?;
    let meta = f.metadata().map_err(FileError::Io)?;
    if !meta.is_file() {
        return Err(refuse(path));
    }
    if meta.len() > MAX_INPUT {
        return Err(FileError::TooLarge);
    }
    let text = read_bounded(f)?;
    Ok(from_text(path, &text, markdown))
}

pub fn from_text(path: &Path, text: &str, markdown: bool) -> File {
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
