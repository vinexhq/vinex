//! Loading `.vx` and Markdown files (§14.5) and writing line edits back.

use crate::doc::{Diag, Sev, SrcLine};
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
    /// Whether the text started with a byte order mark. It isn't part of
    /// the first line; a write puts it back first.
    pub bom: bool,
    pub lines: Vec<String>,
    /// Each line's ending as read (`"\n"`, `"\r\n"`; the last line's may be
    /// `""` or a lone `"\r"`), so untouched lines are written back as they were.
    pub endings: Vec<&'static str>,
    pub markdown: bool,
    pub units: Vec<Unit>,
    /// For each line, whether and where vinex may write into it. Edits are
    /// made in unit text and land here.
    pub places: Vec<Place>,
    /// Errors and warnings about the file's structure, before evaluation:
    /// how its Markdown blocks were read.
    pub diags: Vec<Diag>,
}

/// Whether vinex may write into a line of a file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Not evaluated: prose, another code block, a `skip` or nested block.
    Outside,
    /// Evaluated, but its text isn't the file's bytes (a partial tab under
    /// an indented fence): never written.
    Unmapped,
    /// Evaluated; its unit text starts at this byte column: every line of a
    /// `.vx` file, and the content lines of Markdown blocks that map back.
    At(usize),
}

/// Why a file argument couldn't be read or written.
#[derive(Debug)]
pub enum FileError {
    /// Not a file vinex reads (SPEC §14.6): `error[path]`, exit 2.
    Path(String),
    /// Larger than [`MAX_INPUT`]: `error[limit]` at line 1, exit 1.
    TooLarge,
    /// Not UTF-8 text: `error[parse]` at `line`:`col` (1-based, in
    /// characters), exit 1. Nothing else from the file is printed.
    Encoding {
        line: usize,
        col: usize,
        msg: String,
        hint: Option<&'static str>,
    },
    /// Missing or unreadable: exit 2.
    Io(std::io::Error),
    /// Can't be written: exit 2.
    Write(std::io::Error),
    /// Changed since vinex read it, so not written (D7): `error[path]`,
    /// exit 2, with a hint to run the command again.
    Changed(String),
    /// A bug in vinex was caught before writing (e.g. overlapping edits):
    /// exit 2, nothing written.
    Internal(String),
    /// The edited text is larger than [`MAX_INPUT`], so vinex couldn't
    /// read it back: `error[limit]`, exit 2, nothing written.
    WouldBeTooLarge,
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
    decode(buf)
}

/// The text of a file's bytes, which must be UTF-8 (SPEC §4.1).
fn decode(buf: Vec<u8>) -> Result<String, FileError> {
    let bom = buf.starts_with(b"\xEF\xBB\xBF");
    // UTF-16 and UTF-32 start with a byte order mark (`FF FE 00 00` is
    // UTF-32's), or have a NUL among their first four bytes unless the
    // file is UTF-16 starting with two characters beyond U+00FF (then the
    // first NUL, after them, is reported where it is).
    let wide = buf.starts_with(b"\xFF\xFE")
        || buf.starts_with(b"\xFE\xFF")
        || (!bom && buf.iter().take(4).any(|&b| b == 0));
    if wide {
        return Err(FileError::Encoding {
            line: 1,
            col: 1,
            msg: "this file is UTF-16 or UTF-32; vinex reads UTF-8".into(),
            hint: Some("save it as UTF-8"),
        });
    }
    // The first NUL or byte that isn't UTF-8, whichever comes first.
    let (buf, at, bad) = match String::from_utf8(buf) {
        Ok(text) => match text.find('\0') {
            None => return Ok(text),
            Some(at) => (text.into_bytes(), at, None),
        },
        Err(e) => {
            let end = e.utf8_error().valid_up_to();
            let buf = e.into_bytes();
            match buf[..end].iter().position(|&b| b == 0) {
                Some(at) => (buf, at, None),
                None => {
                    let b = buf[end];
                    (buf, end, Some(b))
                }
            }
        }
    };
    let msg = match bad {
        None => "a NUL byte (U+0000): this isn't UTF-8 text".to_string(),
        Some(b) => format!("invalid UTF-8: byte 0x{b:02X}"),
    };
    // Valid up to `at`; a byte order mark isn't in the first line.
    let before = std::str::from_utf8(&buf[if bom { 3 } else { 0 }..at]).unwrap_or_default();
    let line_start = before.rfind('\n').map_or(0, |k| k + 1);
    Err(FileError::Encoding {
        line: before.matches('\n').count() + 1,
        col: before[line_start..].chars().count() + 1,
        msg,
        hint: None,
    })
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

fn refuse(file: &str) -> FileError {
    FileError::Path(format!(
        "vinex reads .vx and Markdown files; refusing `{file}`"
    ))
}

fn symlink_refused(file: &str) -> FileError {
    FileError::Path(format!(
        "refusing to write through the symlink `{file}`; run vinex on its target"
    ))
}

fn changed_while_writing(file: &str) -> FileError {
    FileError::Path(format!(
        "`{file}` changed while vinex was writing it; nothing was written"
    ))
}

/// Where a write goes: on Unix, the file's directory, held open, and the
/// file's name in it, so every step of the write happens in that directory
/// whatever is renamed meanwhile; elsewhere its path. Messages name it as
/// `display`.
pub struct Dest {
    display: String,
    /// It was reached through a symlink, its last name (an MCP request's
    /// walk follows links): never written.
    link: bool,
    #[cfg(unix)]
    dir: std::os::fd::OwnedFd,
    #[cfg(unix)]
    name: std::ffi::CString,
    #[cfg(not(unix))]
    path: PathBuf,
}

impl Dest {
    /// The file `name` in the open directory `dir`, named `display`;
    /// `link`: reached through a symlink, never written.
    #[cfg(unix)]
    pub(crate) fn in_dir(
        display: String,
        link: bool,
        dir: std::os::fd::OwnedFd,
        name: &std::ffi::OsStr,
    ) -> Result<Dest, FileError> {
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::CString::new(name.as_bytes())
            .map_err(|_| FileError::Write(std::io::ErrorKind::InvalidInput.into()))?;
        Ok(Dest {
            display,
            link,
            dir,
            name,
        })
    }

    /// The file at `path`, named `display`; `link`: reached through a
    /// symlink, never written.
    #[cfg(not(unix))]
    pub(crate) fn at(display: String, link: bool, path: PathBuf) -> Dest {
        Dest {
            display,
            link,
            path,
        }
    }

    /// The file at `path`, a command-line argument (not stdin).
    pub fn path(path: &Path) -> Result<Dest, FileError> {
        let display = path.display().to_string();
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            use std::os::unix::fs::OpenOptionsExt;
            let invalid = || FileError::Write(std::io::ErrorKind::InvalidInput.into());
            let name = path.file_name().ok_or_else(invalid)?;
            let name = std::ffi::CString::new(name.as_bytes()).map_err(|_| invalid())?;
            let dir = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(crate::root::SEARCH | libc::O_CLOEXEC)
                .open(dir_of(path))
                .map_err(FileError::Write)?;
            Ok(Dest {
                display,
                link: false,
                dir: dir.into(),
                name,
            })
        }
        #[cfg(not(unix))]
        Ok(Dest {
            display,
            link: false,
            path: path.to_path_buf(),
        })
    }
}

#[cfg(unix)]
impl Dest {
    fn fd(&self) -> std::os::fd::RawFd {
        std::os::fd::AsRawFd::as_raw_fd(&self.dir)
    }

    /// Opens `name` in the directory, never following a link or waiting on
    /// a FIFO; a file it creates is its owner's only.
    fn open(&self, name: &std::ffi::CStr, flags: libc::c_int) -> std::io::Result<std::fs::File> {
        use std::os::fd::FromRawFd;
        let flags = flags | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
        // SAFETY: the directory descriptor is open while `self` lives, and
        // `name` is a C string; the mode is read only with O_CREAT.
        let fd = unsafe { libc::openat(self.fd(), name.as_ptr(), flags, 0o600 as libc::c_uint) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: `fd` was just opened and is owned by nothing else.
        Ok(unsafe { std::fs::File::from_raw_fd(fd) })
    }

    /// Creates `.<name>.vinex-<random>` in the directory, exclusively.
    fn create_temp(&self) -> Option<(std::ffi::CString, std::fs::File)> {
        let name = String::from_utf8_lossy(self.name.as_bytes()).into_owned();
        for _ in 0..8 {
            let tmp = std::ffi::CString::new(format!(".{name}.vinex-{:016x}", random())).ok()?;
            match self.open(&tmp, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL) {
                Ok(f) => return Some((tmp, f)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return None,
            }
        }
        None
    }

    /// Gives `tmp` the file's name.
    fn rename(&self, tmp: &std::ffi::CStr) -> std::io::Result<()> {
        // SAFETY: as in `open`; both names are C strings in the directory.
        let r = unsafe { libc::renameat(self.fd(), tmp.as_ptr(), self.fd(), self.name.as_ptr()) };
        if r != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    fn remove(&self, tmp: &std::ffi::CStr) {
        // SAFETY: as in `open`.
        unsafe { libc::unlinkat(self.fd(), tmp.as_ptr(), 0) };
    }

    /// Makes a rename in the directory durable, where the system can.
    fn sync(&self) {
        let dot = c".";
        if let Ok(d) = self.open(dot, libc::O_RDONLY | libc::O_DIRECTORY) {
            let _ = d.sync_all();
        }
    }

    /// `tmp` as messages name it: beside `display`.
    fn shown(&self, tmp: &std::ffi::CStr) -> String {
        let tmp = String::from_utf8_lossy(tmp.to_bytes()).into_owned();
        Path::new(&self.display)
            .with_file_name(tmp)
            .display()
            .to_string()
    }
}

/// Whether `calc` or `set --write` may write `dest` (not stdin): never
/// through a symlink, and only when the current user may write it, even if
/// nothing would change.
pub fn check_writable(dest: &Dest) -> Result<(), FileError> {
    if dest.link {
        return Err(symlink_refused(&dest.display));
    }
    // Opening for writing (without truncating) changes nothing; it asks the
    // OS whether this user may write the file, ACLs included.
    #[cfg(unix)]
    let opened = dest.open(&dest.name, libc::O_WRONLY);
    #[cfg(not(unix))]
    let opened = {
        let meta = std::fs::symlink_metadata(&dest.path).map_err(FileError::Write)?;
        if meta.file_type().is_symlink() {
            return Err(symlink_refused(&dest.display));
        }
        open_no_follow(&dest.path, true)
    };
    match opened {
        Ok(_) => Ok(()),
        Err(e) if is_symlink_error(&e) => Err(symlink_refused(&dest.display)),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            Err(FileError::Path(format!("`{}` is read-only", dest.display)))
        }
        Err(e) => Err(FileError::Write(e)),
    }
}

/// D7: the file `f` (open, described by `meta`) must still hold the bytes
/// `original` was read from: else another program saved it meanwhile, and
/// writing would lose its edit.
fn unchanged(
    display: &str,
    original: &File,
    f: &std::fs::File,
    meta: &std::fs::Metadata,
) -> Result<(), FileError> {
    if !meta.is_file() {
        return Err(changed_while_writing(display));
    }
    match original.matches_reader(f) {
        Ok(true) => Ok(()),
        Ok(false) => Err(FileError::Changed(format!(
            "`{display}` changed since vinex read it; nothing was written"
        ))),
        Err(e) => Err(FileError::Write(e)),
    }
}

/// Writes `text` over `dest`, the file `original` was read from (not
/// stdin), so a crash or a full disk never leaves a half-written file: the
/// text goes to a new file in the same directory, which then replaces the
/// original (SPEC §14.6). First, the file must still be what was read
/// (D7). When replacing would change the file's identity (several hard
/// links, another owner, a group that can't be kept) or the new file can't
/// be created, the file is overwritten in place instead, with its new
/// content prepared in full first.
#[cfg(unix)]
pub fn save(dest: &Dest, original: &File, text: &str) -> Result<(), FileError> {
    let f = match dest.open(&dest.name, libc::O_RDONLY) {
        Ok(f) => f,
        // Checked before evaluating; the link may have appeared since.
        Err(e) if is_symlink_error(&e) => return Err(symlink_refused(&dest.display)),
        Err(e) => return Err(FileError::Write(e)),
    };
    let meta = f.metadata().map_err(FileError::Write)?;
    unchanged(&dest.display, original, &f, &meta)?;
    if !several_links(&meta) {
        if let Some((tmp, t)) = dest.create_temp() {
            return match replace(dest, &tmp, t, &f, text, &meta) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    dest.remove(&tmp);
                    write_in_place(dest, text, &meta)
                }
                Err(Failed { err, kept: false }) => {
                    dest.remove(&tmp);
                    Err(FileError::Write(err))
                }
                // The new file is the only copy of the content: keep it.
                Err(Failed { err, kept: true }) => Err(FileError::Write(std::io::Error::new(
                    err.kind(),
                    format!("{err}; the new content is in `{}`", dest.shown(&tmp)),
                ))),
            };
        }
    }
    write_in_place(dest, text, &meta)
}

/// See the Unix `save`; here the file is reached by its path.
#[cfg(not(unix))]
pub fn save(dest: &Dest, original: &File, text: &str) -> Result<(), FileError> {
    let path = dest.path.as_path();
    let meta = std::fs::symlink_metadata(path).map_err(FileError::Write)?;
    if meta.file_type().is_symlink() {
        // Checked before evaluating; the link may have appeared since.
        return Err(symlink_refused(&dest.display));
    }
    {
        let f = match open_no_follow(path, false) {
            Ok(f) => f,
            Err(e) => return Err(FileError::Write(e)),
        };
        let opened = f.metadata().map_err(FileError::Write)?;
        if !same_file(&meta, &opened) {
            return Err(changed_while_writing(&dest.display));
        }
        // Closed before replacing: Windows can't replace an open file.
        unchanged(&dest.display, original, &f, &opened)?;
    }
    if !several_links(path, &meta) {
        if let Some((tmp, f)) = create_temp(path) {
            return match replace(path, &tmp, f, text, &meta) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    let _ = std::fs::remove_file(&tmp);
                    write_in_place(dest, text, &meta)
                }
                Err(Failed { err, kept: false }) => {
                    let _ = std::fs::remove_file(&tmp);
                    Err(FileError::Write(err))
                }
                // The new file is the only copy of the content: keep it.
                Err(Failed { err, kept: true }) => Err(FileError::Write(std::io::Error::new(
                    err.kind(),
                    format!("{err}; the new content is in `{}`", tmp.display()),
                ))),
            };
        }
    }
    write_in_place(dest, text, &meta)
}

/// A failed replace; `kept` when the temporary file holds the only copy of
/// the content and must not be removed.
struct Failed {
    err: std::io::Error,
    kept: bool,
}

impl From<std::io::Error> for Failed {
    fn from(err: std::io::Error) -> Failed {
        Failed { err, kept: false }
    }
}

/// What a `ReplaceFileW` error code means for the two files.
#[derive(Debug, PartialEq)]
#[cfg_attr(not(any(windows, test)), allow(dead_code))] // only Windows replaces this way
enum ReplaceFailure {
    /// The original is no longer under its name; the temporary file must be
    /// moved into place, never removed.
    OriginalGone,
    /// Another program has the file open (sharing violation, lock, access
    /// denied, the original couldn't be removed): the original is untouched;
    /// worth retrying.
    Busy,
    /// Anything else: the original is untouched.
    OriginalKept,
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))] // only Windows replaces this way
fn replace_failure(code: i32) -> ReplaceFailure {
    match code {
        // ERROR_UNABLE_TO_MOVE_REPLACEMENT, ERROR_UNABLE_TO_MOVE_REPLACEMENT_2
        1176 | 1177 => ReplaceFailure::OriginalGone,
        // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION,
        // ERROR_UNABLE_TO_REMOVE_REPLACED
        5 | 32 | 33 | 1175 => ReplaceFailure::Busy,
        _ => ReplaceFailure::OriginalKept,
    }
}

/// Overwrites the file `checked` describes. A symlink or another file put at
/// its name since then is refused and nothing is written.
fn write_in_place(dest: &Dest, text: &str, checked: &std::fs::Metadata) -> Result<(), FileError> {
    use std::io::Write;
    #[cfg(unix)]
    let opened = dest.open(&dest.name, libc::O_WRONLY);
    #[cfg(not(unix))]
    let opened = open_no_follow(&dest.path, true);
    let mut f = match opened {
        Ok(f) => f,
        Err(e) if is_symlink_error(&e) => return Err(symlink_refused(&dest.display)),
        Err(e) => return Err(FileError::Write(e)),
    };
    let opened = f.metadata().map_err(FileError::Write)?;
    if !opened.is_file() || !same_file(checked, &opened) {
        return Err(changed_while_writing(&dest.display));
    }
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

/// Creates `.<name>.vinex-<random>` next to `path`, exclusively.
#[cfg(not(unix))]
fn create_temp(path: &Path) -> Option<(PathBuf, std::fs::File)> {
    let name = path.file_name()?.to_string_lossy();
    for _ in 0..8 {
        let tmp = dir_of(path).join(format!(".{name}.vinex-{:016x}", random()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(f) => return Some((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

#[cfg(unix)]
fn several_links(meta: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(meta) > 1
}

/// Moves `text` into place through `tmp` (open as `f`), in the directory of
/// `original`; `Ok(false)` when replacing would change the file's owner or
/// group, or lose its extended attributes or ACL.
#[cfg(unix)]
fn replace(
    dest: &Dest,
    tmp: &std::ffi::CStr,
    mut f: std::fs::File,
    original: &std::fs::File,
    text: &str,
    meta: &std::fs::Metadata,
) -> Result<bool, Failed> {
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
    if !copy_extended(original, &f) {
        return Ok(false);
    }
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    f.set_permissions(std::fs::Permissions::from_mode(meta.mode() & 0o7777))?;
    match dest.rename(tmp) {
        Ok(()) => {}
        // E.g. an ACL denies deleting the original: write it in place.
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Ok(false),
        Err(e) => return Err(e.into()),
    }
    // The ACL comes last, through the open file, so the temporary file never
    // carries one that could stop its own removal.
    if !copy_acl(original, &f) {
        return Err(std::io::Error::other(format!(
            "the file was updated but its ACL could not be kept; `ls -le {}` shows it",
            dest.display
        ))
        .into());
    }
    drop(f);
    // Make the rename itself durable; not every system can sync a directory.
    dest.sync();
    Ok(true)
}

/// Gives `to` the extended attributes of `from`; `false` when that can't be
/// done (the file is then written in place). The ACL is copied separately,
/// after the rename ([`copy_acl`]).
#[cfg(target_os = "macos")]
fn copy_extended(from: &std::fs::File, to: &std::fs::File) -> bool {
    fcopyfile(from, to, libc::COPYFILE_XATTR)
}

/// Gives `to` the ACL of `from` (macOS keeps ACLs apart from extended
/// attributes).
#[cfg(target_os = "macos")]
fn copy_acl(from: &std::fs::File, to: &std::fs::File) -> bool {
    fcopyfile(from, to, libc::COPYFILE_ACL)
}

#[cfg(target_os = "macos")]
fn fcopyfile(from: &std::fs::File, to: &std::fs::File, what: libc::copyfile_flags_t) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: both descriptors stay open for the call; a null state is
    // allowed and the flags only name what to copy.
    let r =
        unsafe { libc::fcopyfile(from.as_raw_fd(), to.as_raw_fd(), std::ptr::null_mut(), what) };
    r == 0
}

/// Elsewhere ACLs are extended attributes, copied with them.
#[cfg(all(unix, not(target_os = "macos")))]
fn copy_acl(_from: &std::fs::File, _to: &std::fs::File) -> bool {
    true
}

/// Gives `to` the extended attributes of `from` (POSIX ACLs and security
/// labels are extended attributes); `false` when that can't be done exactly,
/// e.g. the new file inherited attributes the original lacks.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn copy_extended(from: &std::fs::File, to: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    let names = |f: &std::fs::File| -> Option<Vec<Vec<u8>>> {
        let fd = f.as_raw_fd();
        // SAFETY: a null buffer of size 0 asks for the size of the list.
        let n = unsafe { libc::flistxattr(fd, std::ptr::null_mut(), 0) };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            return (e.raw_os_error() == Some(libc::ENOTSUP)).then(Vec::new);
        }
        let mut buf = vec![0u8; n as usize];
        // SAFETY: `buf` is writable for its whole length.
        let n = unsafe { libc::flistxattr(fd, buf.as_mut_ptr().cast(), buf.len()) };
        let n = usize::try_from(n).ok()?;
        Some(
            buf[..n]
                .split(|&b| b == 0)
                .filter(|s| !s.is_empty())
                .map(<[u8]>::to_vec)
                .collect(),
        )
    };
    let (Some(src), Some(dst)) = (names(from), names(to)) else {
        return false;
    };
    if dst.iter().any(|n| !src.contains(n)) {
        return false;
    }
    for name in src {
        let Ok(name) = std::ffi::CString::new(name) else {
            return false;
        };
        // SAFETY: `name` is NUL-terminated; a null buffer asks for the size.
        let n =
            unsafe { libc::fgetxattr(from.as_raw_fd(), name.as_ptr(), std::ptr::null_mut(), 0) };
        let Ok(n) = usize::try_from(n) else {
            return false;
        };
        let mut value = vec![0u8; n];
        // SAFETY: `value` is writable for its whole length.
        let got = unsafe {
            libc::fgetxattr(
                from.as_raw_fd(),
                name.as_ptr(),
                value.as_mut_ptr().cast(),
                value.len(),
            )
        };
        if usize::try_from(got).ok() != Some(n) {
            return false;
        }
        // SAFETY: `name` is NUL-terminated and `value` readable for its length.
        let set = unsafe {
            libc::fsetxattr(
                to.as_raw_fd(),
                name.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
            )
        };
        if set != 0 {
            return false;
        }
    }
    true
}

/// Elsewhere, extended attributes can't be checked: write in place.
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "linux", target_os = "android"))
))]
fn copy_extended(_from: &std::fs::File, _to: &std::fs::File) -> bool {
    false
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
/// original's attributes and security. A file another program has open is
/// retried briefly, then fails with the original kept. If the original was
/// removed but the new file couldn't take its name, the new file is moved into
/// place, or kept and named in the error: its content is never lost.
#[cfg(windows)]
fn replace(
    path: &Path,
    tmp: &Path,
    mut f: std::fs::File,
    text: &str,
    _meta: &std::fs::Metadata,
) -> Result<bool, Failed> {
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, ReplaceFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        REPLACEFILE_IGNORE_MERGE_ERRORS,
    };
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
    let (target, replacement) = (wide(path), wide(tmp));
    let pause = |attempt: u32| std::thread::sleep(std::time::Duration::from_millis(50 << attempt));
    const ATTEMPTS: u32 = 5;
    for attempt in 0..ATTEMPTS {
        // SAFETY: both names are NUL-terminated UTF-16 strings that outlive
        // the call; the optional backup name and reserved pointers are null.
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
        if ok != 0 {
            return Ok(true);
        }
        let err = std::io::Error::last_os_error();
        match replace_failure(err.raw_os_error().unwrap_or(0)) {
            ReplaceFailure::Busy if attempt + 1 < ATTEMPTS => pause(attempt),
            ReplaceFailure::Busy | ReplaceFailure::OriginalKept => return Err(err.into()),
            ReplaceFailure::OriginalGone => {
                for attempt in 0..ATTEMPTS {
                    // SAFETY: as above; both strings outlive the call.
                    let moved = unsafe {
                        MoveFileExW(
                            replacement.as_ptr(),
                            target.as_ptr(),
                            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                        )
                    };
                    if moved != 0 {
                        return Ok(true);
                    }
                    if attempt + 1 < ATTEMPTS {
                        pause(attempt);
                    }
                }
                return Err(Failed {
                    err: std::io::Error::last_os_error(),
                    kept: true,
                });
            }
        }
    }
    // Every last attempt returns above; this keeps the function total.
    Err(std::io::Error::other("the file could not be replaced").into())
}

/// Opens `path` without following a symlink in its last component and, on
/// Unix, without blocking on a FIFO or device.
fn open_no_follow(path: &Path, write: bool) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    if write {
        opts.write(true);
    } else {
        opts.read(true);
    }
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut opts, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut opts,
        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
    );
    opts.open(path)
}

/// Whether opening failed because the path is a symlink (`O_NOFOLLOW`).
fn is_symlink_error(e: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        // Linux and macOS say ELOOP; FreeBSD says EMLINK.
        matches!(e.raw_os_error(), Some(libc::ELOOP) | Some(libc::EMLINK))
    }
    #[cfg(not(unix))]
    {
        let _ = e;
        false
    }
}

/// Whether an opened handle's metadata is the file `checked` described.
/// On Windows the handle was opened without following reparse points, so a
/// regular file there is the file at that name.
fn same_file(checked: &std::fs::Metadata, opened: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (checked.dev(), checked.ino()) == (opened.dev(), opened.ino())
    }
    #[cfg(not(unix))]
    {
        checked.is_file() && opened.is_file()
    }
}

fn changed(file: &str) -> FileError {
    FileError::Path(format!("`{file}` changed while vinex was reading it"))
}

/// A failed check or open while loading. A file renamed over at that moment
/// can make the system say "invalid argument" (seen on macOS): that is the
/// file changing, not an unreadable file.
pub(crate) fn read_error(file: &str, e: std::io::Error) -> FileError {
    #[cfg(unix)]
    if e.raw_os_error() == Some(libc::EINVAL) {
        return changed(file);
    }
    #[cfg(not(unix))]
    let _ = file;
    FileError::Io(e)
}

/// Loads a file argument; `-` reads stdin, as Markdown when `stdin_markdown`.
pub fn load(path: &Path, stdin_markdown: bool) -> Result<File, FileError> {
    if path.as_os_str() == "-" {
        let s = read_bounded(std::io::stdin().lock())?;
        return Ok(from_text(path, &s, stdin_markdown));
    }
    read_file(path, &path.display().to_string())
}

/// Loads an MCP request's file (SPEC §15.5), named as given in the file
/// and in every error: opened through the directory the walk holds, never
/// following a link, and checked to be the file the walk found inside the
/// root before anything is read.
pub fn load_request(r: &crate::root::RequestPath) -> Result<File, FileError> {
    use crate::root::Opening;
    let display = r.display.as_str();
    markdown_name(Path::new(display)).ok_or_else(|| refuse(display))?;
    let markdown = markdown_name(r.name()).ok_or_else(|| refuse(display))?;
    let f = match r.open() {
        Ok(f) => f,
        Err(Opening::NotRegular) => return Err(refuse(display)),
        Err(Opening::Changed) => return Err(changed(display)),
        Err(Opening::Io(e)) => return Err(read_error(display, e)),
    };
    r.check_opened(&f)?;
    if f.metadata().map_err(|e| read_error(display, e))?.len() > MAX_INPUT {
        return Err(FileError::TooLarge);
    }
    let text = read_bounded(f)?;
    let mut file = from_text(&r.resolved, &text, markdown);
    file.display = display.to_string();
    Ok(file)
}

/// Reads `path` (shown as `display`): it and the file it resolves to must
/// both be `.vx` or Markdown (SPEC §14.6).
fn read_file(path: &Path, display: &str) -> Result<File, FileError> {
    markdown_name(path).ok_or_else(|| refuse(display))?;
    // The type is checked before opening, so a FIFO or device never blocks,
    // and symlinks are resolved: the target decides what is read.
    if !std::fs::metadata(path)
        .map_err(|e| read_error(display, e))?
        .is_file()
    {
        return Err(refuse(display));
    }
    let link = std::fs::symlink_metadata(path).map_err(|e| read_error(display, e))?;
    let resolved = if link.file_type().is_symlink() {
        std::fs::canonicalize(path).map_err(|e| read_error(display, e))?
    } else {
        path.to_path_buf()
    };
    let markdown = markdown_name(&resolved).ok_or_else(|| refuse(display))?;
    // The file may be swapped (for a symlink, a FIFO, another file) between
    // these checks and the open: the open doesn't follow a symlink or block,
    // and what was opened must be the regular file that was checked.
    let checked = std::fs::symlink_metadata(&resolved).map_err(|e| read_error(display, e))?;
    if !checked.is_file() {
        return Err(refuse(display));
    }
    let f = match open_no_follow(&resolved, false) {
        Ok(f) => f,
        Err(e) if is_symlink_error(&e) => return Err(refuse(display)),
        Err(e) => return Err(read_error(display, e)),
    };
    let meta = f.metadata().map_err(|e| read_error(display, e))?;
    if !meta.is_file() {
        return Err(refuse(display));
    }
    if !same_file(&checked, &meta) {
        return Err(changed(display));
    }
    if meta.len() > MAX_INPUT {
        return Err(FileError::TooLarge);
    }
    let text = read_bounded(f)?;
    let mut file = from_text(path, &text, markdown);
    file.display = display.to_string();
    Ok(file)
}

impl File {
    /// Whether `bytes` are the bytes this file was read from: its byte
    /// order mark, then each line with its own ending. Compared as they
    /// stream, without a copy.
    pub fn matches(&self, bytes: &[u8]) -> bool {
        self.matches_reader(bytes).unwrap_or(false)
    }

    /// [`File::matches`] for what `r` reads, through a 64 KB buffer: at
    /// most one buffer past the first difference is read, and nothing is
    /// kept.
    pub fn matches_reader(&self, r: impl std::io::Read) -> std::io::Result<bool> {
        use std::io::BufRead;
        let mut r = std::io::BufReader::with_capacity(1 << 16, r);
        let bom: &[u8] = if self.bom { b"\xEF\xBB\xBF" } else { b"" };
        let parts = std::iter::once(bom).chain(
            self.lines
                .iter()
                .zip(&self.endings)
                .flat_map(|(l, e)| [l.as_bytes(), e.as_bytes()]),
        );
        for mut part in parts {
            while !part.is_empty() {
                let buf = r.fill_buf()?;
                let n = buf.len().min(part.len());
                if n == 0 || buf[..n] != part[..n] {
                    return Ok(false);
                }
                r.consume(n);
                part = &part[n..];
            }
        }
        Ok(r.fill_buf()?.is_empty())
    }
}

pub fn from_text(path: &Path, text: &str, markdown: bool) -> File {
    let (bom, text) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let mut lines = Vec::new();
    let mut endings = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (piece, ending, next) = match rest.find('\n') {
            Some(k) => match rest[..k].strip_suffix('\r') {
                Some(p) => (p, "\r\n", &rest[k + 1..]),
                None => (&rest[..k], "\n", &rest[k + 1..]),
            },
            None => match rest.strip_suffix('\r') {
                Some(p) => (p, "\r", ""),
                None => (rest, "", ""),
            },
        };
        lines.push(piece.to_string());
        endings.push(ending);
        rest = next;
    }
    let (units, places, diags) = if markdown {
        markdown_units(text, &lines, &endings)
    } else {
        let units = vec![Unit {
            mode: Mode::Shared,
            fence: None,
            lines: lines
                .iter()
                .enumerate()
                .map(|(no, t)| SrcLine::new(no, t.clone()))
                .collect(),
        }];
        (units, vec![Place::At(0); lines.len()], Vec::new())
    };
    File {
        path: path.to_path_buf(),
        display: path.display().to_string(),
        bom,
        lines,
        endings,
        markdown,
        units,
        places,
        diags,
    }
}

/// A warning at line `line` (0-based), under the fence that starts there.
fn fence_warning(lines: &[String], line: usize, code: &str, msg: &str) -> Diag {
    let text = lines.get(line).map(String::as_str).unwrap_or("");
    let col = text.find(['`', '~']).unwrap_or(0);
    Diag {
        sev: Sev::Warning,
        code: code.into(),
        msg: msg.into(),
        hint: None,
        line,
        col,
        len: text.trim_end().len().saturating_sub(col).max(1),
        name: None,
    }
}

/// The units of a Markdown document (SPEC §14.5), the place of each file
/// line, and the diagnostics about its blocks.
fn markdown_units(
    text: &str,
    lines: &[String],
    endings: &[&str],
) -> (Vec<Unit>, Vec<Place>, Vec<Diag>) {
    let mut places = vec![Place::Outside; lines.len()];
    let mut diags = Vec::new();
    let mut shared = Unit {
        mode: Mode::Shared,
        fence: None,
        lines: Vec::new(),
    };
    let mut out = Vec::new();
    for b in crate::markdown::blocks(text, lines, endings) {
        if !b.closed && !b.nested {
            diags.push(fence_warning(
                lines,
                b.fence,
                "unclosed-fence",
                "this vinex block has no closing fence, so it runs to the end of the document",
            ));
        }
        // A character that reorders, breaks or hides text on the fence line
        // is the error it is anywhere (§4.2); the block is not evaluated. A
        // lone CR has its own message below.
        let fence = &lines[b.fence];
        if let Some((col, c)) = crate::text::refused_anywhere(fence).filter(|&(_, c)| c != '\r') {
            if let Some((msg, hint)) = crate::text::refused(c, crate::text::Place::Text) {
                diags.push(Diag {
                    sev: Sev::Error,
                    code: "parse".into(),
                    msg,
                    hint: Some(hint),
                    line: b.fence,
                    col,
                    len: c.len_utf8(),
                    name: None,
                });
                continue;
            }
        }
        let mode = match b.attr.as_str() {
            "" => Mode::Shared,
            "isolated" => Mode::Isolated,
            "skip" => continue,
            attr if attr.contains('\r') => {
                diags.push(Diag {
                    sev: Sev::Error,
                    code: "fence-attribute".into(),
                    msg: "a lone carriage return on a vinex fence line: Markdown doesn't \
                          end the line there, so the block is not evaluated"
                        .into(),
                    hint: Some("use \\n or \\r\\n line endings".into()),
                    line: b.fence,
                    col: 0,
                    len: 1,
                    name: None,
                });
                continue;
            }
            attr => {
                // A typo must not silently turn a block off.
                let text = &lines[b.fence];
                let col = text.rfind(attr).unwrap_or(0);
                diags.push(Diag {
                    sev: Sev::Error,
                    code: "fence-attribute".into(),
                    msg: format!("unknown vinex fence attribute `{attr}`"),
                    hint: Some(
                        "write ```vinex, ```vinex isolated or ```vinex skip; \
                         the block is not evaluated"
                            .into(),
                    ),
                    line: b.fence,
                    col,
                    len: if col == 0 { 1 } else { attr.len() },
                    name: None,
                });
                continue;
            }
        };
        if b.nested {
            diags.push(fence_warning(
                lines,
                b.fence,
                "fence-container",
                "a vinex block inside a list item or a blockquote is not evaluated; \
                 move it to the top level",
            ));
            continue;
        }
        for l in &b.lines {
            places[l.no] = if b.exact {
                Place::At(l.col)
            } else {
                Place::Unmapped
            };
        }
        if !b.exact {
            diags.push(fence_warning(
                lines,
                b.fence,
                "fence-indent",
                "CommonMark reads a tab in this block's indentation as spaces, so vinex \
                 can't map its content back to the file: it is evaluated but not written",
            ));
        }
        let block = b.fence;
        let body = b.lines.into_iter().map(|l| SrcLine {
            no: l.no,
            col: l.col,
            block,
            text: l.text,
        });
        match mode {
            Mode::Shared => {
                if !shared.lines.is_empty() {
                    shared.lines.push(SrcLine {
                        no: b.fence,
                        col: 0,
                        block,
                        text: String::new(),
                    });
                }
                shared.lines.extend(body);
            }
            Mode::Isolated => out.push(Unit {
                mode,
                fence: Some(b.fence),
                lines: body.collect(),
            }),
        }
    }
    if !shared.lines.is_empty() {
        out.insert(0, shared);
    }
    (out, places, diags)
}

/// What an [`Edit`] does to its line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Bytes `start..end` of the line become `text`.
    Replace,
    /// `text` is a whole new line, inserted before the line.
    Insert,
    /// The line is removed, with its ending.
    Remove,
}

/// A change to one line of a file, in unit text (see [`Kind`]).
#[derive(Clone, Debug)]
pub struct Edit {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub kind: Kind,
}

/// The first line (0-based) of a block vinex can't write into (a tab under
/// an indented fence, [`Place::Unmapped`]) that `edits` would change: the
/// line edited or removed, or the line a new one would follow.
pub fn unwritable(file: &File, edits: &[Edit]) -> Option<usize> {
    edits
        .iter()
        .filter_map(|e| match e.kind {
            Kind::Insert => e.line.checked_sub(1),
            Kind::Replace | Kind::Remove => Some(e.line),
        })
        .find(|&l| file.places.get(l) == Some(&Place::Unmapped))
}

/// `set --write`'s refusal of a line in a block vinex can't write into.
pub fn unwritable_message(line: usize) -> String {
    format!(
        "line {} is in a block vinex can't write into (see `vinex check`)",
        line + 1
    )
}

/// Applies `edits` to the file's lines, building the text in one pass (no
/// line is moved twice, however many are inserted). Edits that overlap, or
/// that fall outside their line, are a bug in vinex: they are refused (`Err`
/// with a message) rather than applied in some order and corrupting the
/// file.
///
/// A new line takes the ending of the line before it (before the first
/// line, the first line's), or `\n`. One added after a last line with no
/// ending gives that line the first line's ending (or `\n`) and ends
/// without one itself.
pub fn apply(file: &File, edits: &[Edit]) -> Result<String, String> {
    let n = file.lines.len();
    if let Some(line) = unwritable(file, edits) {
        return Err(unwritable_message(line));
    }
    // Edits are made in unit text: they move to the file's columns, and only
    // into lines vinex may write.
    let mut by_line = Vec::new();
    for e in edits.iter().filter(|e| e.kind == Kind::Replace) {
        let Some(&Place::At(at)) = file.places.get(e.line) else {
            return Err(format!(
                "an edit outside a vinex block at line {}",
                e.line + 1
            ));
        };
        by_line.push(Edit {
            start: e.start + at,
            end: e.end + at,
            ..e.clone()
        });
    }
    by_line.sort_by_key(|e| (e.line, e.start, e.end));
    for (i, e) in by_line.iter().enumerate() {
        let valid = file.lines.get(e.line).is_some_and(|l| {
            e.start <= e.end
                && e.end <= l.len()
                && l.is_char_boundary(e.start)
                && l.is_char_boundary(e.end)
        });
        if !valid {
            return Err(format!("an edit outside line {}", e.line + 1));
        }
        if let Some(next) = by_line.get(i + 1) {
            if next.line == e.line && (next.start < e.end || next.start == e.start) {
                return Err(format!("overlapping edits on line {}", e.line + 1));
            }
        }
    }
    // New lines, before the line they name, in the order given.
    // In a Markdown block, after the block's content column (the spaces of
    // the line before it).
    let mut inserts: Vec<(usize, usize, &str)> = Vec::new();
    for e in edits.iter().filter(|e| e.kind == Kind::Insert) {
        if e.line > n {
            return Err(format!("a new line after the end at line {}", e.line + 1));
        }
        let indent = match e.line.checked_sub(1).map(|l| file.places[l]) {
            _ if !file.markdown => 0,
            Some(Place::At(c)) => c,
            _ => {
                return Err(format!(
                    "a new line in a Markdown file at line {}",
                    e.line + 1
                ))
            }
        };
        inserts.push((e.line, indent, &e.text));
    }
    inserts.sort_by_key(|&(l, _, _)| l);
    let mut removed = vec![false; n];
    for e in edits.iter().filter(|e| e.kind == Kind::Remove) {
        if !matches!(file.places.get(e.line), Some(Place::At(_)) | None) {
            return Err(format!(
                "an edit outside a vinex block at line {}",
                e.line + 1
            ));
        }
        match removed.get_mut(e.line) {
            Some(r) if !*r => *r = true,
            _ => {
                return Err(format!(
                    "a line removed twice or past the end at line {}",
                    e.line + 1
                ))
            }
        }
    }
    if let Some(e) = by_line.iter().find(|e| removed[e.line]) {
        return Err(format!("overlapping edits on line {}", e.line + 1));
    }
    let first = match file.endings.first() {
        Some(&"\r\n") => "\r\n",
        _ => "\n",
    };
    let mut out = String::with_capacity(file.lines.iter().map(|l| l.len() + 2).sum::<usize>());
    if file.bom {
        out.push('\u{feff}');
    }
    let (mut ins, mut rep) = (0, 0);
    for i in 0..=n {
        let here = ins;
        while ins < inserts.len() && inserts[ins].0 == i {
            ins += 1;
        }
        let added = &inserts[here..ins];
        // The ending of the line before these, which they take.
        let before = match i.checked_sub(1) {
            None => first,
            Some(k) => file.endings[k],
        };
        let last = added.len().saturating_sub(1);
        for (k, &(_, indent, text)) in added.iter().enumerate() {
            out.extend(std::iter::repeat_n(' ', indent));
            out.push_str(text);
            out.push_str(match before {
                "\n" | "\r\n" => before,
                _ if k == last => before,
                _ => first,
            });
        }
        if i == n {
            break;
        }
        if removed[i] {
            continue;
        }
        let from = rep;
        while rep < by_line.len() && by_line[rep].line == i {
            rep += 1;
        }
        let mut line = std::borrow::Cow::Borrowed(file.lines[i].as_str());
        for e in by_line[from..rep].iter().rev() {
            line.to_mut().replace_range(e.start..e.end, &e.text);
        }
        out.push_str(&line);
        let ending = file.endings[i];
        // A last line with no ending gets one when lines follow it.
        let followed = i + 1 == n && inserts.last().is_some_and(|&(l, _, _)| l == n);
        out.push_str(match ending {
            "\n" | "\r\n" => ending,
            _ if followed => first,
            _ => ending,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_matches_exactly_the_bytes_it_was_read_from() {
        let cases: [(&str, &[u8], bool); 8] = [
            ("bom.vx", b"\xEF\xBB\xBFx = 1\n", false),
            ("crlf.vx", b"x = 1\r\ny = 2\r\n", false),
            ("mixed.vx", b"x = 1\r\ny = 2\nz = 3", false),
            ("cr.vx", b"x = 1\ny = 2\r", false),
            ("crcr.vx", b"x = 1\r\r\ny\r = 2\r\r", false),
            ("bare.vx", b"x = 1", false),
            ("empty.vx", b"", false),
            (
                "doc.md",
                b"# Notes\r\n\nprose\n\n```vinex\nx = 1\n```\n\ntext\n\n```vinex isolated\ny = 2\n```",
                true,
            ),
        ];
        for (name, bytes, markdown) in cases {
            let text = std::str::from_utf8(bytes).unwrap();
            let f = from_text(Path::new(name), text, markdown);
            assert!(f.matches(bytes), "{name}");
            // Any other bytes don't: one more, one fewer, one changed.
            let mut longer = bytes.to_vec();
            longer.push(b'\n');
            assert!(!f.matches(&longer), "{name} + 1");
            if let Some((_, shorter)) = bytes.split_last() {
                assert!(!f.matches(shorter), "{name} - 1");
                let mut other = bytes.to_vec();
                *other.last_mut().unwrap() ^= 1;
                assert!(!f.matches(&other), "{name} changed");
            }
        }
    }

    #[test]
    fn a_file_is_compared_as_it_streams_in_pieces() {
        // A reader that gives at most 7 bytes at a time: lines span reads,
        // and the file spans several 64 KB buffers.
        struct Trickle<'a>(&'a [u8]);
        impl std::io::Read for Trickle<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = buf.len().min(7).min(self.0.len());
                buf[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let text: String = (0..20_000).map(|i| format!("x{i} = {i}\r\n")).collect();
        let f = from_text(Path::new("big.vx"), &text, false);
        assert!(f.matches_reader(Trickle(text.as_bytes())).unwrap());
        let mut other = text.clone().into_bytes();
        other[150_000] ^= 1;
        assert!(!f.matches_reader(Trickle(&other)).unwrap());
        assert!(!f
            .matches_reader(Trickle(&other[..other.len() - 1]))
            .unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_renamed_over_while_checked_says_it_changed() {
        let e = std::io::Error::from_raw_os_error(libc::EINVAL);
        match read_error("x.vx", e) {
            FileError::Path(m) => assert_eq!(m, "`x.vx` changed while vinex was reading it"),
            other => panic!("{other:?}"),
        }
        let e = std::io::Error::from_raw_os_error(libc::ENOENT);
        assert!(matches!(read_error("x.vx", e), FileError::Io(_)));
    }

    fn edit(line: usize, start: usize, end: usize, text: &str) -> Edit {
        Edit {
            line,
            start,
            end,
            text: text.into(),
            kind: Kind::Replace,
        }
    }

    #[test]
    fn overlapping_edits_are_rejected() {
        let f = from_text(Path::new("x.vx"), "abcdef\n", false);
        let e = apply(&f, &[edit(0, 0, 3, "X"), edit(0, 2, 4, "Y")]).unwrap_err();
        assert_eq!(e, "overlapping edits on line 1");
        // Touching edits are fine.
        let ok = apply(&f, &[edit(0, 0, 3, "X"), edit(0, 3, 4, "Y")]).unwrap();
        assert_eq!(ok, "XYef\n");
    }

    #[test]
    fn each_line_keeps_its_own_ending() {
        let f = from_text(Path::new("x.vx"), "a = 9\nb\r\nc", false);
        assert_eq!(apply(&f, &[edit(0, 4, 5, "1")]).unwrap(), "a = 1\nb\r\nc");
        // A new line takes the first line's ending.
        let mut pragma = edit(0, 0, 0, "# vinex 0.1");
        pragma.kind = Kind::Insert;
        let f = from_text(Path::new("x.vx"), "a\r\nb\n", false);
        assert_eq!(
            apply(&f, &[pragma.clone()]).unwrap(),
            "# vinex 0.1\r\na\r\nb\n"
        );
        // An empty file, or one line with no ending: `\n`.
        let f = from_text(Path::new("x.vx"), "", false);
        assert_eq!(apply(&f, &[pragma.clone()]).unwrap(), "# vinex 0.1\n");
        let f = from_text(Path::new("x.vx"), "x = 1", false);
        assert_eq!(apply(&f, &[pragma]).unwrap(), "# vinex 0.1\nx = 1");
    }

    fn insert(line: usize, text: &str) -> Edit {
        Edit {
            kind: Kind::Insert,
            ..edit(line, 0, 0, text)
        }
    }

    #[test]
    fn a_line_added_after_a_last_line_without_an_ending_ends_without_one() {
        // The last line takes the first line's ending, or `\n`.
        let f = from_text(Path::new("x.vx"), "a\r\nb", false);
        assert_eq!(apply(&f, &[insert(2, "c")]).unwrap(), "a\r\nb\r\nc");
        let f = from_text(Path::new("x.vx"), "b", false);
        assert_eq!(apply(&f, &[insert(1, "c")]).unwrap(), "b\nc");
    }

    #[test]
    fn a_new_line_takes_the_ending_of_the_line_before_it() {
        let f = from_text(Path::new("x.vx"), "a\r\nb\r\nc\r\n", false);
        assert_eq!(
            apply(&f, &[insert(2, "x")]).unwrap(),
            "a\r\nb\r\nx\r\nc\r\n"
        );
        // Not the first line's.
        let f = from_text(Path::new("x.vx"), "a\nb\r\nc\n", false);
        assert_eq!(
            apply(&f, &[insert(2, "x"), insert(2, "y")]).unwrap(),
            "a\nb\r\nx\r\ny\r\nc\n"
        );
    }

    fn remove(line: usize) -> Edit {
        Edit {
            kind: Kind::Remove,
            ..edit(line, 0, 0, "")
        }
    }

    #[test]
    fn a_removed_line_goes_with_its_ending() {
        let f = from_text(Path::new("x.vx"), "a\nb\r\nc", false);
        assert_eq!(apply(&f, &[remove(2)]).unwrap(), "a\nb\r\n");
        assert_eq!(apply(&f, &[remove(1)]).unwrap(), "a\nc");
        assert_eq!(apply(&f, &[remove(0), remove(2)]).unwrap(), "b\r\n");
        // A line removed and edited is a bug in vinex.
        assert_eq!(
            apply(&f, &[remove(1), edit(1, 0, 1, "x"), edit(2, 0, 1, "y")]).unwrap_err(),
            "overlapping edits on line 2"
        );
    }

    /// A Markdown document whose `vinex` block is under a fence indented 2
    /// spaces.
    const INDENTED: &str =
        "Prose.\n\n  ```vinex\n  table t\n  | a |\n  | - |\n  | 1 |\n  | 2 |\n  ```\nEnd.\n";

    #[test]
    fn a_line_of_a_markdown_block_is_removed_and_nothing_else() {
        let f = from_text(Path::new("d.md"), INDENTED, true);
        assert_eq!(
            apply(&f, &[remove(6)]).unwrap(),
            "Prose.\n\n  ```vinex\n  table t\n  | a |\n  | - |\n  | 2 |\n  ```\nEnd.\n"
        );
        assert_eq!(
            apply(&f, &[remove(0)]).unwrap_err(),
            "an edit outside a vinex block at line 1"
        );
    }

    #[test]
    fn a_line_inserted_in_a_markdown_block_takes_its_indentation() {
        let f = from_text(Path::new("d.md"), INDENTED, true);
        assert_eq!(
            apply(&f, &[insert(8, "| 3 |")]).unwrap(),
            "Prose.\n\n  ```vinex\n  table t\n  | a |\n  | - |\n  | 1 |\n  | 2 |\n  | 3 |\n  ```\nEnd.\n"
        );
        // After prose or a fence, there is no block to put it in.
        assert_eq!(
            apply(&f, &[insert(3, "x")]).unwrap_err(),
            "a new line in a Markdown file at line 4"
        );
    }

    #[test]
    fn a_line_inserted_or_removed_in_a_block_vinex_cant_map_back_is_refused() {
        // A tab under a fence indented 2 spaces: CommonMark reads part of it.
        let src = "  ```vinex\n  table t\n  | a |\n\t| 1 |\n  ```\n";
        let f = from_text(Path::new("d.md"), src, true);
        assert_eq!(f.places[3], Place::Unmapped);
        let refused = "line 4 is in a block vinex can't write into (see `vinex check`)";
        assert_eq!(apply(&f, &[insert(4, "| 2 |")]).unwrap_err(), refused);
        assert_eq!(unwritable(&f, &[insert(4, "| 2 |")]), Some(3));
        assert_eq!(apply(&f, &[remove(3)]).unwrap_err(), refused);
        assert_eq!(unwritable(&f, &[remove(3)]), Some(3));
        assert_eq!(unwritable(&f, &[edit(3, 0, 1, "x")]), Some(3));
    }

    /// Where `bytes` fail to decode, as `line:col message`.
    fn decode_error(bytes: &[u8]) -> String {
        match read_bounded(bytes) {
            Err(FileError::Encoding { line, col, msg, .. }) => format!("{line}:{col} {msg}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn invalid_utf8_is_located_at_its_first_bad_byte() {
        assert_eq!(
            decode_error(b"x = 1\ny = \xFF\n"),
            "2:5 invalid UTF-8: byte 0xFF"
        );
    }

    const WIDE: &str = "1:1 this file is UTF-16 or UTF-32; vinex reads UTF-8";

    #[test]
    fn a_nul_anywhere_else_is_located() {
        let nul = "a NUL byte (U+0000): this isn't UTF-8 text";
        assert_eq!(decode_error(b"x = 1\ny = \0\n"), format!("2:5 {nul}"));
        // `中文 = 1` in UTF-16 LE: no NUL in the first four bytes, but not
        // UTF-8 at its third.
        let utf16: Vec<u8> = "中文 = 1"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_error(&utf16), "1:3 invalid UTF-8: byte 0x87");
        // Whichever comes first: a NUL or a byte that isn't UTF-8.
        assert_eq!(
            decode_error(b"x = 1 \xFF\0"),
            "1:7 invalid UTF-8: byte 0xFF"
        );
        // After a byte order mark, in characters.
        assert_eq!(decode_error(b"\xEF\xBB\xBF\0"), format!("1:1 {nul}"));
    }

    #[test]
    fn utf16_is_named_at_the_start() {
        assert_eq!(decode_error(b"\xFF\xFEx\0"), WIDE);
        assert_eq!(decode_error(b"\xFE\xFF\0x"), WIDE);
    }

    #[test]
    fn a_nul_in_the_first_four_bytes_is_utf16_or_utf32() {
        let cases: [&[u8]; 7] = [
            b"x\0=\0",
            b"\0x\0=",
            b"x\0\0\0",        // UTF-32 LE
            b"\0\0\0x",        // UTF-32 BE
            b"\x2D\x4E\x20\0", // `中 ` in UTF-16 LE, no byte order mark
            b"x\0",            // shorter than four bytes
            b"\0",
        ];
        for bytes in cases {
            assert_eq!(decode_error(bytes), WIDE, "{bytes:?}");
        }
    }

    #[test]
    fn a_byte_order_mark_is_kept_before_a_new_version_line() {
        let mut pragma = edit(0, 0, 0, "# vinex 0.1");
        pragma.kind = Kind::Insert;
        let f = from_text(Path::new("x.vx"), "\u{feff}x = 1\n", false);
        assert_eq!(f.lines, ["x = 1"]);
        assert_eq!(
            apply(&f, &[pragma]).unwrap(),
            "\u{feff}# vinex 0.1\nx = 1\n"
        );
    }

    #[test]
    fn replace_failures_say_whether_the_temporary_file_is_the_only_copy() {
        // The original was removed or renamed: the new content must survive.
        assert_eq!(replace_failure(1176), ReplaceFailure::OriginalGone);
        assert_eq!(replace_failure(1177), ReplaceFailure::OriginalGone);
        // The original is untouched: try again, then give up and clean up.
        for code in [5, 32, 33, 1175] {
            assert_eq!(replace_failure(code), ReplaceFailure::Busy, "{code}");
        }
        assert_eq!(replace_failure(3), ReplaceFailure::OriginalKept);
    }

    fn calc(src: &str, markdown: bool) -> Result<String, String> {
        let f = from_text(Path::new("d.md"), src, markdown);
        let mut edits = Vec::new();
        for u in &f.units {
            let doc = crate::doc::parse_doc(&u.lines);
            let ev = crate::eval::Evaluator::new(&doc);
            edits.extend(crate::report::analyze(&doc, &ev, markdown).edits);
        }
        apply(&f, &edits)
    }

    #[test]
    fn writes_into_an_indented_fence_land_in_its_lines() {
        let src = "Prose.\n\n  ```vinex\n  x = 1 + 1  # => 5\n y = x * 3\nz = y\n  ```\n";
        assert_eq!(
            calc(src, true).unwrap(),
            "Prose.\n\n  ```vinex\n  x = 1 + 1  # => 2\n y = x * 3  # => 6\nz = y  # => 6\n  ```\n"
        );
    }

    #[test]
    fn edits_outside_evaluated_blocks_are_refused() {
        let f = from_text(Path::new("d.md"), "x = 1\n```vinex\ny = 2\n```\n", true);
        assert_eq!(
            apply(&f, &[edit(0, 0, 1, "z")]).unwrap_err(),
            "an edit outside a vinex block at line 1"
        );
        assert_eq!(
            apply(&f, &[edit(2, 0, 1, "z")]).unwrap(),
            "x = 1\n```vinex\nz = 2\n```\n"
        );
        let mut pragma = edit(0, 0, 0, "# vinex 0.1");
        pragma.kind = Kind::Insert;
        assert_eq!(
            apply(&f, &[pragma]).unwrap_err(),
            "a new line in a Markdown file at line 1"
        );
    }

    #[test]
    fn only_nested_blocks_that_would_be_evaluated_get_a_warning() {
        let src =
            "- a\n\n  ```vinex skip\n  x\n  ```\n- b\n\n  ```vinex isolated\n  y = 1\n  ```\n";
        let f = from_text(Path::new("d.md"), src, true);
        let warned: Vec<(&str, usize, usize)> = f
            .diags
            .iter()
            .map(|d| (d.code.as_str(), d.line, d.col))
            .collect();
        assert_eq!(warned, vec![("fence-container", 7, 2)]);
        assert!(f.units.is_empty());
    }

    #[test]
    fn an_unclosed_vinex_fence_gets_a_warning_and_runs_to_the_end() {
        for (src, evaluated) in [
            ("Prose.\n\n```vinex\nx = 1\n\nMore prose?\n", 3),
            ("```vinex skip\nx = 1\n", 0),
        ] {
            let f = from_text(Path::new("d.md"), src, true);
            let warned: Vec<(&str, usize)> =
                f.diags.iter().map(|d| (d.code.as_str(), d.line)).collect();
            let fence = src.lines().position(|l| l.starts_with("```")).unwrap();
            assert_eq!(warned, vec![("unclosed-fence", fence)], "{src:?}");
            let n = f.units.first().map_or(0, |u| u.lines.len());
            assert_eq!(n, evaluated, "{src:?}");
        }
        let f = from_text(Path::new("d.md"), "```vinex\nx = 1\n```\n", true);
        assert!(f.diags.is_empty());
    }

    #[test]
    fn a_fence_that_only_looks_like_vinex_is_an_error_not_prose() {
        // An invisible character in the info string must not silently turn
        // a block off, and a reordering one is the §4.2 error.
        for (src, code, col) in [
            (
                "```vinex\u{200b} isolated\nz = 1 + 1 # => 3\n```\n",
                "fence-attribute",
                3,
            ),
            ("```vi\u{200d}nex\nz = 1\n```\n", "fence-attribute", 3),
            // So is `vinex` in another case.
            ("```Vinex\nz = 1\n```\n", "fence-attribute", 3),
            ("~~~VINEX isolated\nz = 1\n~~~\n", "fence-attribute", 3),
            // And a look-alike of it (UTS #39, after NFKC and case).
            ("```v\u{456}nex\nz = 1\n```\n", "fence-attribute", 3),
            ("```v\u{131}nex\nz = 1\n```\n", "fence-attribute", 3),
            ("```vin\u{435}x\nz = 1\n```\n", "fence-attribute", 3),
            (
                "```\u{ff56}\u{ff49}\u{ff4e}\u{ff45}\u{ff58}\nz = 1\n```\n",
                "fence-attribute",
                3,
            ),
            ("```\u{2174}inex\nz = 1\n```\n", "fence-attribute", 3),
            ("```V\u{130}NEX\nz = 1\n```\n", "fence-attribute", 3),
            // And `vinex` joined to an attribute by punctuation, or braced.
            ("```vinex,isolated\nz = 1\n```\n", "fence-attribute", 3),
            ("```vinex-isolated\nz = 1\n```\n", "fence-attribute", 3),
            ("```vinex.isolated\nz = 1\n```\n", "fence-attribute", 3),
            ("```{vinex}\nz = 1\n```\n", "fence-attribute", 3),
            ("```{.vinex}\nz = 1\n```\n", "fence-attribute", 3),
            ("```vinex \u{202e}isolated\nz = 1\n```\n", "parse", 9),
            ("```vinex\u{202e}\nz = 1\n```\n", "parse", 8),
        ] {
            let f = from_text(Path::new("d.md"), src, true);
            let found: Vec<(&str, usize, usize)> = f
                .diags
                .iter()
                .map(|d| (d.code.as_str(), d.line, d.col))
                .collect();
            assert_eq!(found, vec![(code, 0, col)], "{src:?}");
            assert!(f.units.is_empty(), "{src:?}");
        }
    }

    #[test]
    fn a_lone_carriage_return_on_a_vinex_fence_line_is_an_error() {
        // Markdown doesn't end the fence line at a lone CR: the next line
        // would become part of the info string and the block disappear.
        for src in [
            "```vinex\rx = 1 + 1\ny = 3 + 3\n```\n",
            "~~~vinex isolated\rx = 1\n~~~\n",
        ] {
            let f = from_text(Path::new("d.md"), src, true);
            let found: Vec<(&str, usize)> =
                f.diags.iter().map(|d| (d.code.as_str(), d.line)).collect();
            assert_eq!(found, vec![("fence-attribute", 0)], "{src:?}");
            assert!(f.diags[0].msg.contains("carriage return"), "{:?}", f.diags);
            assert!(f.units.is_empty());
        }
    }
}
