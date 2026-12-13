//! `vinex mcp`'s root (SPEC §15.1, `plans/m5-agents-mcp.md` §4.1): the one
//! directory whose files the tools may read and write. It is resolved once,
//! at start, and kept with its identity. A root that is a filesystem root,
//! the home directory or a directory holding it, the mount point holding the
//! home directory, or (under WSL) a Windows drive or user profile is
//! refused, each compared by identity, never by spelling.

use std::path::{Path, PathBuf};

/// A directory's identity: on Unix its device and inode; on Windows its
/// volume serial number and 128-bit file id (`FILE_ID_INFO`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileId {
    volume: u64,
    file: u128,
}

impl FileId {
    pub const fn new(volume: u64, file: u128) -> FileId {
        FileId { volume, file }
    }
}

/// The identity of the file or directory at `path` (symlinks followed).
#[cfg(unix)]
pub fn file_id(path: &Path) -> std::io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path)?;
    Ok(FileId::new(m.dev(), u128::from(m.ino())))
}

/// The identity of an open file.
#[cfg(unix)]
pub fn handle_id(f: &std::fs::File) -> std::io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let m = f.metadata()?;
    Ok(FileId::new(m.dev(), u128::from(m.ino())))
}

/// The identity of the file or directory at `path` (symlinks followed).
#[cfg(windows)]
pub fn file_id(path: &Path) -> std::io::Result<FileId> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    // No access is asked for, only the attributes; a directory needs
    // backup semantics to be opened at all.
    let f = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    handle_id(&f)
}

/// The identity of an open file: its volume serial number and 128-bit id.
#[cfg(windows)]
pub fn handle_id(f: &std::fs::File) -> std::io::Result<FileId> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO,
    };
    let mut info = FILE_ID_INFO::default();
    // SAFETY: `f` keeps the handle open for the whole call, and `info` is a
    // valid, writable FILE_ID_INFO whose size is the one given.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            f.as_raw_handle(),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(FileId::new(
        info.VolumeSerialNumber,
        u128::from_le_bytes(info.FileId.Identifier),
    ))
}

/// A root being served.
#[derive(Clone, Debug)]
pub struct Root {
    path: PathBuf,
    /// The path `--root` gave, made absolute and folded (not resolved).
    given: PathBuf,
    id: FileId,
    notes: Vec<String>,
}

impl Root {
    /// The canonical path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn id(&self) -> FileId {
        self.id
    }

    /// The path as shown: without `\\?\` on Windows.
    pub fn display(&self) -> String {
        display_path(&self.path)
    }

    /// What the server says on stderr about checks it couldn't make.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// A root on a scratch directory `dir` (canonical), unchecked.
    #[cfg(test)]
    pub(crate) fn scratch(dir: &Path) -> Root {
        Root {
            path: dir.to_path_buf(),
            given: dir.to_path_buf(),
            id: file_id(dir).expect("a scratch root"),
            notes: Vec::new(),
        }
    }
}

/// Why a root isn't served: a `usage` or `path` error, exit 2.
#[derive(Debug, PartialEq)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
    pub hint: Option<String>,
}

/// Which rule refused a directory: it picks the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The home directory, its mount point, or one holding them.
    Home,
    /// A Windows drive or user profile under WSL, or one holding them.
    Windows,
}

/// A line of `/proc/self/mountinfo`: where a file system is mounted, its
/// type and its super-options.
#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    pub point: PathBuf,
    pub fstype: String,
    pub super_options: String,
}

/// The mounts of a Linux mount table (`/proc/self/mountinfo`).
pub fn parse_mountinfo(text: &str) -> Vec<Mount> {
    // `id parent major:minor root mount-point options [optional…] - fstype
    // source super-options`; a malformed line is skipped.
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(' ').collect();
            let dash = fields.iter().skip(6).position(|f| *f == "-")? + 6;
            Some(Mount {
                point: PathBuf::from(unescape_octal(fields.get(4)?)),
                fstype: (*fields.get(dash + 1)?).to_string(),
                super_options: (*fields.get(dash + 3)?).to_string(),
            })
        })
        .collect()
}

/// A mount table's field: space, tab, newline and backslash are written
/// `\040`, `\011`, `\012` and `\134`.
fn unescape_octal(field: &str) -> String {
    let b = field.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let digits = b
            .get(i + 1..i + 4)
            .filter(|d| d.iter().all(|c| (b'0'..=b'7').contains(c)));
        match (b[i], digits) {
            (b'\\', Some(d)) => {
                let n = d.iter().fold(0u32, |n, c| n * 8 + u32::from(c - b'0'));
                out.push(n as u8);
                i += 4;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The mount point holding `resolved`: the longest mount point that is a
/// component-wise prefix of it.
pub fn mount_point_of(resolved: &Path, mounts: &[Mount]) -> Option<PathBuf> {
    mounts
        .iter()
        .filter(|m| resolved.starts_with(&m.point))
        .max_by_key(|m| m.point.components().count())
        .map(|m| m.point.clone())
}

/// The Windows drives WSL mounts: `drvfs`, or `9p` with `aname=drvfs`.
pub fn windows_drives(mounts: &[Mount]) -> Vec<PathBuf> {
    mounts
        .iter()
        .filter(|m| {
            m.fstype == "drvfs"
                || (m.fstype == "9p"
                    && m.super_options
                        .split([',', ';'])
                        .any(|o| o == "aname=drvfs"))
        })
        .map(|m| m.point.clone())
        .collect()
}

/// What [`refused_set`] needs of the file system.
pub trait Fs {
    /// The identity of `p`, if it can be found.
    fn id(&self, p: &Path) -> Option<FileId>;
    /// The directories directly in `p`.
    fn children(&self, p: &Path) -> Vec<PathBuf>;
}

/// The directories refused as a root, by identity.
pub fn refused_set(
    home: &Path,
    home_mount: Option<&Path>,
    drives: &[PathBuf],
    fs: &(impl Fs + ?Sized),
) -> Vec<(FileId, Why)> {
    let mut set = Vec::new();
    let mut add = |p: &Path, why: Why| {
        if let Some(id) = fs.id(p) {
            set.push((id, why));
        }
    };
    for p in home
        .ancestors()
        .chain(home_mount.into_iter().flat_map(Path::ancestors))
    {
        add(p, Why::Home);
    }
    drop(add);
    set.extend(drive_set(drives, fs));
    set
}

/// Under WSL, the directories refused for the Windows drives: each drive,
/// what holds it, its `Users` and every directory in that.
fn drive_set(drives: &[PathBuf], fs: &(impl Fs + ?Sized)) -> Vec<(FileId, Why)> {
    let mut set = Vec::new();
    for d in drives {
        let users = d.join("Users");
        let profiles = fs.children(&users);
        let dirs = d.ancestors().chain([users.as_path()]);
        for p in dirs.chain(profiles.iter().map(PathBuf::as_path)) {
            if let Some(id) = fs.id(p) {
                set.push((id, Why::Windows));
            }
        }
    }
    set
}

/// A path as shown: without the `\\?\` (or `\\?\UNC\`) prefix Windows'
/// `canonicalize` adds.
pub fn display_path(p: &Path) -> String {
    let s = p.display().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    s.strip_prefix(r"\\?\").map_or(s.clone(), str::to_string)
}

/// A request's `file`, reached from the root without leaving it (SPEC
/// §15.5): the directory holding it, held open, and its name there.
#[derive(Debug)]
pub struct RequestPath {
    /// The file's path: the root's, then the names the walk took.
    pub resolved: PathBuf,
    /// The path as given, as reports name it.
    pub display: String,
    /// Every directory from the root to the file's, held open: on Windows
    /// none of them can be renamed or removed meanwhile.
    dirs: Vec<Dir>,
    /// The file's name in the last of `dirs`.
    name: std::ffi::OsString,
    /// The identity of the file the walk found, taken through `dirs`.
    id: FileId,
    /// Whether the path's last name was a symlink (followed to `name`).
    link: bool,
    root: Root,
}

/// Why [`RequestPath::open`] didn't give a regular file.
#[derive(Debug)]
pub enum Opening {
    /// A directory, FIFO, device or socket: never opened.
    NotRegular,
    /// The name now holds another file than the walk found.
    Changed,
    Io(std::io::Error),
}

impl RequestPath {
    /// The name the walk reached, links followed: its extension decides
    /// how the file is read.
    pub fn name(&self) -> &Path {
        Path::new(&self.name)
    }

    /// Opens the file the walk found, through the directory it holds, never
    /// following a link: a regular file, the one found, or why not.
    pub fn open(&self) -> Result<std::fs::File, Opening> {
        let dir = self.dirs.last().expect("the walk holds the root");
        let (entry, id) = dir.entry(&self.name).map_err(Opening::Io)?;
        match entry {
            Entry::File if id == self.id => {}
            Entry::File | Entry::Link => return Err(Opening::Changed),
            Entry::Dir | Entry::Other => return Err(Opening::NotRegular),
        }
        let f = match dir.open_file(&self.name) {
            Ok(f) => f,
            Err(e) if is_link_error(&e) => return Err(Opening::Changed),
            Err(e) => return Err(Opening::Io(e)),
        };
        let meta = f.metadata().map_err(Opening::Io)?;
        if meta.file_type().is_symlink() {
            return Err(Opening::Changed);
        }
        if !meta.is_file() {
            return Err(Opening::NotRegular);
        }
        if handle_id(&f).map_err(Opening::Io)? != self.id {
            return Err(Opening::Changed);
        }
        Ok(f)
    }

    /// Step 7 of SPEC §15.5, on the file opened: its own path (as the OS
    /// tells it) must be in the root, or it must be the file the walk
    /// found inside the root (a hard link's other name), its identity taken
    /// through the directories the walk holds.
    pub fn check_opened(&self, f: &std::fs::File) -> Result<(), crate::files::FileError> {
        if opened_path(f).is_some_and(|p| within(self.root.id, &p)) || self.same_file(f) {
            return Ok(());
        }
        Err(crate::files::FileError::Path(format!(
            "`{}` resolves outside the root `{}`",
            self.display,
            self.root.display()
        )))
    }

    /// Where writing the file goes: its name in the directory the walk
    /// holds, named as given.
    pub fn dest(&self) -> Result<crate::files::Dest, crate::files::FileError> {
        let dir = self.dirs.last().expect("the walk holds the root");
        #[cfg(unix)]
        {
            let fd = dir.fd.try_clone().map_err(crate::files::FileError::Write)?;
            crate::files::Dest::in_dir(self.display.clone(), self.link, fd, &self.name)
        }
        #[cfg(not(unix))]
        Ok(crate::files::Dest::at(
            self.display.clone(),
            self.link,
            dir.path.join(&self.name),
        ))
    }

    /// Before a write (SPEC §15.5): the root must still be the one served,
    /// and the path, walked again from it, must still lead to the file read,
    /// by the same name in the same directory.
    pub fn recheck(&self) -> Result<(), crate::files::FileError> {
        use crate::files::FileError;
        let root_moved = || {
            FileError::Path(format!(
                "the root `{}` was moved or replaced; restart vinex mcp",
                self.root.display()
            ))
        };
        if !Dir::root(&self.root.path).is_ok_and(|(_, id)| id == self.root.id) {
            return Err(root_moved());
        }
        let moved = || {
            FileError::Changed(format!(
                "`{}` was moved or replaced since vinex read it; nothing was written",
                self.display
            ))
        };
        let again = request_path(&self.root, &self.display).map_err(|_| moved())?;
        let dir = |r: &RequestPath| r.dirs.last().and_then(|d| d.id().ok());
        let same = again.id == self.id
            && again.name == self.name
            && again.link == self.link
            && dir(&again).is_some()
            && dir(&again) == dir(self);
        if same {
            Ok(())
        } else {
            Err(moved())
        }
    }

    /// Whether `f` is the file the walk found (the step-7 fallback).
    fn same_file(&self, f: &std::fs::File) -> bool {
        handle_id(f).is_ok_and(|id| id == self.id)
    }
}

/// What a name in a directory is, never following a link.
#[derive(Debug, PartialEq)]
enum Entry {
    Dir,
    File,
    Link,
    /// A FIFO, device or socket.
    Other,
}

/// A directory the walk holds open.
#[derive(Debug)]
struct Dir {
    #[cfg(unix)]
    fd: std::os::fd::OwnedFd,
    /// Opened without delete sharing: it can't be renamed or removed while
    /// held, so `path` keeps naming it.
    #[cfg(windows)]
    handle: std::fs::File,
    #[cfg(windows)]
    path: PathBuf,
}

/// How a directory is opened to walk through it: for searching only, so
/// one that can't be listed is walked, as the OS's own lookups do.
#[cfg(target_os = "macos")]
pub(crate) const SEARCH: libc::c_int = libc::O_SEARCH;
#[cfg(target_os = "linux")]
pub(crate) const SEARCH: libc::c_int = libc::O_PATH | libc::O_DIRECTORY;
#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
pub(crate) const SEARCH: libc::c_int = libc::O_DIRECTORY;

#[cfg(unix)]
fn c_name(name: &std::ffi::OsStr) -> std::io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(name.as_bytes())
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))
}

#[cfg(unix)]
impl Dir {
    /// Its identity.
    fn id(&self) -> std::io::Result<FileId> {
        handle_id(&std::fs::File::from(self.fd.try_clone()?))
    }

    fn root(path: &Path) -> std::io::Result<(Dir, FileId)> {
        use std::os::unix::fs::OpenOptionsExt;
        let f = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(SEARCH | libc::O_CLOEXEC)
            .open(path)?;
        let id = handle_id(&f)?;
        Ok((Dir { fd: f.into() }, id))
    }

    /// `name` here, not followed if a link: what it is and its identity.
    fn entry(&self, name: &std::ffi::OsStr) -> std::io::Result<(Entry, FileId)> {
        use std::os::fd::AsRawFd;
        let c = c_name(name)?;
        let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: the descriptor is open while `self` lives, `c` is a valid
        // C string, and `st` is writable for one `stat`.
        let r = unsafe {
            libc::fstatat(
                self.fd.as_raw_fd(),
                c.as_ptr(),
                st.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if r != 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: fstatat succeeded, so it filled `st`.
        let st = unsafe { st.assume_init() };
        let entry = match st.st_mode & libc::S_IFMT {
            libc::S_IFDIR => Entry::Dir,
            libc::S_IFREG => Entry::File,
            libc::S_IFLNK => Entry::Link,
            _ => Entry::Other,
        };
        #[allow(clippy::unnecessary_cast)] // `dev_t`'s width differs by system
        let id = FileId::new(st.st_dev as u64, u128::from(st.st_ino as u64));
        Ok((entry, id))
    }

    fn read_link(&self, name: &std::ffi::OsStr) -> std::io::Result<PathBuf> {
        use std::os::fd::AsRawFd;
        use std::os::unix::ffi::OsStringExt;
        let c = c_name(name)?;
        let mut buf = vec![0u8; 256];
        loop {
            // SAFETY: as in `entry`; `buf` is writable for its length.
            let n = unsafe {
                libc::readlinkat(
                    self.fd.as_raw_fd(),
                    c.as_ptr(),
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                )
            };
            if n < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let n = n as usize;
            if n < buf.len() {
                buf.truncate(n);
                return Ok(PathBuf::from(std::ffi::OsString::from_vec(buf)));
            }
            buf.resize(buf.len() * 2, 0);
        }
    }

    fn open_at(
        &self,
        name: &std::ffi::OsStr,
        flags: libc::c_int,
    ) -> std::io::Result<std::fs::File> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let c = c_name(name)?;
        let flags = flags | libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        // SAFETY: as in `entry`.
        let fd = unsafe { libc::openat(self.fd.as_raw_fd(), c.as_ptr(), flags) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: `fd` was just opened and is owned by nothing else.
        Ok(unsafe { std::fs::File::from_raw_fd(fd) })
    }

    fn open_dir(&self, name: &std::ffi::OsStr) -> std::io::Result<Dir> {
        let f = self.open_at(name, SEARCH)?;
        // Linux's `O_PATH | O_NOFOLLOW` would open a link itself.
        #[cfg(target_os = "linux")]
        if !f.metadata()?.is_dir() {
            return Err(not_a_directory());
        }
        Ok(Dir { fd: f.into() })
    }

    /// Opens `name`, a link not followed, a FIFO never waited on.
    fn open_file(&self, name: &std::ffi::OsStr) -> std::io::Result<std::fs::File> {
        self.open_at(name, libc::O_NONBLOCK)
    }
}

#[cfg(windows)]
impl Dir {
    /// Opens a directory without following a reparse point, and without
    /// delete sharing.
    fn open_path(path: PathBuf) -> std::io::Result<Dir> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FILE_SHARE_WRITE,
        };
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)?;
        let meta = handle.metadata()?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(std::io::Error::from_raw_os_error(
                windows_sys::Win32::Foundation::ERROR_DIRECTORY as i32,
            ));
        }
        Ok(Dir { handle, path })
    }

    /// Its identity.
    fn id(&self) -> std::io::Result<FileId> {
        handle_id(&self.handle)
    }

    fn root(path: &Path) -> std::io::Result<(Dir, FileId)> {
        let d = Dir::open_path(path.to_path_buf())?;
        let id = handle_id(&d.handle)?;
        Ok((d, id))
    }

    fn entry(&self, name: &std::ffi::OsStr) -> std::io::Result<(Entry, FileId)> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        // Attributes only, the reparse point itself if it is one.
        let f = std::fs::OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(self.path.join(name))?;
        let meta = f.metadata()?;
        let t = meta.file_type();
        let entry = if t.is_symlink() {
            Entry::Link
        } else if t.is_dir() {
            Entry::Dir
        } else if t.is_file() {
            Entry::File
        } else {
            Entry::Other
        };
        Ok((entry, handle_id(&f)?))
    }

    fn read_link(&self, name: &std::ffi::OsStr) -> std::io::Result<PathBuf> {
        // `\\?\C:\…` targets (junctions) are shown as `C:\…`.
        std::fs::read_link(self.path.join(name)).map(|t| PathBuf::from(display_path(&t)))
    }

    fn open_dir(&self, name: &std::ffi::OsStr) -> std::io::Result<Dir> {
        Dir::open_path(self.path.join(name))
    }

    /// Opens `name`, a reparse point not followed (`open` refuses one).
    fn open_file(&self, name: &std::ffi::OsStr) -> std::io::Result<std::fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
            .open(self.path.join(name))
    }
}

/// Whether an open failed because the name had become a link.
fn is_link_error(e: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        // Linux and macOS say ELOOP; FreeBSD says EMLINK.
        matches!(e.raw_os_error(), Some(libc::ELOOP) | Some(libc::EMLINK))
    }
    #[cfg(windows)]
    {
        let _ = e;
        false
    }
}

/// "Not a directory": a name that isn't one, followed by another name.
fn not_a_directory() -> std::io::Error {
    #[cfg(unix)]
    {
        std::io::Error::from_raw_os_error(libc::ENOTDIR)
    }
    #[cfg(windows)]
    {
        std::io::Error::from_raw_os_error(windows_sys::Win32::Foundation::ERROR_DIRECTORY as i32)
    }
}

/// Why a request's `file` isn't read: a `path` error.
#[derive(Debug)]
pub enum PathRefusal {
    /// Refused, with this message (SPEC §15.5).
    Refused(String),
    /// Inside the root, but it can't be read: the OS's reason.
    Unreadable(std::io::Error),
}

/// The most links followed in resolving one path, as Linux allows.
const MAX_LINKS: usize = 40;

/// How often a name that changed while it was being opened is looked at
/// again before giving up.
const MAX_RETRIES: usize = 40;

/// Resolves a request's `file` under `root` (SPEC §15.5): its spelling
/// checked, then walked one name at a time from the root, held open, never
/// looking at a name outside it. A `..` at the root, an absolute path that
/// doesn't start with the root, and a link that leads out are refused
/// before anything outside is looked up, so the answer is the same whether
/// what lies outside exists or not.
pub fn request_path(root: &Root, given: &str) -> Result<RequestPath, PathRefusal> {
    if let Some(m) = refused_spelling(given, cfg!(windows)) {
        return Err(PathRefusal::Refused(m));
    }
    let shown = root.display();
    let moved = || {
        PathRefusal::Refused(format!(
            "the root `{shown}` was moved or replaced; restart vinex mcp"
        ))
    };
    let (top, id) = Dir::root(&root.path).map_err(|_| moved())?;
    if id != root.id {
        return Err(moved());
    }
    let refused = |linked: bool| {
        PathRefusal::Refused(if linked {
            format!("`{given}` resolves outside the root `{shown}`")
        } else {
            format!("`{given}` is outside the root `{shown}`")
        })
    };
    let given_path = Path::new(given);
    let names = if given_path.has_root() {
        under_root(root, given_path).ok_or_else(|| refused(false))?
    } else {
        names_of(given_path)
    };
    let mut walk = Walk {
        dirs: vec![top],
        path: root.path.clone(),
        pending: names.into(),
        linked: false,
        link: false,
    };
    walk.fold().map_err(|()| refused(false))?;
    let (mut links, mut retries) = (0, 0);
    while let Some(name) = walk.pending.pop_front() {
        if name == ".." {
            if walk.dirs.len() == 1 {
                return Err(refused(walk.linked));
            }
            walk.dirs.pop();
            walk.path.pop();
            continue;
        }
        if name == "." {
            // Each name walked so far is a directory.
            continue;
        }
        let dir = walk.dirs.last().expect("the walk holds the root");
        let up_next = walk.pending.front().is_some_and(|n| n == "..");
        // Most names on the way are directories: opened first, looked at
        // only when that fails.
        if !walk.pending.is_empty() && !up_next {
            if let Ok(d) = dir.open_dir(&name) {
                walk.dirs.push(d);
                walk.path.push(&name);
                continue;
            }
        }
        let (entry, id) = dir.entry(&name).map_err(PathRefusal::Unreadable)?;
        match entry {
            Entry::Link => {
                // The path's last name: what is read is a link's target.
                walk.link |= walk.pending.is_empty();
                links += 1;
                if links > MAX_LINKS {
                    return Err(PathRefusal::Unreadable(std::io::Error::other(
                        "too many levels of symbolic links",
                    )));
                }
                let target = dir.read_link(&name).map_err(PathRefusal::Unreadable)?;
                let names = if target.has_root() {
                    let names = under_root(root, &target).ok_or_else(|| refused(true))?;
                    walk.dirs.truncate(1);
                    walk.path = root.path.clone();
                    names
                } else {
                    names_of(&target)
                };
                walk.linked = true;
                for n in names.into_iter().rev() {
                    walk.pending.push_front(n);
                }
                walk.fold().map_err(|()| refused(true))?;
            }
            _ if walk.pending.is_empty() => {
                walk.path.push(&name);
                return Ok(RequestPath {
                    resolved: walk.path,
                    display: given.to_string(),
                    dirs: walk.dirs,
                    name,
                    id,
                    link: walk.link,
                    root: root.clone(),
                });
            }
            // `x/..` with `x` a directory: where the walk is.
            Entry::Dir if up_next => {
                walk.pending.pop_front();
            }
            Entry::Dir => match dir.open_dir(&name) {
                Ok(d) => {
                    walk.dirs.push(d);
                    walk.path.push(&name);
                }
                // It changed between the look and the open: look again.
                Err(_) if retries < MAX_RETRIES => {
                    retries += 1;
                    walk.pending.push_front(name);
                }
                Err(e) => return Err(PathRefusal::Unreadable(e)),
            },
            Entry::File | Entry::Other => {
                return Err(PathRefusal::Unreadable(not_a_directory()));
            }
        }
    }
    // A directory (`sub/..`, `sub/`): its name has no extension, so the
    // load refuses it, as the CLI does, before anything is opened.
    Ok(RequestPath {
        resolved: walk.path,
        display: given.to_string(),
        dirs: walk.dirs,
        name: ".".into(),
        id: root.id,
        link: walk.link,
        root: root.clone(),
    })
}

/// Where a request's walk stands.
struct Walk {
    /// The root, then each directory entered, held open.
    dirs: Vec<Dir>,
    /// Their path, from the root's.
    path: PathBuf,
    /// The names still to walk: names, `.` and `..`.
    pending: std::collections::VecDeque<std::ffi::OsString>,
    /// Whether a link was followed (which message a refusal gets).
    linked: bool,
    /// Whether the path's last name was a link.
    link: bool,
}

impl Walk {
    /// On Windows, `..` is folded before the file system sees a path, as
    /// Windows does: `a.vx\..\b.vx` is `b.vx`. `Err`: a `..` above the root.
    /// Elsewhere `..` is the parent of the directory reached.
    fn fold(&mut self) -> Result<(), ()> {
        if !cfg!(windows) {
            return Ok(());
        }
        let mut kept: Vec<std::ffi::OsString> = Vec::new();
        let mut up = 0;
        for n in self.pending.drain(..) {
            if n == "." {
                continue;
            }
            if n == ".." {
                if kept.pop().is_none() {
                    up += 1;
                }
                continue;
            }
            kept.push(n);
        }
        if up >= self.dirs.len() {
            return Err(());
        }
        for _ in 0..up {
            self.dirs.pop();
            self.path.pop();
        }
        self.pending = kept.into();
        Ok(())
    }
}

/// The names of a relative path: names, `.` and `..`.
/// A trailing `/` or `/.` asks for a directory: it is kept as a last `.`,
/// so a file before it is "not a directory", as the OS says (Windows folds
/// both away).
fn names_of(p: &Path) -> Vec<std::ffi::OsString> {
    let mut names: Vec<_> = p
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();
    if wants_dir(p) {
        names.push(".".into());
    }
    names
}

fn wants_dir(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let b = p.as_os_str().as_bytes();
        b.ends_with(b"/") || b.ends_with(b"/.")
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        false
    }
}

/// The names of absolute `p` below the root, when `p` starts with one of
/// the root's spellings (its resolved path, or the path `--root` gave);
/// `None` otherwise. Spellings are compared, nothing is looked up: case
/// aside on Windows, exactly elsewhere.
fn under_root(root: &Root, p: &Path) -> Option<Vec<std::ffi::OsString>> {
    strip_spelling(&root.path, p)
        .or_else(|| strip_spelling(Path::new(&root.display()), p))
        .or_else(|| strip_spelling(&root.given, p))
}

fn strip_spelling(spelling: &Path, p: &Path) -> Option<Vec<std::ffi::OsString>> {
    let same = |a: &std::ffi::OsStr, b: &std::ffi::OsStr| {
        if cfg!(windows) {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        } else {
            a == b
        }
    };
    let mut rest = p.components();
    for c in spelling.components() {
        if !same(c.as_os_str(), rest.next()?.as_os_str()) {
            return None;
        }
    }
    let mut names: Vec<_> = rest.map(|c| c.as_os_str().to_os_string()).collect();
    if wants_dir(p) {
        names.push(".".into());
    }
    Some(names)
}

/// Whether `p` is the directory with identity `root`, or in it: walks
/// `p`'s ancestors, comparing identities, never spellings.
fn within(root: FileId, p: &Path) -> bool {
    p.ancestors().any(|a| file_id(a).is_ok_and(|id| id == root))
}

/// The path of an open file, as the OS tells it: `F_GETPATH` on macOS.
#[cfg(target_os = "macos")]
fn opened_path(f: &std::fs::File) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::io::AsRawFd;
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: `f` keeps the descriptor open, and `buf` is writable for
    // PATH_MAX bytes, the most F_GETPATH writes.
    let r = unsafe { libc::fcntl(f.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) };
    if r == -1 {
        return None;
    }
    let len = buf.iter().position(|&b| b == 0)?;
    buf.truncate(len);
    Some(PathBuf::from(std::ffi::OsString::from_vec(buf)))
}

/// The path of an open file, as the OS tells it: `/proc/self/fd/<n>`.
#[cfg(target_os = "linux")]
fn opened_path(f: &std::fs::File) -> Option<PathBuf> {
    use std::os::unix::io::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd())).ok()
}

/// The path of an open file, as the OS tells it:
/// `GetFinalPathNameByHandleW`.
#[cfg(windows)]
fn opened_path(f: &std::fs::File) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, VOLUME_NAME_DOS,
    };
    let mut buf = vec![0u16; 32_768];
    // SAFETY: `f` keeps the handle open, and `buf` is writable for the
    // length given; both outlive the call.
    let n = unsafe {
        GetFinalPathNameByHandleW(
            f.as_raw_handle(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
        )
    } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

/// Other systems don't tell: the identity check alone decides.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn opened_path(_: &std::fs::File) -> Option<PathBuf> {
    None
}

/// Step 1 of SPEC §15.5: a `file` refused before the file system is
/// touched, by its spelling alone (`windows`: Windows' rules too). The
/// message, with `file` as given.
pub fn refused_spelling(file: &str, windows: bool) -> Option<String> {
    if file.is_empty() {
        return Some("`file` is empty".into());
    }
    if file == "-" {
        return Some("`-` is stdin, which carries the protocol; give a file under the root".into());
    }
    if file.contains('\0') {
        return Some(format!("`{file}` contains a NUL character"));
    }
    if !windows {
        return None;
    }
    let sep = |c: Option<char>| matches!(c, Some('\\' | '/'));
    let mut chars = file.chars();
    let (first, second, third) = (chars.next(), chars.next(), chars.next());
    if sep(first) && sep(second) {
        return Some(format!(
            "`{file}` is a network or device path; vinex mcp reads only files under the root"
        ));
    }
    let drive = first.is_some_and(|c| c.is_ascii_alphabetic()) && second == Some(':');
    if sep(first) || (drive && !sep(third)) {
        return Some(format!(
            "`{file}` is relative to a drive or to its root; give a path relative to the root, or a full path"
        ));
    }
    let rest = if drive { &file[2..] } else { file };
    if rest.contains(':') {
        return Some(format!("`{file}` names an alternate data stream (`:`)"));
    }
    None
}

/// `p` with `.` and `..` folded lexically, the file system untouched: a
/// `..` removes the name before it (a relative path keeps the `..`s it
/// can't fold; at a root they stay at the root).
pub fn fold(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out: Vec<Component> = Vec::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => match out.last() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => out.push(c),
            },
            c => out.push(c),
        }
    }
    out.iter().collect()
}

/// The file system as it is.
pub struct RealFs;

impl Fs for RealFs {
    fn id(&self, p: &Path) -> Option<FileId> {
        file_id(p).ok()
    }

    fn children(&self, p: &Path) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(p) else {
            return Vec::new();
        };
        entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect()
    }
}

/// What [`open_root_on`] reads of the machine besides the root itself.
pub struct Host<'a> {
    /// The home directory, if known.
    pub home: Option<PathBuf>,
    /// The mount point of the file system holding a (resolved) directory,
    /// or why it can't be found.
    pub mount_of: &'a dyn Fn(&Path) -> Result<PathBuf, String>,
    /// The Windows drives WSL mounts.
    pub drives: Vec<PathBuf>,
    pub fs: &'a dyn Fs,
}

/// The variable naming the home directory.
const HOME_VAR: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// The home directory: the environment's (`HOME`; on Windows
/// `USERPROFILE`) unless it is unset or empty, else the OS's.
pub fn home_from(
    var: Option<std::ffi::OsString>,
    os: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    match var {
        Some(v) if !v.is_empty() => Some(PathBuf::from(v)),
        _ => os(),
    }
}

/// Resolves `--root` and refuses the roots SPEC §15.1 refuses, with the
/// real environment, file system and mount table.
pub fn open_root(given: Option<&Path>) -> Result<Root, Refusal> {
    let (drives, mounts) = mount_table();
    let mount_of = |home: &Path| home_mount(home, mounts.as_deref());
    let host = Host {
        home: home_from(std::env::var_os(HOME_VAR), os_home),
        mount_of: &mount_of,
        drives,
        fs: &RealFs,
    };
    open_root_on(given, &host)
}

/// [`open_root`] on `host`.
pub fn open_root_on(given: Option<&Path>, host: &Host) -> Result<Root, Refusal> {
    let generic_hint = || Some("vinex mcp --root /path/to/project".to_string());
    let Some(given) = given else {
        return Err(Refusal {
            code: "usage",
            message: "vinex mcp needs --root <dir>, the directory whose files its tools may read and write".into(),
            hint: generic_hint(),
        });
    };
    let cannot = |why: String| Refusal {
        code: "path",
        message: format!("cannot serve `{}`: {why}", given.display()),
        hint: None,
    };
    let path = std::fs::canonicalize(given).map_err(|e| cannot(e.to_string()))?;
    if !path.is_dir() {
        return Err(cannot("not a directory".into()));
    }
    std::fs::read_dir(&path).map_err(|e| cannot(e.to_string()))?;
    let id = file_id(&path).map_err(|e| cannot(e.to_string()))?;
    let refusing = |what: &str, hint: Option<String>| Refusal {
        code: "path",
        message: format!(
            "refusing to serve `{}`: the root must be a project's directory, not {what}",
            display_path(&path)
        ),
        hint,
    };
    if path.parent().is_none() {
        return Err(refusing("a filesystem root", generic_hint()));
    }
    let mut notes = Vec::new();
    let mut set = Vec::new();
    // A home that isn't a directory would check the root against the
    // wrong directories: refused rather than weakened.
    let home = match &host.home {
        None => None,
        Some(h) => match std::fs::canonicalize(h) {
            Ok(resolved) if resolved.is_dir() => Some(resolved),
            _ => {
                return Err(Refusal {
                    code: "path",
                    message: format!(
                        "cannot check the root against the home directory: {HOME_VAR} is `{}`, not a directory",
                        display_path(h)
                    ),
                    hint: Some(format!(
                        "set {HOME_VAR} to an existing directory: your home directory, or any directory for a user without one"
                    )),
                })
            }
        },
    };
    match &home {
        Some(home) => {
            let mount = match (host.mount_of)(home) {
                Ok(m) => Some(m),
                Err(why) => {
                    notes.push(format!(
                        "vinex mcp: cannot find the mount point of the home directory ({why}); not checking the root against it"
                    ));
                    None
                }
            };
            set = refused_set(home, mount.as_deref(), &host.drives, host.fs);
        }
        None => {
            notes.push(
                "vinex mcp: no home directory known; not checking the root against it".into(),
            );
            set.extend(drive_set(&host.drives, host.fs));
        }
    }
    let project = |base: &str| {
        format!(
            "vinex mcp --root {base}{}path{0}to{0}project",
            std::path::MAIN_SEPARATOR
        )
    };
    let hint = Some(match &home {
        Some(h) => project(&display_path(h)),
        None => project(""),
    });
    match set.iter().find(|(i, _)| *i == id).map(|(_, why)| why) {
        Some(Why::Home) => Err(refusing("the home directory or one that holds it", hint)),
        Some(Why::Windows) => Err(refusing(
            "a Windows drive, a user profile or one that holds them",
            hint,
        )),
        None => {
            let given = match std::env::current_dir() {
                Ok(cwd) => fold(&cwd.join(given)),
                Err(_) => fold(given),
            };
            Ok(Root {
                path,
                given,
                id,
                notes,
            })
        }
    }
}

/// The Linux mount table, for WSL's drives and the home's mount point:
/// the drives, and the mounts (or why they can't be read).
#[cfg(target_os = "linux")]
fn mount_table() -> (Vec<PathBuf>, Result<Vec<Mount>, String>) {
    match std::fs::read_to_string("/proc/self/mountinfo") {
        Ok(text) => {
            let mounts = parse_mountinfo(&text);
            (windows_drives(&mounts), Ok(mounts))
        }
        Err(e) => (Vec::new(), Err(format!("/proc/self/mountinfo: {e}"))),
    }
}

#[cfg(not(target_os = "linux"))]
fn mount_table() -> (Vec<PathBuf>, Result<Vec<Mount>, String>) {
    (Vec::new(), Ok(Vec::new()))
}

/// The mount point of the file system holding `home` (resolved).
#[cfg(target_os = "linux")]
fn home_mount(home: &Path, mounts: Result<&[Mount], &String>) -> Result<PathBuf, String> {
    let mounts = mounts.map_err(Clone::clone)?;
    mount_point_of(home, mounts).ok_or_else(|| "no mount holds it".into())
}

/// The mount point of the file system holding `home`: `statfs`'s
/// `f_mntonname`.
#[cfg(target_os = "macos")]
fn home_mount(home: &Path, _: Result<&[Mount], &String>) -> Result<PathBuf, String> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let c = std::ffi::CString::new(home.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: an all-zero `statfs` is a valid value of the plain C struct.
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a NUL-terminated path and `st` a writable `statfs`,
    // both alive for the call.
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let name: Vec<u8> = st
        .f_mntonname
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| b as u8)
        .collect();
    Ok(PathBuf::from(std::ffi::OsString::from_vec(name)))
}

/// The mount point of the volume holding `home`: `GetVolumePathNameW`.
#[cfg(windows)]
fn home_mount(home: &Path, _: Result<&[Mount], &String>) -> Result<PathBuf, String> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW;
    let wide: Vec<u16> = home.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut buf = vec![0u16; 32_768];
    // SAFETY: `wide` is NUL-terminated and `buf` writable for the length
    // given; both outlive the call.
    let ok = unsafe { GetVolumePathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let len = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn home_mount(_: &Path, _: Result<&[Mount], &String>) -> Result<PathBuf, String> {
    Err("not known on this system".into())
}

/// The home directory the OS records for this user: `getpwuid_r`.
#[cfg(unix)]
fn os_home() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut size = 1024usize;
    loop {
        let mut buf = vec![0 as libc::c_char; size];
        // SAFETY: an all-zero `passwd` is a valid value of the plain C struct.
        let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: `pw`, `buf` (of the length given) and `found` are
        // writable and outlive the call.
        let r = unsafe {
            libc::getpwuid_r(
                libc::getuid(),
                &mut pw,
                buf.as_mut_ptr(),
                buf.len(),
                &mut found,
            )
        };
        if r == libc::ERANGE && size < 1 << 20 {
            size *= 4;
            continue;
        }
        if r != 0 || found.is_null() || pw.pw_dir.is_null() {
            return None;
        }
        // SAFETY: on success `pw_dir` points to a NUL-terminated string in
        // `buf`, which is still alive.
        let dir = unsafe { std::ffi::CStr::from_ptr(pw.pw_dir) };
        let bytes = dir.to_bytes().to_vec();
        return (!bytes.is_empty()).then(|| PathBuf::from(std::ffi::OsString::from_vec(bytes)));
    }
}

/// The user's profile directory: `SHGetKnownFolderPath(FOLDERID_Profile)`.
#[cfg(windows)]
fn os_home() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Profile, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let mut path: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: the folder id is a valid GUID, a null token means the current
    // user, and `path` receives a string the call allocates.
    let hr = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_Profile,
            KF_FLAG_DEFAULT as u32,
            std::ptr::null_mut(),
            &mut path,
        )
    };
    let home = if hr == 0 && !path.is_null() {
        // SAFETY: on success `path` is a NUL-terminated UTF-16 string.
        let len = (0..).take_while(|&i| unsafe { *path.add(i) } != 0).count();
        // SAFETY: `path` holds `len` valid units before its NUL.
        let units = unsafe { std::slice::from_raw_parts(path, len) };
        Some(PathBuf::from(std::ffi::OsString::from_wide(units)))
    } else {
        None
    };
    // SAFETY: `path` was allocated by SHGetKnownFolderPath (freeing null
    // is allowed), and isn't used after.
    unsafe { CoTaskMemFree(path.cast()) };
    home.filter(|h| !h.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WSL: &str = r"85 60 0:61 / /mnt/c rw,noatime - 9p C:\134 rw,aname=drvfs;path=C:\;uid=1000;gid=1000
86 60 0:62 / /c rw,noatime - drvfs D:\134 rw
";

    fn mount(point: &str, fstype: &str, super_options: &str) -> Mount {
        Mount {
            point: point.into(),
            fstype: fstype.into(),
            super_options: super_options.into(),
        }
    }

    #[test]
    fn the_mount_table_is_read_with_its_escapes() {
        let mounts = parse_mountinfo(WSL);
        assert_eq!(mounts.len(), 2, "{mounts:?}");
        assert_eq!(mounts[0].point, Path::new("/mnt/c"));
        assert_eq!(mounts[0].fstype, "9p");
        assert!(mounts[0].super_options.contains("aname=drvfs"));
        assert_eq!(mounts[1].point, Path::new("/c"));
        assert_eq!(mounts[1].fstype, "drvfs");
        let spaced =
            parse_mountinfo("36 35 98:0 / /mnt/my\\040disk rw shared:1 - ext4 /dev/sda1 rw\n");
        assert_eq!(spaced, [mount("/mnt/my disk", "ext4", "rw")]);
    }

    #[test]
    fn the_mount_point_is_the_longest_component_wise_prefix() {
        let mounts = [
            mount("/", "overlay", "rw"),
            mount("/workspaces/repo", "ext4", "rw"),
            mount("/proc", "proc", "rw"),
        ];
        assert_eq!(
            mount_point_of(Path::new("/home/vscode"), &mounts),
            Some(PathBuf::from("/"))
        );
        assert_eq!(
            mount_point_of(Path::new("/workspaces/repo/src"), &mounts),
            Some(PathBuf::from("/workspaces/repo"))
        );
        let mounts = [mount("/", "ext4", "rw"), mount("/tmp", "tmpfs", "rw")];
        assert_eq!(
            mount_point_of(Path::new("/tmpx/a"), &mounts),
            Some(PathBuf::from("/"))
        );
    }

    #[test]
    fn wsl_drives_are_drvfs_or_9p_with_aname_drvfs() {
        let mounts = parse_mountinfo(WSL);
        assert_eq!(
            windows_drives(&mounts),
            [PathBuf::from("/mnt/c"), PathBuf::from("/c")]
        );
        let plain = [
            mount("/mnt/wsl", "9p", "rw,aname=other;path=x"),
            mount("/", "ext4", "rw"),
        ];
        assert!(windows_drives(&plain).is_empty());
    }

    /// A file system of directories, ids by a table (two paths may share
    /// one), children by a table.
    #[derive(Default)]
    struct FakeFs {
        ids: std::collections::HashMap<PathBuf, FileId>,
        children: std::collections::HashMap<PathBuf, Vec<PathBuf>>,
    }

    impl FakeFs {
        /// Each path its own id, in order; `same` pairs share the first's.
        fn new(paths: &[&str], same: &[(&str, &str)]) -> FakeFs {
            let mut fs = FakeFs::default();
            for (n, p) in paths.iter().enumerate() {
                fs.ids.insert(p.into(), FileId::new(1, n as u128));
            }
            for (a, b) in same {
                let id = fs.ids[Path::new(a)];
                fs.ids.insert(b.into(), id);
            }
            fs
        }

        fn why(&self, set: &[(FileId, Why)], p: &str) -> Option<Why> {
            let id = self.ids.get(Path::new(p)).expect(p);
            set.iter().find(|(i, _)| i == id).map(|(_, w)| *w)
        }
    }

    impl Fs for FakeFs {
        fn id(&self, p: &Path) -> Option<FileId> {
            self.ids.get(p).copied()
        }
        fn children(&self, p: &Path) -> Vec<PathBuf> {
            self.children.get(p).cloned().unwrap_or_default()
        }
    }

    #[test]
    fn macos_refuses_the_home_its_volume_and_what_holds_them() {
        let fs = FakeFs::new(
            &[
                "/",
                "/Users",
                "/Users/alice",
                "/System",
                "/System/Volumes",
                "/System/Volumes/Data",
                "/System/Volumes/Data/Users/alice/p",
                "/Volumes/USB",
            ],
            &[("/Users", "/System/Volumes/Data/Users")],
        );
        let set = refused_set(
            Path::new("/Users/alice"),
            Some(Path::new("/System/Volumes/Data")),
            &[],
            &fs,
        );
        for p in [
            "/System/Volumes/Data",
            "/System/Volumes",
            "/System",
            "/Users",
            "/System/Volumes/Data/Users",
            "/Users/alice",
            "/",
        ] {
            assert_eq!(fs.why(&set, p), Some(Why::Home), "{p}");
        }
        assert_eq!(fs.why(&set, "/System/Volumes/Data/Users/alice/p"), None);
        assert_eq!(fs.why(&set, "/Volumes/USB"), None);
    }

    #[test]
    fn a_devcontainer_serves_its_workspace_mount() {
        let fs = FakeFs::new(
            &[
                "/",
                "/home",
                "/home/vscode",
                "/workspaces",
                "/workspaces/repo",
            ],
            &[],
        );
        let mounts = [
            mount("/", "overlay", "rw"),
            mount("/workspaces/repo", "ext4", "rw"),
        ];
        let home = Path::new("/home/vscode");
        let m = mount_point_of(home, &mounts);
        let set = refused_set(home, m.as_deref(), &windows_drives(&mounts), &fs);
        assert_eq!(fs.why(&set, "/workspaces/repo"), None);
        assert_eq!(fs.why(&set, "/workspaces"), None);
        assert_eq!(fs.why(&set, "/home"), Some(Why::Home));
        assert_eq!(fs.why(&set, "/"), Some(Why::Home));
    }

    #[test]
    fn wsl_refuses_windows_drives_and_profiles_wherever_they_are_mounted() {
        for at in ["/mnt/c", "/c"] {
            let users = format!("{at}/Users");
            let alice = format!("{users}/alice");
            let public = format!("{users}/Public");
            let project = format!("{alice}/p");
            let mut fs = FakeFs::new(
                &[
                    "/",
                    "/mnt",
                    "/home",
                    "/home/alice",
                    at,
                    &users,
                    &alice,
                    &public,
                    &project,
                ],
                &[],
            );
            fs.children.insert(
                users.clone().into(),
                vec![alice.clone().into(), public.clone().into()],
            );
            let table = format!("1 0 0:1 / / rw - ext4 /dev/sdc rw\n2 1 0:61 / {at} rw - 9p C:\\134 rw,aname=drvfs;path=C:\\\n");
            let mounts = parse_mountinfo(&table);
            let home = Path::new("/home/alice");
            let m = mount_point_of(home, &mounts);
            let set = refused_set(home, m.as_deref(), &windows_drives(&mounts), &fs);
            let mut refused = vec![at, &users, &alice, &public];
            if at == "/mnt/c" {
                refused.push("/mnt");
            }
            for p in refused {
                assert_eq!(fs.why(&set, p), Some(Why::Windows), "{p}");
            }
            assert_eq!(fs.why(&set, &project), None);
            assert_eq!(fs.why(&set, "/home/alice"), Some(Why::Home));
        }
    }

    #[test]
    fn spellings_refused_before_touching_the_file_system() {
        let device = |f: &str| {
            format!("`{f}` is a network or device path; vinex mcp reads only files under the root")
        };
        let drive = |f: &str| {
            format!("`{f}` is relative to a drive or to its root; give a path relative to the root, or a full path")
        };
        let stream = |f: &str| format!("`{f}` names an alternate data stream (`:`)");
        for windows in [false, true] {
            let refused = |f: &str| refused_spelling(f, windows);
            assert_eq!(refused("").as_deref(), Some("`file` is empty"));
            assert_eq!(
                refused("-").as_deref(),
                Some("`-` is stdin, which carries the protocol; give a file under the root")
            );
            assert_eq!(
                refused("a\0b.vx").as_deref(),
                Some("`a\0b.vx` contains a NUL character")
            );
            for ok in ["pricing.vx", "sub/../p.vx", "./-", "a-b.vx"] {
                assert_eq!(refused(ok), None, "{ok}");
            }
            if !windows {
                assert_eq!(refused("/abs/p.vx"), None);
            }
            let on_windows = |f: &str, m: String| {
                let expected = windows.then_some(m);
                assert_eq!(refused(f), expected, "{f}, windows: {windows}");
            };
            for f in [
                r"\\server\share\x.vx",
                r"\\.\C:\x.vx",
                r"\\?\C:\x.vx",
                "//server/share/x.vx",
                r"\\?\UNC\s\x.vx",
            ] {
                on_windows(f, device(f));
            }
            // `a:b.vx` is drive A:'s `b.vx`, as Windows reads it.
            for f in ["C:x.vx", "c:", "a:b.vx", r"\x.vx", "/x.vx"] {
                if f == "/x.vx" && !windows {
                    continue;
                }
                on_windows(f, drive(f));
            }
            for f in [
                "ab:c.vx",
                "pricing.vx:s.vx",
                r"C:\a\b.vx:s",
                "C:/a/b.vx:$DATA",
            ] {
                on_windows(f, stream(f));
            }
            for ok in [r"C:\a\b.vx", "C:/a/b.vx", r"sub\p.vx"] {
                assert_eq!(refused(ok), None, "{ok}");
            }
        }
    }

    #[test]
    fn paths_fold_lexically() {
        let f = |p: &str| fold(Path::new(p));
        assert_eq!(f("a/../../b"), Path::new("../b"));
        assert_eq!(f("./a/./b"), Path::new("a/b"));
        assert_eq!(f("/r/x/.."), Path::new("/r"));
        assert_eq!(f("/r/../../x"), Path::new("/x"));
        assert_eq!(f("sub/x/../x/../../p.vx"), Path::new("p.vx"));
    }

    #[test]
    fn a_path_longer_than_realpath_takes_is_resolved_name_by_name() {
        let dir = scratch("long");
        std::fs::create_dir_all(dir.join("sub").join("x")).unwrap();
        std::fs::write(dir.join("sub").join("p.vx"), "x = 1\n").unwrap();
        let root = Root::scratch(&dir);
        // 2,509 bytes: beyond macOS's PATH_MAX (1,024).
        let given = format!("sub/{}p.vx", "x/../".repeat(500));
        let r = request_path(&root, &given).unwrap();
        assert_eq!(r.resolved, dir.join("sub").join("p.vx"));
        assert_eq!(r.display, given);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_opened_elsewhere_is_refused() {
        let dir = scratch("opened");
        std::fs::create_dir_all(dir.join("root")).unwrap();
        std::fs::write(dir.join("root").join("a.vx"), "x = 1\n").unwrap();
        std::fs::write(dir.join("out.vx"), "x = 2\n").unwrap();
        let root = Root::scratch(&dir.join("root"));
        let r = request_path(&root, "a.vx").unwrap();
        r.check_opened(&r.open().unwrap()).unwrap();
        let outside = std::fs::File::open(dir.join("out.vx")).unwrap();
        let want = format!("`a.vx` resolves outside the root `{}`", root.display());
        assert!(
            matches!(r.check_opened(&outside), Err(crate::files::FileError::Path(m)) if m == want)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What changes between the walk and the open: the directory walked
    /// moved and a link to one outside put in its place, then the file
    /// itself replaced by a link out, then by another file.
    #[cfg(unix)]
    #[test]
    fn a_swap_after_the_walk_never_reads_outside() {
        let dir = scratch("swapped");
        let (inside, ext) = (dir.join("root"), dir.join("ext"));
        std::fs::create_dir_all(inside.join("sub")).unwrap();
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(inside.join("sub").join("a.vx"), "x = 1\n").unwrap();
        std::fs::write(ext.join("a.vx"), "x = 999\n").unwrap();
        let root = Root::scratch(&inside);
        let read = |r: &RequestPath| {
            r.open()
                .map(|f| std::io::read_to_string(f).unwrap())
                .map_err(|e| format!("{e:?}"))
        };
        let r = request_path(&root, "sub/a.vx").unwrap();
        std::fs::rename(inside.join("sub"), inside.join("old")).unwrap();
        std::os::unix::fs::symlink(&ext, inside.join("sub")).unwrap();
        // The directory held is the one walked, wherever it went.
        assert_eq!(read(&r), Ok("x = 1\n".to_string()));
        let r = request_path(&root, "old/a.vx").unwrap();
        let held = inside.join("old").join("a.vx");
        std::fs::rename(&held, inside.join("kept.vx")).unwrap();
        std::os::unix::fs::symlink(ext.join("a.vx"), &held).unwrap();
        assert_eq!(read(&r), Err("Changed".to_string()));
        std::fs::remove_file(&held).unwrap();
        std::fs::write(&held, "x = 3\n").unwrap();
        assert_eq!(read(&r), Err("Changed".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A link to a directory outside, on the way: refused before anything
    /// in it is looked at.
    #[cfg(unix)]
    #[test]
    fn a_link_on_the_way_out_is_refused() {
        let dir = scratch("onway");
        let (inside, ext) = (dir.join("root"), dir.join("ext"));
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("a.vx"), "x = 999\n").unwrap();
        std::os::unix::fs::symlink("../ext", inside.join("out")).unwrap();
        let root = Root::scratch(&inside);
        let want = format!("`out/a.vx` resolves outside the root `{}`", root.display());
        let got = request_path(&root, "out/a.vx");
        assert!(
            matches!(&got, Err(PathRefusal::Refused(m)) if *m == want),
            "{got:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Passing through a directory needs search permission only, as for
    /// the CLI: one that can't be listed is walked.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_cant_be_listed_is_walked() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("search");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("a.vx"), "x = 1\n").unwrap();
        let mode = |m| std::fs::set_permissions(dir.join("sub"), PermissionsExt::from_mode(m));
        mode(0o111).unwrap();
        let root = Root::scratch(&dir);
        let read = request_path(&root, "sub/a.vx")
            .map_err(|e| format!("{e:?}"))
            .and_then(|r| r.open().map_err(|e| format!("{e:?}")));
        mode(0o755).unwrap();
        assert!(read.is_ok(), "{read:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paths_are_shown_without_the_verbatim_prefix() {
        assert_eq!(display_path(Path::new(r"\\?\C:\Users\a")), r"C:\Users\a");
        assert_eq!(display_path(Path::new(r"\\?\UNC\srv\sh\p")), r"\\srv\sh\p");
        assert_eq!(display_path(Path::new("/Users/a")), "/Users/a");
    }

    /// A scratch directory for tests that need real ones.
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vinex-root-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(&d).unwrap()
    }

    #[test]
    fn without_a_home_only_filesystem_roots_are_refused_and_the_server_says_so() {
        assert_eq!(home_from(None, || None), None);
        assert_eq!(home_from(Some("".into()), || None), None);
        assert_eq!(
            home_from(Some("".into()), || Some("/os".into())),
            Some("/os".into())
        );
        assert_eq!(
            home_from(Some("/env".into()), || Some("/os".into())),
            Some("/env".into())
        );
        let dir = scratch("nohome");
        let host = Host {
            home: None,
            mount_of: &|_| Err("unused".into()),
            drives: Vec::new(),
            fs: &RealFs,
        };
        let root = open_root_on(Some(&dir), &host).unwrap();
        assert_eq!(root.path(), dir);
        assert_eq!(
            root.notes(),
            ["vinex mcp: no home directory known; not checking the root against it"]
        );
        let top = dir.ancestors().last().unwrap().to_path_buf();
        let refusal = open_root_on(Some(&top), &host).unwrap_err();
        assert_eq!(refusal.code, "path");
        assert!(
            refusal.message.ends_with("not a filesystem root"),
            "{refusal:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_home_that_isnt_a_directory_is_refused_with_a_message() {
        let dir = scratch("badhome");
        let file = dir.join("hosts");
        std::fs::write(&file, "x").unwrap();
        let project = dir.join("p");
        std::fs::create_dir(&project).unwrap();
        for home in [file.clone(), dir.join("nonexistent").join("x")] {
            let host = Host {
                home: Some(home.clone()),
                mount_of: &|_| Err("unused".into()),
                drives: Vec::new(),
                fs: &RealFs,
            };
            let refusal = open_root_on(Some(&project), &host).unwrap_err();
            let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
            assert_eq!(refusal.code, "path");
            assert_eq!(
                refusal.message,
                format!(
                    "cannot check the root against the home directory: {var} is `{}`, not a directory",
                    // The scratch directory is canonical: `\\?\` on Windows,
                    // which messages don't show.
                    display_path(&home)
                )
            );
            assert_eq!(
                refusal.hint.as_deref(),
                Some(format!("set {var} to an existing directory: your home directory, or any directory for a user without one").as_str())
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
