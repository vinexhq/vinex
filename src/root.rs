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

/// The identity of the file or directory at `path` (symlinks followed).
#[cfg(windows)]
pub fn file_id(path: &Path) -> std::io::Result<FileId> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO,
    };
    // No access is asked for, only the attributes; a directory needs
    // backup semantics to be opened at all.
    let f = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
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
#[derive(Debug)]
pub struct Root {
    path: PathBuf,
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

/// A request's `file`, resolved inside the root (SPEC §15.5).
#[derive(Clone, Debug)]
pub struct RequestPath {
    /// The file, every symlink and `..` resolved.
    pub resolved: PathBuf,
    /// The path as given, as reports name it.
    pub display: String,
}

/// Why a request's `file` isn't read: a `path` error.
#[derive(Debug)]
pub enum PathRefusal {
    /// Refused, with this message (SPEC §15.5).
    Refused(String),
    /// Inside the root, but it can't be read: the OS's reason.
    Unreadable(std::io::Error),
}

/// Resolves a request's `file` under `root` (SPEC §15.5): joined to the
/// root when relative, resolved fully, and inside the root by identity.
pub fn request_path(root: &Root, given: &str) -> Result<RequestPath, PathRefusal> {
    let joined = root.path.join(given);
    let outside = || {
        PathRefusal::Refused(format!(
            "`{given}` is outside the root `{}`",
            root.display()
        ))
    };
    let resolved = std::fs::canonicalize(&joined).map_err(|_| outside())?;
    if !inside(root, &resolved) {
        return Err(outside());
    }
    Ok(RequestPath {
        resolved,
        display: given.to_string(),
    })
}

/// Whether `resolved` (a canonical path) is in the root: one of its
/// ancestors has the root's identity.
fn inside(root: &Root, resolved: &Path) -> bool {
    resolved
        .ancestors()
        .skip(1)
        .any(|a| file_id(a).is_ok_and(|id| id == root.id))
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
        None => Ok(Root { path, id, notes }),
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
