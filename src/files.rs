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

fn symlink_refused(path: &Path) -> FileError {
    FileError::Path(format!(
        "refusing to write through the symlink `{}`; run vinex on its target",
        path.display()
    ))
}

/// Whether `calc` or `set --write` may write `path` (not stdin): never
/// through a symlink, and only when the current user may write it, even if
/// nothing would change.
pub fn check_writable(path: &Path) -> Result<(), FileError> {
    let meta = std::fs::symlink_metadata(path).map_err(FileError::Write)?;
    if meta.file_type().is_symlink() {
        return Err(symlink_refused(path));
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

/// Writes `text` to `path` (not stdin) so a crash or a full disk never leaves
/// a half-written file: the text goes to a new file in the same directory,
/// which then replaces the original (SPEC §14.6). When replacing would change
/// the file's identity (several hard links, another owner, a group that can't
/// be kept) or the new file can't be created, the file is overwritten in
/// place instead, with its new content prepared in full first.
pub fn save(path: &Path, text: &str) -> Result<(), FileError> {
    let meta = std::fs::symlink_metadata(path).map_err(FileError::Write)?;
    if meta.file_type().is_symlink() {
        // Checked before evaluating; the link may have appeared since.
        return Err(symlink_refused(path));
    }
    if !several_links(path, &meta) {
        if let Some((tmp, f)) = create_temp(path) {
            return match replace(path, &tmp, f, text, &meta) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    let _ = std::fs::remove_file(&tmp);
                    write_in_place(path, text)
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    Err(FileError::Write(e))
                }
            };
        }
    }
    write_in_place(path, text)
}

fn write_in_place(path: &Path, text: &str) -> Result<(), FileError> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(FileError::Write)?;
    f.write_all(text.as_bytes())
        .and_then(|()| f.set_len(text.len() as u64))
        .and_then(|()| f.sync_all())
        .map_err(FileError::Write)
}

/// The directory `path` is in (`.` for a bare name).
fn dir_of(path: &Path) -> &Path {
    match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    }
}

/// An unpredictable 64-bit number: `RandomState` is seeded by the OS.
fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    h.write_u128(now);
    h.write_u32(std::process::id());
    h.finish()
}

/// Creates `.<name>.vinex-<random>` next to `path`, exclusively, readable
/// only by its owner until it takes the original's permissions.
fn create_temp(path: &Path) -> Option<(PathBuf, std::fs::File)> {
    let name = path.file_name()?.to_string_lossy();
    for _ in 0..8 {
        let tmp = dir_of(path).join(format!(".{name}.vinex-{:016x}", random()));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        match opts.open(&tmp) {
            Ok(f) => return Some((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

#[cfg(unix)]
fn several_links(_path: &Path, meta: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(meta) > 1
}

/// Moves `text` into place through `tmp`; `Ok(false)` when replacing would
/// change the file's owner or group.
#[cfg(unix)]
fn replace(
    path: &Path,
    tmp: &Path,
    mut f: std::fs::File,
    text: &str,
    meta: &std::fs::Metadata,
) -> std::io::Result<bool> {
    use std::io::Write;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let new = f.metadata()?;
    if new.uid() != meta.uid() {
        return Ok(false);
    }
    // The group first: changing it can clear the setgid bit.
    if new.gid() != meta.gid() && std::os::unix::fs::fchown(&f, None, Some(meta.gid())).is_err() {
        return Ok(false);
    }
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    f.set_permissions(std::fs::Permissions::from_mode(meta.mode() & 0o7777))?;
    drop(f);
    std::fs::rename(tmp, path)?;
    // Make the rename itself durable; not every system can sync a directory.
    if let Ok(d) = std::fs::File::open(dir_of(path)) {
        let _ = d.sync_all();
    }
    Ok(true)
}

/// Whether the file has other names; when it can't be told, assume so
/// (writing in place keeps every name right).
#[cfg(windows)]
fn several_links(path: &Path, _meta: &std::fs::Metadata) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let Ok(f) = std::fs::File::open(path) else {
        return true;
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `f` keeps the handle open for the whole call, and `info` is a
    // valid, writable BY_HANDLE_FILE_INFORMATION.
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) };
    ok == 0 || info.nNumberOfLinks > 1
}

/// Moves `text` into place through `tmp` with `ReplaceFileW`, which keeps the
/// original's attributes and security. Fails, keeping the original, when
/// another program holds the file open without sharing deletion.
#[cfg(windows)]
fn replace(
    path: &Path,
    tmp: &Path,
    mut f: std::fs::File,
    text: &str,
    _meta: &std::fs::Metadata,
) -> std::io::Result<bool> {
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_MERGE_ERRORS};
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
    let (target, replacement) = (wide(path), wide(tmp));
    // SAFETY: both names are NUL-terminated UTF-16 strings that outlive the
    // call; the optional backup name and reserved pointers are null.
    let ok = unsafe {
        ReplaceFileW(
            target.as_ptr(),
            replacement.as_ptr(),
            std::ptr::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(true)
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
