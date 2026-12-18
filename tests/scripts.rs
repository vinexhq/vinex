//! The repository's shell scripts, run as CI runs them (`sh`, Unix only).
#![cfg(unix)]

mod common;

use std::path::Path;
use std::process::Command;

/// M4 case 25: `install-check.sh --self-test` sees the script report a
/// pending target that installs and a target that fails to install.
#[test]
fn install_check_self_test_inverts_pending() {
    let out = Command::new("sh")
        .args(["scripts/install-check.sh", "--self-test"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        // An exported CDPATH makes `cd` print the directory it found.
        .env("CDPATH", ".")
        .output()
        .expect("sh runs");
    assert!(
        out.status.success(),
        "exit {:?}\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `sh scripts/archive-check.sh <archive> <target> <expected>...`: its exit
/// code, stdout and stderr.
fn archive_check(archive: &Path, target: &str, expected: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new("sh")
        .arg("scripts/archive-check.sh")
        .arg(archive)
        .arg(target)
        .args(expected)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .output()
        .expect("sh runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// A fresh scratch directory for one test.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `<dir>/vinex-t.tar.gz` holding `<dir>/vinex-t/`, which `fill` populates.
fn tar_fixture(dir: &Path, fill: impl FnOnce(&Path)) -> std::path::PathBuf {
    let top = dir.join("vinex-t");
    std::fs::create_dir_all(&top).unwrap();
    fill(&top);
    let archive = dir.join("vinex-t.tar.gz");
    let tar = Command::new("tar")
        .arg("czf")
        .arg(&archive)
        .arg("-C")
        .arg(dir)
        .arg("vinex-t")
        // macOS's tar would add AppleDouble (`._*`) entries for extended attributes.
        .env("COPYFILE_DISABLE", "1")
        .status()
        .expect("tar runs");
    assert!(tar.success());
    archive
}

/// M4 case 18: `archive-check.sh` lists a release archive and names each
/// file that is missing from it or unexpected in it.
#[test]
fn archive_check_reports_missing_and_unexpected_files() {
    let dir = scratch("archive-check");
    let archive = tar_fixture(&dir, |top| {
        for name in ["vinex", "README.md", "extra.txt"] {
            std::fs::write(top.join(name), name).unwrap();
        }
    });

    let (code, out, err) = archive_check(&archive, "t", &["LICENSE-MIT", "README.md", "vinex"]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out, "missing vinex-t/LICENSE-MIT\nunexpected vinex-t/extra.txt\n",
        "stderr:\n{err}"
    );

    let (code, out, err) = archive_check(&archive, "t", &["README.md", "extra.txt", "vinex"]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        !out.contains("missing") && !out.contains("unexpected"),
        "{out}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// M4 review N2: the expected names are not enough; each is a non-empty
/// regular file, and the archive holds no other directory.
#[test]
fn archive_check_rejects_empty_and_non_regular_files_and_extra_directories() {
    let dir = scratch("archive-check-kinds");
    let archive = tar_fixture(&dir, |top| {
        std::fs::write(top.join("vinex"), "binary").unwrap();
        std::fs::write(top.join("THIRD-PARTY-NOTICES.txt"), "").unwrap();
    });
    let (code, out, err) = archive_check(&archive, "t", &["THIRD-PARTY-NOTICES.txt", "vinex"]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out, "empty vinex-t/THIRD-PARTY-NOTICES.txt\n",
        "stderr:\n{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    let dir = scratch("archive-check-symlink");
    let archive = tar_fixture(&dir, |top| {
        std::fs::write(top.join("README.md"), "readme").unwrap();
        std::os::unix::fs::symlink("README.md", top.join("vinex")).unwrap();
    });
    let (code, out, err) = archive_check(&archive, "t", &["README.md", "vinex"]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "not a regular file vinex-t/vinex\n", "stderr:\n{err}");
    let _ = std::fs::remove_dir_all(&dir);

    let dir = scratch("archive-check-directory");
    let archive = tar_fixture(&dir, |top| {
        std::fs::write(top.join("vinex"), "binary").unwrap();
        std::fs::create_dir(top.join("docs")).unwrap();
    });
    let (code, out, err) = archive_check(&archive, "t", &["vinex"]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out, "unexpected directory vinex-t/docs/\n",
        "stderr:\n{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// M4 review N2: a `.zip` (the Windows archives) holds its files at its
/// root, and is checked the same way.
#[test]
fn archive_check_reads_a_zip() {
    let dir = scratch("archive-check-zip");
    for name in ["vinex.exe", "README.md", "extra.txt"] {
        std::fs::write(dir.join(name), name).unwrap();
    }
    let archive = dir.join("vinex-t.zip");
    let zip = Command::new("zip")
        .arg("-q")
        .arg(&archive)
        .args(["vinex.exe", "README.md", "extra.txt"])
        .current_dir(&dir)
        .status()
        .expect("zip runs");
    assert!(zip.success());

    let (code, out, err) = archive_check(&archive, "t", &["LICENSE-MIT", "README.md", "vinex.exe"]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out, "missing LICENSE-MIT\nunexpected extra.txt\n",
        "stderr:\n{err}"
    );

    let (code, out, err) = archive_check(&archive, "t", &["README.md", "extra.txt", "vinex.exe"]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// M4 review S1: `notices-check.sh` names each crate whose source path is in
/// a binary and that THIRD-PARTY-NOTICES.txt doesn't list.
#[test]
fn notices_check_reports_crates_the_notices_omit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("vinex-notices-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Source paths as panic locations leave them: Unix and Windows separators.
    let binary = dir.join("vinex");
    std::fs::write(
        &binary,
        b"\x7fELF\0\0/cargo/registry/25cd/hashbrown-0.17.1/src/raw.rs\0capacity\
          \0C:\\r\\index\\serde_json-1.0.157\\src\\de.rs\0\xff\0",
    )
    .unwrap();
    let check = |notices: &str| {
        let path = dir.join("THIRD-PARTY-NOTICES.txt");
        std::fs::write(&path, notices).unwrap();
        let out = Command::new("sh")
            .arg("scripts/notices-check.sh")
            .arg(&binary)
            .arg(&path)
            .current_dir(root)
            .output()
            .expect("sh runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };

    // `hashbrown 0.17.10` is not `hashbrown 0.17.1`.
    let (code, out, err) = check("Used by:\n  - hashbrown 0.17.10\n  - serde_json 1.0.157\n");
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out, "not in the notices: hashbrown 0.17.1\n",
        "stderr:\n{err}"
    );

    let (code, out, err) =
        check("  - hashbrown 0.17.1 (Linux, macOS)\nUsed by:\n  - serde_json 1.0.157\n");
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// A git repository in a scratch directory for the DCO check (M4 case 21),
/// isolated from the user's and the system's git configuration.
struct Repo {
    dir: std::path::PathBuf,
}

/// `(name, email)` of an author or a committer.
type Ident<'a> = (&'a str, &'a str);

const ALICE: Ident = ("Alice Example", "alice@example.com");

/// `program` with no inherited `GIT_*` variable (`git rebase --exec` exports
/// `GIT_DIR` in a linked worktree, and hooks more) and without the user's or
/// the system's git configuration.
fn isolated(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    command
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    command
}

impl Repo {
    /// A repository whose first commit, signed off by Alice, is the base.
    fn new(name: &str) -> Repo {
        let repo = Repo {
            dir: scratch(&format!("dco-{name}")),
        };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.commit(
            ALICE,
            ALICE,
            "base\n\nSigned-off-by: Alice Example <alice@example.com>",
        );
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let out = isolated("git")
            .args(args)
            .current_dir(&self.dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// Commits `message` (no files changed); returns the commit's SHA.
    fn commit(&self, author: Ident, committer: Ident, message: &str) -> String {
        let out = isolated("git")
            .args(["commit", "-q", "--allow-empty", "-m", message])
            .current_dir(&self.dir)
            .env("GIT_AUTHOR_NAME", author.0)
            .env("GIT_AUTHOR_EMAIL", author.1)
            .env("GIT_COMMITTER_NAME", committer.0)
            .env("GIT_COMMITTER_EMAIL", committer.1)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        self.git(&["rev-parse", "HEAD"])
    }

    /// `sh scripts/dco-check.sh <args>...` run in this repository: its exit
    /// code, stdout and stderr.
    fn dco_check(&self, args: &[&str]) -> (Option<i32>, String, String) {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/dco-check.sh");
        let out = isolated("sh")
            .arg(script)
            .args(args)
            .current_dir(&self.dir)
            .output()
            .expect("sh runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// M4 case 21: a commit signed off by its author passes.
#[test]
fn dco_check_passes_a_signed_off_commit() {
    let repo = Repo::new("signed");
    let base = repo.git(&["rev-parse", "HEAD"]);
    let head = repo.commit(
        ALICE,
        ALICE,
        "feat: one\n\nSigned-off-by: Alice Example <alice@example.com>",
    );
    let (code, out, err) = repo.dco_check(&[&base, &head]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "dco: 1 commit(s) signed off\n", "stderr:\n{err}");
}

/// M4 case 21: a commit without a sign-off fails, named by its short SHA.
#[test]
fn dco_check_names_a_commit_without_a_sign_off() {
    let repo = Repo::new("unsigned");
    let base = repo.git(&["rev-parse", "HEAD"]);
    let head = repo.commit(ALICE, ALICE, "feat: one\n\nNo trailer here.");
    let short = repo.git(&["rev-parse", "--short", &head]);
    let (code, out, err) = repo.dco_check(&[&base, &head]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out,
        format!("{short} missing Signed-off-by\n"),
        "stderr:\n{err}"
    );
}

/// M4 case 21: a sign-off by someone other than the author fails, whether
/// the name or the email differs.
#[test]
fn dco_check_rejects_a_sign_off_that_does_not_match_the_author() {
    for (name, trailer) in [
        (
            "other-name",
            "Signed-off-by: Bob Example <alice@example.com>",
        ),
        (
            "other-email",
            "Signed-off-by: Alice Example <bob@example.com>",
        ),
    ] {
        let repo = Repo::new(name);
        let base = repo.git(&["rev-parse", "HEAD"]);
        let head = repo.commit(ALICE, ALICE, &format!("feat: one\n\n{trailer}"));
        let short = repo.git(&["rev-parse", "--short", &head]);
        let (code, out, err) = repo.dco_check(&[&base, &head]);
        assert_eq!(code, Some(1), "{name}: stdout:\n{out}\nstderr:\n{err}");
        assert_eq!(
            out,
            format!(
                "{short} Signed-off-by does not match the author (Alice Example <alice@example.com>)\n"
            ),
            "{name}: stderr:\n{err}"
        );
    }
}

/// M4 case 21: emails compare case-insensitively and names after trimming
/// and collapsing runs of spaces; a name's case still counts.
#[test]
fn dco_check_compares_emails_without_case_and_names_without_extra_spaces() {
    for (name, trailer, expected) in [
        (
            "email-case",
            "Signed-off-by: Alice Example <Alice@EXAMPLE.com>",
            Some(0),
        ),
        (
            "spaces",
            "Signed-off-by:   Alice   Example  <alice@example.com>  ",
            Some(0),
        ),
        (
            "name-case",
            "Signed-off-by: alice example <alice@example.com>",
            Some(1),
        ),
    ] {
        let repo = Repo::new(name);
        let base = repo.git(&["rev-parse", "HEAD"]);
        let head = repo.commit(ALICE, ALICE, &format!("feat: one\n\n{trailer}"));
        let (code, out, err) = repo.dco_check(&[&base, &head]);
        assert_eq!(code, expected, "{name}: stdout:\n{out}\nstderr:\n{err}");
    }
}

/// M4 case 21: of several sign-offs, the author's one is enough.
#[test]
fn dco_check_passes_when_one_of_two_sign_offs_is_the_author() {
    let repo = Repo::new("two-trailers");
    let base = repo.git(&["rev-parse", "HEAD"]);
    let head = repo.commit(
        ALICE,
        ALICE,
        "feat: one\n\nSigned-off-by: Bob Example <bob@example.com>\n\
         Signed-off-by: Alice Example <alice@example.com>",
    );
    let (code, out, err) = repo.dco_check(&[&base, &head]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "dco: 1 commit(s) signed off\n", "stderr:\n{err}");
}

/// M4 case 21: merge commits are skipped; the signed commits on both sides
/// are checked.
#[test]
fn dco_check_skips_merge_commits() {
    let repo = Repo::new("merge");
    let base = repo.git(&["rev-parse", "HEAD"]);
    let signed = "\n\nSigned-off-by: Alice Example <alice@example.com>";
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.commit(ALICE, ALICE, &format!("feat: side{signed}"));
    repo.git(&["checkout", "-q", "main"]);
    repo.commit(ALICE, ALICE, &format!("feat: main{signed}"));
    repo.git(&[
        "-c",
        "user.name=Alice Example",
        "-c",
        "user.email=alice@example.com",
        "merge",
        "-q",
        "--no-ff",
        "-m",
        "Merge branch side",
        "side",
    ]);
    let head = repo.commit(ALICE, ALICE, &format!("feat: after{signed}"));
    let (code, out, err) = repo.dco_check(&[&base, &head]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "dco: 3 commit(s) signed off\n", "stderr:\n{err}");
}

/// M4 case 21: a commit made in GitHub's web UI (committer `GitHub
/// <noreply@github.com>`) passes when its author signed off; only the
/// author counts.
#[test]
fn dco_check_checks_the_author_not_the_committer() {
    let github: Ident = ("GitHub", "noreply@github.com");
    let repo = Repo::new("web-ui");
    let base = repo.git(&["rev-parse", "HEAD"]);
    let head = repo.commit(
        ALICE,
        github,
        "feat: edit in the browser\n\nSigned-off-by: Alice Example <alice@example.com>",
    );
    let (code, out, err) = repo.dco_check(&[&base, &head]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "dco: 1 commit(s) signed off\n", "stderr:\n{err}");

    let head = repo.commit(
        ALICE,
        github,
        "feat: committer only\n\nSigned-off-by: GitHub <noreply@github.com>",
    );
    let short = repo.git(&["rev-parse", "--short", &head]);
    let (code, out, err) = repo.dco_check(&[&base, &head]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out,
        format!(
            "{short} Signed-off-by does not match the author (Alice Example <alice@example.com>)\n"
        ),
        "stderr:\n{err}"
    );
}

/// M4 case 21: a missing or empty argument, or a range git can't resolve, is
/// a usage error (exit 2), not a pass. (`..` alone would mean `HEAD..HEAD`:
/// no commits, a vacuous pass.)
#[test]
fn dco_check_exits_2_on_a_missing_argument_or_a_bad_range() {
    let repo = Repo::new("usage");
    let head = repo.git(&["rev-parse", "HEAD"]);
    for args in [&[][..], &[head.as_str()][..], &["", ""][..]] {
        let (code, out, err) = repo.dco_check(args);
        assert_eq!(code, Some(2), "{args:?}: stdout:\n{out}\nstderr:\n{err}");
        assert_eq!(err, "usage: dco-check.sh <base> <head>\n", "{args:?}");
        assert_eq!(out, "", "{args:?}");
    }
    let (code, out, err) = repo.dco_check(&["no-such-base", &head]);
    assert_eq!(code, Some(2), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "", "stderr:\n{err}");
    assert!(err.contains("no-such-base"), "{err}");
}

/// M4 phase 5 review N1: a commit whose author has no email fails, even
/// when a sign-off repeats the empty email: `<>` names no one.
#[test]
fn dco_check_rejects_an_author_without_an_email() {
    let repo = Repo::new("no-email");
    let base = repo.git(&["rev-parse", "HEAD"]);
    let head = repo.commit(
        ("Alice Example", ""),
        ALICE,
        "feat: one\n\nSigned-off-by: Alice Example <>",
    );
    let short = repo.git(&["rev-parse", "--short", &head]);
    let (code, out, err) = repo.dco_check(&[&base, &head]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out,
        format!("{short} author has no email\n"),
        "stderr:\n{err}"
    );
}

/// M4 phase 5 review N3: the user's log configuration doesn't leak into
/// what the check reads. With `log.showSignature`, `git log` would print a
/// signed commit's verification text into the author and the trailers.
#[test]
fn dco_check_ignores_log_show_signature() {
    let repo = Repo::new("show-signature");
    let key = repo.dir.join("signing-key");
    let keygen = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", ""])
        .arg("-f")
        .arg(&key)
        .status()
        .expect("ssh-keygen runs");
    assert!(keygen.success());
    let base = repo.git(&["rev-parse", "HEAD"]);
    let key = key.to_str().unwrap();
    repo.git(&[
        "-c",
        "user.name=Alice Example",
        "-c",
        "user.email=alice@example.com",
        "-c",
        "gpg.format=ssh",
        "-c",
        &format!("user.signingkey={key}"),
        "commit",
        "-q",
        "-S",
        "--allow-empty",
        "-m",
        "feat: signed\n\nSigned-off-by: Alice Example <alice@example.com>",
    ]);
    let head = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["config", "log.showSignature", "true"]);
    let (code, out, err) = repo.dco_check(&[&base, &head]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "dco: 1 commit(s) signed off\n", "stderr:\n{err}");
}

/// In a linked worktree, `git rebase --exec` (the per-commit gate) exports
/// `GIT_DIR`. The DCO fixtures must ignore it: otherwise their `git init`
/// re-initialises the repository it names, setting `core.bare` in its shared
/// config, and their commits land in it.
#[test]
fn dco_fixtures_ignore_an_inherited_git_dir() {
    let decoy = scratch("dco-decoy");
    let git = |dir: &Path, args: &[&str]| {
        let out = isolated("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    std::fs::create_dir(decoy.join("main")).unwrap();
    git(&decoy.join("main"), &["init", "-q"]);
    git(
        &decoy.join("main"),
        &[
            "-c",
            "user.name=D",
            "-c",
            "user.email=d@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "decoy",
        ],
    );
    git(&decoy.join("main"), &["worktree", "add", "-q", "../wt"]);
    let config = decoy.join("main/.git/config");
    let config_before = std::fs::read_to_string(&config).unwrap();
    let commits_before = git(&decoy.join("main"), &["rev-list", "--all", "--reflog"]);

    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "dco_check_passes_a_signed_off_commit"])
        .env("GIT_DIR", decoy.join("main/.git/worktrees/wt"))
        .output()
        .expect("the test binary runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "stdout:\n{stdout}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(&config).unwrap(), config_before);
    assert_eq!(
        git(&decoy.join("main"), &["rev-list", "--all", "--reflog"]),
        commits_before
    );
    let _ = std::fs::remove_dir_all(&decoy);
}

/// A fixture for `release-check.sh` (M4 case 22): a changelog and a bare
/// repository standing in for the remote, in a scratch directory.
struct ReleaseFixture {
    dir: std::path::PathBuf,
}

const ALPHA: &str = "0.1.0-alpha.1";

impl ReleaseFixture {
    /// A changelog with `changelog`'s text and an empty bare remote.
    fn new(name: &str, changelog: &str) -> ReleaseFixture {
        let fixture = ReleaseFixture {
            dir: scratch(&format!("release-check-{name}")),
        };
        std::fs::write(fixture.dir.join("CHANGELOG.md"), changelog).unwrap();
        let out = isolated("git")
            .args(["init", "-q", "--bare", "remote.git"])
            .current_dir(&fixture.dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        fixture
    }

    /// `sh scripts/release-check.sh` with `--ref <git_ref> --version <ALPHA>`,
    /// this fixture's changelog and remote: its exit code, stdout and stderr.
    fn check(&self, git_ref: &str) -> (Option<i32>, String, String) {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/release-check.sh");
        let out = isolated("sh")
            .arg(script)
            .args(["--ref", git_ref, "--version", ALPHA, "--changelog"])
            .arg(self.dir.join("CHANGELOG.md"))
            .arg("--remote")
            .arg(self.dir.join("remote.git"))
            .current_dir(&self.dir)
            .output()
            .expect("sh runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

impl Drop for ReleaseFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A changelog with an `[Unreleased]` section and the alpha's.
const RELEASED_CHANGELOG: &str = "# Changelog\n\n## [Unreleased]\n\n\
    ## [0.1.0-alpha.1] - 2026-12-12\n\n### Added\n\n- Everything.\n";

/// M4 case 22: on main, with the version's changelog section and no tag on
/// the remote, the release may go ahead.
#[test]
fn release_check_passes_on_main_with_a_section_and_no_tag() {
    let fixture = ReleaseFixture::new("ok", RELEASED_CHANGELOG);
    let (code, out, err) = fixture.check("refs/heads/main");
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "release-check: ok v0.1.0-alpha.1\n", "stderr:\n{err}");
}

/// M4 case 22: a version without its changelog section is refused. An
/// `[Unreleased]` section, or a longer version's, doesn't count.
#[test]
fn release_check_refuses_a_version_without_a_changelog_section() {
    let fixture = ReleaseFixture::new(
        "no-section",
        "# Changelog\n\n## [Unreleased]\n\n## [0.1.0-alpha.10] - 2026-12-12\n\n\
         Mentions [0.1.0-alpha.1] in passing.\n",
    );
    let (code, out, err) = fixture.check("refs/heads/main");
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "", "stderr:\n{err}");
    assert_eq!(
        err,
        "release-check: no CHANGELOG section for 0.1.0-alpha.1\n"
    );
}

/// M4 case 22: a version whose tag the remote already has is refused (a
/// version is never released twice).
#[test]
fn release_check_refuses_a_version_whose_tag_exists() {
    let fixture = ReleaseFixture::new("tag-exists", RELEASED_CHANGELOG);
    let work = fixture.dir.join("work");
    for args in [
        &["init", "-q", "-b", "main", "work"][..],
        &[
            "-C",
            "work",
            "-c",
            "user.name=Alice Example",
            "-c",
            "user.email=alice@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "base",
        ][..],
        &["-C", "work", "tag", "v0.1.0-alpha.1"][..],
        &[
            "-C",
            "work",
            "push",
            "-q",
            "../remote.git",
            "refs/tags/v0.1.0-alpha.1",
        ][..],
    ] {
        let out = isolated("git")
            .args(args)
            .current_dir(&fixture.dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(work.is_dir());
    let (code, out, err) = fixture.check("refs/heads/main");
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "", "stderr:\n{err}");
    assert_eq!(err, "release-check: tag v0.1.0-alpha.1 already exists\n");
}

/// M4 case 22: a release runs on main only: a branch, or a tag, is refused.
#[test]
fn release_check_refuses_a_ref_other_than_main() {
    let fixture = ReleaseFixture::new("wrong-ref", RELEASED_CHANGELOG);
    for git_ref in [
        "refs/heads/feature",
        "refs/heads/main-2",
        "refs/tags/v0.1.0-alpha.1",
    ] {
        let (code, out, err) = fixture.check(git_ref);
        assert_eq!(code, Some(1), "{git_ref}: stdout:\n{out}\nstderr:\n{err}");
        assert_eq!(out, "", "{git_ref}: stderr:\n{err}");
        assert_eq!(
            err, "release-check: releases run on main only\n",
            "{git_ref}"
        );
    }
}

/// A remote that can't be read is an error (exit 2), never "no tag".
#[test]
fn release_check_exits_2_when_the_remote_cannot_be_read() {
    let fixture = ReleaseFixture::new("no-remote", RELEASED_CHANGELOG);
    std::fs::remove_dir_all(fixture.dir.join("remote.git")).unwrap();
    let (code, out, err) = fixture.check("refs/heads/main");
    assert_eq!(code, Some(2), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "", "stderr:\n{err}");
    assert!(
        err.ends_with(&format!(
            "release-check: cannot read the tags of {}\n",
            fixture.dir.join("remote.git").display()
        )),
        "{err}"
    );
}

/// The 26 files of a release (design §1.3; the npm tarballs, M5 §1.5; the
/// Homebrew formula, M5 D10).
const RELEASE_FILES: [&str; 26] = [
    "dist-manifest.json",
    "sha256.sum",
    "source.tar.gz",
    "source.tar.gz.sha256",
    "vinex-installer.ps1",
    "vinex-installer.sh",
    "vinex-aarch64-apple-darwin.tar.gz",
    "vinex-aarch64-apple-darwin.tar.gz.sha256",
    "vinex-x86_64-apple-darwin.tar.gz",
    "vinex-x86_64-apple-darwin.tar.gz.sha256",
    "vinex-aarch64-unknown-linux-musl.tar.gz",
    "vinex-aarch64-unknown-linux-musl.tar.gz.sha256",
    "vinex-x86_64-unknown-linux-musl.tar.gz",
    "vinex-x86_64-unknown-linux-musl.tar.gz.sha256",
    "vinex-aarch64-pc-windows-msvc.zip",
    "vinex-aarch64-pc-windows-msvc.zip.sha256",
    "vinex-x86_64-pc-windows-msvc.zip",
    "vinex-x86_64-pc-windows-msvc.zip.sha256",
    "npm-vinex.tgz",
    "npm-vinex-darwin-arm64.tgz",
    "npm-vinex-darwin-x64.tgz",
    "npm-vinex-linux-x64.tgz",
    "npm-vinex-linux-arm64.tgz",
    "npm-vinex-win32-x64.tgz",
    "npm-vinex-win32-arm64.tgz",
    "vinex.rb",
];

/// A stand-in for `gh`, first on `PATH` in the draft-release tests: it logs
/// each call's arguments to `$GH_STUB_LOG`, one line per call, and plays
/// GitHub. `release create` keeps the files it is given in `$GH_STUB_STORE`
/// (and the notes in `$GH_STUB_STORE.notes`); `release download` returns
/// them. Variables make it misbehave: `GH_STUB_EXISTS` (the release
/// exists), `GH_STUB_VIEW_ERROR` (GitHub can't be asked),
/// `GH_STUB_CORRUPT=<file>` (that file comes back altered),
/// `GH_STUB_EXTRA=<file>` (the draft has that asset too),
/// `GH_STUB_ATTEST_FAIL=<file>` (its attestation doesn't verify).
const GH_STUB: &str = r#"#!/bin/sh
printf '%s\n' "$*" >>"$GH_STUB_LOG"
store=$GH_STUB_STORE
case "$1 $2" in
"release view")
    case " $* " in
    *" --json "*)
        echo "https://github.com/vinexhq/vinex/releases/tag/untagged-0123456789abcdef"
        exit 0
        ;;
    esac
    if [ -n "${GH_STUB_EXISTS:-}" ]; then
        echo "title:	0.1.0-alpha.1 - 2026-12-12"
        exit 0
    fi
    if [ -n "${GH_STUB_VIEW_ERROR:-}" ]; then
        echo "HTTP 502: Bad Gateway (https://api.github.com/repos/vinexhq/vinex/releases)" >&2
        exit 1
    fi
    echo "release not found" >&2
    exit 1
    ;;
"release create")
    shift 2
    mkdir -p "$store"
    while [ $# -gt 0 ]; do
        case "$1" in
        --notes-file) cp "$2" "$store.notes"; shift 2 ;;
        --target | --title | --repo) shift 2 ;;
        --*) shift ;;
        *) if [ -f "$1" ]; then cp "$1" "$store/"; fi; shift ;;
        esac
    done
    ;;
"release download")
    dir=""
    while [ $# -gt 0 ]; do
        if [ "$1" = --dir ]; then dir=$2; fi
        shift
    done
    mkdir -p "$dir"
    cp "$store"/* "$dir/"
    if [ -n "${GH_STUB_CORRUPT:-}" ]; then printf x >>"$dir/$GH_STUB_CORRUPT"; fi
    if [ -n "${GH_STUB_EXTRA:-}" ]; then echo extra >"$dir/$GH_STUB_EXTRA"; fi
    ;;
"attestation verify")
    if [ "$(basename "$3")" = "${GH_STUB_ATTEST_FAIL:-}" ]; then
        echo "Error: verifying with issuer \"sigstore.dev\"" >&2
        exit 1
    fi
    ;;
*)
    echo "gh stub: unexpected call: $*" >&2
    exit 3
    ;;
esac
"#;

/// A draft-release test's scratch directory: `dist/` (the run's 26 files,
/// each holding its own name, a manifest and a `vinex.rb` that agrees with
/// `sha256.sum`), `bin/gh` (the stub), its log,
/// its store and the run summary.
struct DraftFixture {
    dir: std::path::PathBuf,
}

/// The manifest's release notes in the fixtures.
const NOTES: &str =
    "## [0.1.0-alpha.1] - 2026-12-12\n\nThe first alpha.\n\n## Install vinex 0.1.0-alpha.1\n";

impl DraftFixture {
    /// A fixture whose manifest says `prerelease`.
    fn new(name: &str, prerelease: bool) -> DraftFixture {
        let fixture = DraftFixture {
            dir: scratch(&format!("draft-release-{name}")),
        };
        let dist = fixture.dist();
        std::fs::create_dir(&dist).unwrap();
        for file in RELEASE_FILES {
            std::fs::write(dist.join(file), file).unwrap();
        }
        for asset in NPM_ASSETS {
            fixture.write_npm_tarball(asset, &npm_package(asset), ALPHA);
        }
        // The checksums as dist 0.34 writes them: `<digest> *<name>` lines,
        // each file ending in an empty line.
        let mut sums = String::new();
        for file in RELEASE_FILES {
            if let Some(archive) = file.strip_suffix(".sha256") {
                let line = format!("{} *{archive}\n", sha256(&dist.join(archive)));
                std::fs::write(dist.join(file), format!("{line}\n")).unwrap();
                sums.push_str(&line);
            }
        }
        std::fs::write(dist.join("sha256.sum"), format!("{sums}\n")).unwrap();
        fixture.write_formula(ALPHA);
        let manifest = serde_json::json!({
            "announcement_tag": "v0.1.0-alpha.1",
            "announcement_title": "0.1.0-alpha.1 - 2026-12-12",
            "announcement_is_prerelease": prerelease,
            "announcement_github_body": NOTES,
            "releases": [{ "app_name": "vinex", "app_version": "0.1.0-alpha.1" }],
        });
        std::fs::write(dist.join("dist-manifest.json"), manifest.to_string()).unwrap();
        let bin = fixture.dir.join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::fs::write(bin.join("gh"), GH_STUB).unwrap();
        let chmod = Command::new("chmod")
            .arg("+x")
            .arg(bin.join("gh"))
            .status()
            .expect("chmod runs");
        assert!(chmod.success());
        std::fs::write(fixture.dir.join("gh.log"), "").unwrap();
        fixture
    }

    fn dist(&self) -> std::path::PathBuf {
        self.dir.join("dist")
    }

    /// `dist/<asset>`: an npm tarball whose `package/package.json` names
    /// `name` at `version`.
    fn write_npm_tarball(&self, asset: &str, name: &str, version: &str) {
        let staging = self.dir.join("npm-staging");
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(staging.join("package")).unwrap();
        let manifest = serde_json::json!({ "name": name, "version": version });
        std::fs::write(
            staging.join("package/package.json"),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();
        let tar = Command::new("tar")
            .arg("czf")
            .arg(self.dist().join(asset))
            .arg("-C")
            .arg(&staging)
            .arg("package")
            .status()
            .expect("tar runs");
        assert!(tar.success());
        std::fs::remove_dir_all(&staging).unwrap();
    }

    /// `dist/vinex.rb`, written by `homebrew-formula.sh` from `dist/sha256.sum`
    /// with the GitHub release of `version` as its base.
    fn write_formula(&self, version: &str) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let out = Command::new("sh")
            .arg(root.join("scripts/homebrew-formula.sh"))
            .arg(version)
            .arg(self.dist().join("sha256.sum"))
            .output()
            .expect("sh runs");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::write(self.dist().join("vinex.rb"), out.stdout).unwrap();
    }

    /// `sh scripts/draft-release.sh` on this fixture.
    fn run(&self, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
        let summary = self.dir.join("summary.md");
        let summary = summary.to_str().unwrap();
        self.script("draft-release.sh", &["--summary", summary], env)
    }

    /// `sh scripts/verify-assets.sh` on this fixture's `dist/`, as
    /// publish.yml runs it on a published release's assets.
    fn verify(&self, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
        self.script("verify-assets.sh", &["--version", "0.1.0-alpha.1"], env)
    }

    /// `sh scripts/<script> --dir <dist> --sha <RELEASE_SHA> --repo
    /// vinexhq/vinex <args>`, the stub first on `PATH` and `env` set: its
    /// exit code, stdout and stderr.
    fn script(
        &self,
        script: &str,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> (Option<i32>, String, String) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut command = Command::new("sh");
        command
            .arg(root.join("scripts").join(script))
            .arg("--dir")
            .arg(self.dist())
            .args(["--sha", RELEASE_SHA])
            .args(["--repo", "vinexhq/vinex"])
            .args(args)
            .current_dir(&self.dir)
            .env("PATH", path)
            .env("GH_STUB_LOG", self.dir.join("gh.log"))
            .env("GH_STUB_STORE", self.dir.join("store"));
        for (name, value) in env {
            command.env(name, value);
        }
        let out = command.output().expect("sh runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// The stub's calls, one line each.
    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("gh.log"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// What the script appended to the run summary.
    fn summary(&self) -> String {
        std::fs::read_to_string(self.dir.join("summary.md")).unwrap_or_default()
    }
}

impl Drop for DraftFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The SHA-256 of a file, by `shasum`.
fn sha256(file: &Path) -> String {
    let out = Command::new("shasum")
        .args(["-a", "256"])
        .arg(file)
        .output()
        .expect("shasum runs");
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned()
}

/// The commit the fixtures' release was built from.
const RELEASE_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

/// The flags of every `gh attestation verify` (M4 case 27): made by
/// release.yml, run on main, from the release's commit.
const ATTESTATION_FLAGS: &str = "--repo vinexhq/vinex \
    --signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main \
    --source-digest 0123456789abcdef0123456789abcdef01234567";

/// draft-release: the draft is created from the run's 26 files, downloaded
/// back and verified, in that order; the summary has its URL and the 26
/// digests.
#[test]
fn draft_release_creates_checks_and_summarises_the_draft() {
    let fixture = DraftFixture::new("ok", true);
    let (code, out, err) = fixture.run(&[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");

    let calls = fixture.calls();
    let n = RELEASE_FILES.len();
    assert_eq!(calls.len(), n + 4, "{calls:#?}");
    assert_eq!(calls[0], "release view v0.1.0-alpha.1 --repo vinexhq/vinex");
    let create = &calls[1];
    assert!(
        create.starts_with(
            "release create v0.1.0-alpha.1 --repo vinexhq/vinex --draft --prerelease \
             --target 0123456789abcdef0123456789abcdef01234567 \
             --title 0.1.0-alpha.1 - 2026-12-12 --notes-file "
        ),
        "{create}"
    );
    // The scratch paths hold no space.
    for file in RELEASE_FILES {
        let path = fixture.dist().join(file).display().to_string();
        assert_eq!(
            create.split(' ').filter(|arg| *arg == path).count(),
            1,
            "{file} in {create}"
        );
    }
    assert!(
        calls[2].starts_with("release download v0.1.0-alpha.1 --repo vinexhq/vinex --dir "),
        "{}",
        calls[2]
    );
    let mut expected: Vec<String> = RELEASE_FILES.iter().map(|f| f.to_string()).collect();
    expected.sort();
    assert_eq!(attested(&calls[3..3 + n]), expected);
    assert_eq!(
        calls[3 + n],
        "release view v0.1.0-alpha.1 --repo vinexhq/vinex --json url --jq .url"
    );

    let notes = std::fs::read_to_string(fixture.dir.join("store.notes")).unwrap();
    assert_eq!(notes, NOTES);

    let summary = fixture.summary();
    assert!(
        summary.contains("https://github.com/vinexhq/vinex/releases/tag/untagged-0123456789abcdef"),
        "{summary}"
    );
    for file in RELEASE_FILES {
        let line = format!("{}  {file}", sha256(&fixture.dist().join(file)));
        assert_eq!(
            summary.lines().filter(|l| *l == line).count(),
            1,
            "{line} in:\n{summary}"
        );
    }
}

/// draft-release: the run's directory must hold exactly the 26 files; a
/// missing or an extra one stops the script before it calls GitHub.
#[test]
fn draft_release_refuses_a_missing_or_unexpected_asset_before_calling_github() {
    let fixture = DraftFixture::new("assets", true);
    std::fs::remove_file(fixture.dist().join("vinex-x86_64-pc-windows-msvc.zip")).unwrap();
    std::fs::write(
        fixture
            .dist()
            .join("x86_64-unknown-linux-musl-dist-manifest.json"),
        "{}",
    )
    .unwrap();
    let (code, out, err) = fixture.run(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "missing asset vinex-x86_64-pc-windows-msvc.zip\n\
         unexpected asset x86_64-unknown-linux-musl-dist-manifest.json\n"
    );
    assert_eq!(fixture.calls(), Vec::<String>::new());
    assert_eq!(fixture.summary(), "");
}

/// draft-release: a release (or a draft) with the tag already exists: the
/// script stops before creating another.
#[test]
fn draft_release_stops_when_the_release_exists() {
    let fixture = DraftFixture::new("exists", true);
    let (code, out, err) = fixture.run(&[("GH_STUB_EXISTS", "1")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(err, "release v0.1.0-alpha.1 already exists\n");
    assert_eq!(
        fixture.calls(),
        ["release view v0.1.0-alpha.1 --repo vinexhq/vinex"]
    );
    assert_eq!(fixture.summary(), "");
}

/// draft-release: only "release not found" means there is no release; any
/// other failure to ask GitHub stops the script (exit 2) before it creates
/// anything.
#[test]
fn draft_release_stops_when_github_cannot_say_whether_the_release_exists() {
    let fixture = DraftFixture::new("view-error", true);
    let (code, out, err) = fixture.run(&[("GH_STUB_VIEW_ERROR", "1")]);
    assert_eq!(code, Some(2), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.ends_with("cannot tell whether release v0.1.0-alpha.1 exists\n"),
        "{err}"
    );
    assert!(err.contains("HTTP 502"), "{err}");
    assert_eq!(
        fixture.calls(),
        ["release view v0.1.0-alpha.1 --repo vinexhq/vinex"]
    );
}

/// The subcommands (`release view`, …) of the stub's calls, in order.
fn subcommands(calls: &[String]) -> Vec<String> {
    calls
        .iter()
        .map(|call| call.split(' ').take(2).collect::<Vec<_>>().join(" "))
        .collect()
}

/// draft-release: an asset of the draft whose digest differs from the run's
/// file fails the script, which leaves the draft (never deletes it) and
/// writes no digests to the summary.
#[test]
fn draft_release_fails_on_a_digest_mismatch() {
    let fixture = DraftFixture::new("digest", true);
    let (code, out, err) = fixture.run(&[("GH_STUB_CORRUPT", "vinex-installer.sh")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.ends_with("digest mismatch vinex-installer.sh\n"),
        "{err}"
    );
    assert_eq!(err.matches("digest mismatch").count(), 1, "{err}");
    assert_eq!(
        subcommands(&fixture.calls()),
        ["release view", "release create", "release download"]
    );
    assert!(!fixture.summary().contains("vinex-installer.sh"));
}

/// draft-release: an asset in the draft that the run didn't make (added by
/// someone else before the check) fails the script.
#[test]
fn draft_release_fails_on_an_unexpected_asset_in_the_draft() {
    let fixture = DraftFixture::new("extra", true);
    let (code, out, err) = fixture.run(&[("GH_STUB_EXTRA", "vinex-installer.sh.bak")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.ends_with("unexpected asset vinex-installer.sh.bak\n"),
        "{err}"
    );
    assert_eq!(
        subcommands(&fixture.calls()),
        ["release view", "release create", "release download"]
    );
}

/// draft-release: an asset whose attestation doesn't verify fails the
/// script; every asset is still checked, and the summary gets no digests.
#[test]
fn draft_release_fails_when_an_attestation_does_not_verify() {
    let fixture = DraftFixture::new("attestation", true);
    let (code, out, err) = fixture.run(&[("GH_STUB_ATTEST_FAIL", "source.tar.gz")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.ends_with("attestation failed source.tar.gz\n"), "{err}");
    assert_eq!(err.matches("attestation failed").count(), 1, "{err}");
    let calls = subcommands(&fixture.calls());
    assert_eq!(calls.len(), 3 + RELEASE_FILES.len(), "{calls:?}");
    assert!(
        calls[3..].iter().all(|c| c == "attestation verify"),
        "{calls:?}"
    );
    assert!(!fixture.summary().contains("source.tar.gz"));
}

/// draft-release: `--prerelease` follows the manifest's
/// `announcement_is_prerelease` (true for an alpha, false for 0.1.0).
#[test]
fn draft_release_marks_a_prerelease_only_when_the_manifest_says_so() {
    for prerelease in [true, false] {
        let fixture = DraftFixture::new(&format!("prerelease-{prerelease}"), prerelease);
        let (code, out, err) = fixture.run(&[]);
        assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
        let create = fixture.calls()[1].clone();
        assert!(create.starts_with("release create "), "{create}");
        assert_eq!(
            create.split(' ').any(|arg| arg == "--prerelease"),
            prerelease,
            "{create}"
        );
    }
}

/// draft-release: the release is always created as a draft, and nothing
/// the script calls publishes, edits or deletes one, whatever happens.
#[test]
fn draft_release_only_ever_drafts() {
    for (name, env) in [
        ("draft-ok", &[][..]),
        ("draft-digest", &[("GH_STUB_CORRUPT", "sha256.sum")][..]),
        ("draft-attest", &[("GH_STUB_ATTEST_FAIL", "sha256.sum")][..]),
    ] {
        let fixture = DraftFixture::new(name, false);
        let (_, out, err) = fixture.run(env);
        let calls = fixture.calls();
        let create = calls
            .iter()
            .find(|c| c.starts_with("release create "))
            .unwrap_or_else(|| panic!("{name}: {calls:#?}\nstdout:\n{out}\nstderr:\n{err}"));
        assert!(create.split(' ').any(|arg| arg == "--draft"), "{create}");
        for call in &calls {
            assert!(
                !call.contains("--draft=false")
                    && !call.starts_with("release edit")
                    && !call.starts_with("release delete")
                    && !call.starts_with("release upload")
                    && !call.starts_with("api "),
                "{name}: {call}"
            );
        }
    }
}

/// draft-release: the manifest's tag must be `v` + its version, in the
/// release tag form, before it reaches `gh` (a tag such as `--clobber`
/// would be read as an option).
#[test]
fn draft_release_refuses_a_malformed_tag_before_calling_github() {
    for (tag, version) in [
        ("--clobber", "0.1.0-alpha.1"),
        ("v0.1.0-alpha.2", "0.1.0-alpha.1"),
        ("v0.1.0 alpha", "0.1.0 alpha"),
        ("0.1.0-alpha.1", "0.1.0-alpha.1"),
    ] {
        let fixture = DraftFixture::new("bad-tag", true);
        let manifest = serde_json::json!({
            "announcement_tag": tag,
            "announcement_title": "t",
            "announcement_is_prerelease": true,
            "announcement_github_body": "b",
            "releases": [{ "app_name": "vinex", "app_version": version }],
        });
        std::fs::write(
            fixture.dist().join("dist-manifest.json"),
            manifest.to_string(),
        )
        .unwrap();
        let (code, out, err) = fixture.run(&[]);
        assert_eq!(code, Some(1), "{tag}: stdout:\n{out}\nstderr:\n{err}");
        assert_eq!(
            err,
            format!("dist-manifest.json: announcement_tag {tag:?} is not v<app_version> ({version:?})\n"),
            "{tag}"
        );
        assert_eq!(fixture.calls(), Vec::<String>::new(), "{tag}");
    }
}

/// The file names of the stub's `gh attestation verify` calls, sorted; each
/// call has exactly the flags of case 27.
fn attested(calls: &[String]) -> Vec<String> {
    let mut files: Vec<String> = calls
        .iter()
        .map(|call| {
            let rest = call
                .strip_prefix("attestation verify ")
                .unwrap_or_else(|| panic!("{call}"));
            let (file, flags) = rest.split_once(' ').unwrap();
            assert_eq!(flags, ATTESTATION_FLAGS, "{call}");
            Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    files.sort();
    files
}

/// verify-assets (M4 case 27): a published release whose 26 assets agree
/// with their checksums, were each attested by release.yml from the tag's
/// commit, and whose manifest names the version.
#[test]
fn verify_assets_passes_a_release_that_agrees_with_itself() {
    let fixture = DraftFixture::new("verify-ok", true);
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let mut expected: Vec<String> = RELEASE_FILES.iter().map(|f| f.to_string()).collect();
    expected.sort();
    assert_eq!(attested(&fixture.calls()), expected);
    assert!(
        out.ends_with("dist-manifest.json: app_version 0.1.0-alpha.1\n"),
        "{out}"
    );
}

/// verify-assets: an archive swapped for another attested one under its
/// name (the x64 Windows zip as the arm64 one, which arm64 Windows would
/// run under emulation) fails on its checksum, though its attestation
/// verifies (review S1).
#[test]
fn verify_assets_fails_on_an_attested_asset_under_another_name() {
    let fixture = DraftFixture::new("verify-swap", true);
    std::fs::copy(
        fixture.dist().join("vinex-x86_64-pc-windows-msvc.zip"),
        fixture.dist().join("vinex-aarch64-pc-windows-msvc.zip"),
    )
    .unwrap();
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.contains("checksum failed vinex-aarch64-pc-windows-msvc.zip\n"),
        "{err}"
    );
    // By sha256.sum and by its own `.sha256`; no other file.
    assert!(
        err.lines()
            .filter(|l| l.starts_with("checksum failed"))
            .all(|l| l == "checksum failed vinex-aarch64-pc-windows-msvc.zip"),
        "{err}"
    );
}

/// verify-assets: each `<f>.sha256` (what a user checks a download with)
/// must give `<f>`'s digest under `<f>`'s name; another archive's attested
/// `.sha256` in its place fails.
#[test]
fn verify_assets_fails_on_a_checksum_file_for_another_archive() {
    let fixture = DraftFixture::new("verify-sha256", true);
    std::fs::copy(
        fixture
            .dist()
            .join("vinex-x86_64-pc-windows-msvc.zip.sha256"),
        fixture
            .dist()
            .join("vinex-aarch64-pc-windows-msvc.zip.sha256"),
    )
    .unwrap();
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.contains(
            "vinex-aarch64-pc-windows-msvc.zip.sha256 does not name vinex-aarch64-pc-windows-msvc.zip\n"
        ),
        "{err}"
    );
}

/// verify-assets: an asset whose attestation doesn't verify, and a manifest
/// naming another version, each fail the check; every asset is still
/// verified, so the log names every failure.
#[test]
fn verify_assets_fails_on_an_attestation_or_the_manifest_version() {
    let fixture = DraftFixture::new("verify-attest", true);
    let (code, out, err) = fixture.verify(&[("GH_STUB_ATTEST_FAIL", "source.tar.gz")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.contains("attestation failed source.tar.gz\n"), "{err}");
    assert_eq!(fixture.calls().len(), RELEASE_FILES.len());

    let fixture = DraftFixture::new("verify-version", true);
    fixture.write_formula("0.1.0-alpha.2");
    for asset in NPM_ASSETS {
        fixture.write_npm_tarball(asset, &npm_package(asset), "0.1.0-alpha.2");
    }
    let (code, out, err) = fixture.script("verify-assets.sh", &["--version", "0.1.0-alpha.2"], &[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "dist-manifest.json: app_version 0.1.0-alpha.1, not 0.1.0-alpha.2\n"
    );
}

/// verify-assets: the release holds exactly the 26 files; a missing one and
/// one the release run didn't make are each named.
#[test]
fn verify_assets_fails_on_a_missing_or_unexpected_asset() {
    let fixture = DraftFixture::new("verify-files", true);
    std::fs::remove_file(fixture.dist().join("vinex-installer.ps1")).unwrap();
    std::fs::write(fixture.dist().join("vinex-installer.ps1.bak"), "x").unwrap();
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.contains("missing asset vinex-installer.ps1\n"), "{err}");
    assert!(
        err.contains("unexpected asset vinex-installer.ps1.bak\n"),
        "{err}"
    );
}

/// M5 phase 2: the npm tarballs are release assets; a missing one is named.
#[test]
fn verify_assets_names_a_missing_npm_tarball() {
    let fixture = DraftFixture::new("verify-npm", true);
    std::fs::remove_file(fixture.dist().join("npm-vinex-win32-arm64.tgz")).unwrap();
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(err, "missing asset npm-vinex-win32-arm64.tgz\n");
}

/// M5 phase 2: draft-release refuses a run without one of the npm tarballs,
/// before calling GitHub.
#[test]
fn draft_release_refuses_a_missing_npm_tarball() {
    let fixture = DraftFixture::new("npm", true);
    std::fs::remove_file(fixture.dist().join("npm-vinex-win32-arm64.tgz")).unwrap();
    let (code, out, err) = fixture.run(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(err, "missing asset npm-vinex-win32-arm64.tgz\n");
    assert_eq!(fixture.calls(), Vec::<String>::new());
}

/// `sh scripts/crate-published.sh <args>...`: its exit code, stdout and
/// stderr.
fn crate_published(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new("sh")
        .arg("scripts/crate-published.sh")
        .args(args)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .output()
        .expect("sh runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// M4 case 23: an index that can't be reached is an error (exit 2, the
/// error on stderr), never "not published".
#[test]
fn crate_published_exits_2_when_the_index_is_unreachable() {
    let (code, out, err) = crate_published(&["serde", "1.0.0", "http://127.0.0.1:9"]);
    assert_eq!(code, Some(2), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, "", "stderr:\n{err}");
    assert!(err.contains("curl: (7)"), "{err}");
}

/// A directory served over HTTP on 127.0.0.1 by `python3 -I -m
/// http.server`, stopped (and the directory removed) on drop.
struct Served {
    dir: std::path::PathBuf,
    server: std::process::Child,
    url: String,
}

impl Served {
    /// Serves a fresh scratch directory that `fill` populates first.
    fn new(name: &str, fill: impl FnOnce(&Path)) -> Served {
        let dir = scratch(name);
        fill(&dir);
        // A free port: bound, read, released, then given to the server.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let server = Command::new("python3")
            .args(["-I", "-m", "http.server", "--bind", "127.0.0.1"])
            .arg(port.to_string())
            .arg("--directory")
            .arg(&dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("python3 runs");
        let served = Served {
            dir,
            server,
            url: format!("http://127.0.0.1:{port}"),
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(
                std::time::Instant::now() < deadline,
                "the server didn't start"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        served
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Writes a sparse-index entry: one JSON line per version.
fn index_entry(root: &Path, path: &str, name: &str, versions: &[&str]) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let lines: String = versions
        .iter()
        .map(|v| {
            format!(
                "{{\"name\":\"{name}\",\"vers\":\"{v}\",\"deps\":[],\"cksum\":\"00\",\"features\":{{}},\"yanked\":false}}\n"
            )
        })
        .collect();
    std::fs::write(file, lines).unwrap();
}

/// Writes `crates/<name>/<name>-<version>.crate` under `root`, as
/// static.crates.io serves it: a gzipped tar of `<name>-<version>/`, with
/// `.cargo_vcs_info.json` holding `vcs_info` if given.
fn crate_file(root: &Path, name: &str, version: &str, vcs_info: Option<&str>) {
    let dir = root.join("crates").join(name);
    let package = format!("{name}-{version}");
    let source = root.join("src").join(&package);
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(source.join("Cargo.toml"), "[package]\n").unwrap();
    if let Some(info) = vcs_info {
        std::fs::write(source.join(".cargo_vcs_info.json"), info).unwrap();
    }
    let tar = Command::new("tar")
        .arg("-czf")
        .arg(dir.join(format!("{package}.crate")))
        .arg("-C")
        .arg(root.join("src"))
        .arg(&package)
        .status()
        .expect("tar runs");
    assert!(tar.success());
}

/// `sh scripts/crate-commit.sh <args>...`: its exit code, stdout and stderr.
fn crate_commit(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new("sh")
        .arg("scripts/crate-commit.sh")
        .args(args)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .output()
        .expect("sh runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// crate-commit (review S2): the commit a published version was packaged
/// from, read from the `.cargo_vcs_info.json` cargo writes into the
/// package.
#[test]
fn crate_commit_prints_the_commit_a_version_was_packaged_from() {
    let served = Served::new("crate-commit-ok", |root| {
        crate_file(
            root,
            "vinex",
            "1.2.3",
            Some(&format!(
                "{{\n  \"git\": {{\n    \"sha1\": \"{RELEASE_SHA}\"\n  }},\n  \"path_in_vcs\": \"\"\n}}"
            )),
        );
    });
    let (code, out, err) = crate_commit(&["vinex", "1.2.3", &served.url]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(out, format!("{RELEASE_SHA}\n"));
}

/// crate-commit: a package with no commit to compare (no
/// `.cargo_vcs_info.json`, or packaged with `--allow-dirty` from a modified
/// checkout) exits 1 and says why; a version that can't be downloaded
/// exits 2.
#[test]
fn crate_commit_refuses_a_package_without_a_clean_commit() {
    let dirty =
        format!("{{\"git\":{{\"sha1\":\"{RELEASE_SHA}\",\"dirty\":true}},\"path_in_vcs\":\"\"}}");
    let served = Served::new("crate-commit-none", |root| {
        crate_file(root, "vinex", "1.2.3", None);
        crate_file(root, "vinex", "1.2.4", Some(&dirty));
    });
    let (code, out, err) = crate_commit(&["vinex", "1.2.3", &served.url]);
    assert_eq!((code, out.as_str()), (Some(1), ""), "stderr:\n{err}");
    assert_eq!(
        err,
        "crate-commit: vinex 1.2.3 has no .cargo_vcs_info.json\n"
    );
    let (code, out, err) = crate_commit(&["vinex", "1.2.4", &served.url]);
    assert_eq!((code, out.as_str()), (Some(1), ""), "stderr:\n{err}");
    assert_eq!(
        err,
        format!(
            "crate-commit: vinex 1.2.4 was packaged from a modified checkout of {RELEASE_SHA}\n"
        )
    );
    let (code, out, err) = crate_commit(&["vinex", "1.2.5", &served.url]);
    assert_eq!((code, out.as_str()), (Some(2), ""), "stderr:\n{err}");
    assert!(err.ends_with("vinex-1.2.5.crate: HTTP 404\n"), "{err}");
}

/// M4 case 23: a version in the crate's index entry is published (exit 0);
/// another version, or a crate the index doesn't have (404), is not (exit
/// 1).
#[test]
fn crate_published_reads_the_versions_from_the_index() {
    let index = Served::new("crate-index", |root| {
        index_entry(
            root,
            "se/rd/serde",
            "serde",
            &["0.9.0", "1.0.0", "1.0.0-rc.1"],
        );
    });
    for (name, version, expected) in [
        ("serde", "1.0.0", 0),
        ("serde", "999.0.0", 1),
        ("serde", "1.0", 1),
        ("serde", "1.0.0-rc", 1),
        ("serdf", "1.0.0", 1),
    ] {
        let (code, out, err) = crate_published(&[name, version, &index.url]);
        assert_eq!(
            code,
            Some(expected),
            "{name} {version}: stdout:\n{out}\nstderr:\n{err}"
        );
    }
}

/// M4 case 23: the sparse index's path rule: `1/<n>`, `2/<n>`, `3/<c>/<n>`
/// and `<ab>/<cd>/<name>`, lowercased.
#[test]
fn crate_published_follows_the_index_path_rule() {
    let index = Served::new("crate-index-paths", |root| {
        index_entry(root, "1/a", "a", &["1.0.0"]);
        index_entry(root, "2/ab", "ab", &["1.0.0"]);
        index_entry(root, "3/a/abc", "abc", &["1.0.0"]);
        index_entry(root, "ab/cd/abcd", "abcd", &["1.0.0"]);
        index_entry(root, "vi/ne/vinex", "vinex", &["1.0.0"]);
    });
    for name in ["a", "ab", "abc", "abcd", "vinex", "ViNeX"] {
        let (code, out, err) = crate_published(&[name, "1.0.0", &index.url]);
        assert_eq!(code, Some(0), "{name}: stdout:\n{out}\nstderr:\n{err}");
    }
}

/// M4 case 23: any HTTP status but 200 and 404 is an error (exit 2), never
/// "not published": here a redirect (the entry's path is a directory).
#[test]
fn crate_published_exits_2_on_an_unexpected_http_status() {
    let index = Served::new("crate-index-status", |root| {
        std::fs::create_dir_all(root.join("se/rd/serde")).unwrap();
    });
    let (code, out, err) = crate_published(&["serde", "1.0.0", &index.url]);
    assert_eq!(code, Some(2), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        format!("crate-published: {}/se/rd/serde: HTTP 301\n", index.url)
    );
}

/// A stand-in for dist's sh installer in the release-mode tests: installs a
/// `vinex` script that reports version 1.2.3 and evaluates `1 + 1`, and
/// prints the GitHub base URL it was given.
const STUB_INSTALLER: &str = r#"echo "github base: ${VINEX_INSTALLER_GITHUB_BASE_URL:-unset}"
mkdir -p "$HOME/.local/bin"
cat >"$HOME/.local/bin/vinex" <<'EOF'
#!/bin/sh
case "$1" in
--version) echo "vinex 1.2.3" ;;
eval) [ "$2" = "1 + 1" ] && echo 2 ;;
esac
EOF
chmod +x "$HOME/.local/bin/vinex"
echo "everything's installed!"
"#;

/// A local "GitHub" serving the stub installer as release v1.2.3's.
fn stub_release(name: &str) -> Served {
    Served::new(name, |root| {
        let dir = root.join("vinexhq/vinex/releases/download/v1.2.3");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("vinex-installer.sh"), STUB_INSTALLER).unwrap();
    })
}

/// `sh scripts/install-check.sh <args>...`: its exit code and its stdout
/// and stderr, together.
fn install_check(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new("sh")
        .arg("scripts/install-check.sh")
        .args(args)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .output()
        .expect("sh runs");
    (
        out.status.code(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// M4 case 26, offline: `install-check.sh release` runs the README's
/// download-then-run one-liner for the tag against a local GitHub, then the
/// installed vinex.
#[test]
fn install_check_release_runs_the_one_liner_and_the_installed_vinex() {
    let github = stub_release("release-26-ok");
    let (code, out) = install_check(&[
        "release",
        "--tag",
        "v1.2.3",
        "--version",
        "1.2.3",
        "--github-base",
        &github.url,
    ]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.lines().any(|l| l == "ok 26"), "{out}");
    assert!(
        out.contains(&format!("github base: {}", github.url)),
        "{out}"
    );
}

/// M4 case 26, offline: an installed vinex that reports another version
/// fails the case.
#[test]
fn install_check_release_fails_on_another_version() {
    let github = stub_release("release-26-version");
    let (code, out) = install_check(&[
        "release",
        "--tag",
        "v1.2.3",
        "--version",
        "1.2.4",
        "--github-base",
        &github.url,
    ]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.lines()
            .any(|l| l == "FAIL 26: expected vinex 1.2.4 2, exit 0 / got vinex 1.2.3 2, exit 0"),
        "{out}"
    );
}

/// M4 case 28, offline: the pipe form for a tag that doesn't exist exits 0
/// without `pipefail` and 22 with it, curl reports the 404, and nothing is
/// installed.
#[test]
fn install_check_unknown_version_records_the_pipe_forms() {
    let github = stub_release("release-28-ok");
    let (code, out) = install_check(&[
        "unknown-version",
        "--tag",
        "v0.1.0-alpha.99",
        "--github-base",
        &github.url,
    ]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.lines().any(|l| l == "ok 28"), "{out}");
    assert!(
        out.contains("curl: (22) The requested URL returned error: 404"),
        "{out}"
    );
}

/// M4 case 28, offline: a tag that does exist (the stub installs) fails the
/// case.
#[test]
fn install_check_unknown_version_fails_when_the_tag_exists() {
    let github = stub_release("release-28-exists");
    let (code, out) = install_check(&[
        "unknown-version",
        "--tag",
        "v1.2.3",
        "--github-base",
        &github.url,
    ]);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.lines().any(|l| l.starts_with(
            "FAIL 28: expected exit 0 (sh) and 22 (pipefail), curl's 404, nothing installed / got "
        )),
        "{out}"
    );
    assert!(out.contains("pipefail: exit 0, not 22;"), "{out}");
    assert!(out.contains("sh: installed .local"), "{out}");
}

/// No script or workflow pipes into `grep -q`, `grep -m` or `head`, which
/// can stop reading before the writer is done: under `set -o pipefail` a
/// writer still writing then gets SIGPIPE and fails the pipeline, so
/// `… | grep -q` can read a match as none. Such checks match without a pipe
/// (`case`, or bash's `[[ =~ ]]`). Other readers that can stop early
/// (`sed …q`, `awk …exit`) are not looked for.
#[test]
fn no_script_pipes_into_a_reader_that_stops_early() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for (dir, ext) in [("scripts", "sh"), (".github/workflows", "yml")] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == ext) {
                files.push(path);
            }
        }
    }
    assert!(files.len() > 5, "{files:?}");
    let mut found = Vec::new();
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap();
        for (no, line) in pipes_into_early_readers(&text) {
            let name = path.strip_prefix(root).unwrap().display();
            found.push(format!("{name}:{no}: {line}"));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The lines of a shell script (or of a workflow's `run:` steps) that pipe
/// into `grep -q`, `grep -m` or `head`: each one's 1-based number and text.
fn pipes_into_early_readers(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for (no, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        // The command each pipe (`|` or `|&`, not `||`) feeds: the rest of
        // the line, continued on the next ones while it is empty (a line
        // ending in the pipe) or ends in `\`.
        let bytes = line.as_bytes();
        for (i, _) in line.match_indices('|') {
            if bytes.get(i + 1) == Some(&b'|') || (i > 0 && bytes[i - 1] == b'|') {
                continue;
            }
            let start = if bytes.get(i + 1) == Some(&b'&') {
                i + 2
            } else {
                i + 1
            };
            let mut command = line[start..].to_string();
            let mut next = no + 1;
            while let Some(more) = lines.get(next) {
                let open = command.trim_end();
                if !open.is_empty() && !open.ends_with('\\') {
                    break;
                }
                command = format!("{} {more}", open.trim_end_matches('\\'));
                next += 1;
            }
            let words: Vec<&str> = command
                .split(['|', ';', '&', ')'])
                .next()
                .unwrap_or("")
                .split_whitespace()
                .collect();
            if stops_early(&words) {
                found.push((no + 1, line.trim().to_string()));
            }
        }
    }
    found
}

/// Whether a command (its words) can stop reading before its input ends.
fn stops_early(words: &[&str]) -> bool {
    match words.first() {
        Some(&"head") => true,
        Some(&"grep") => words[1..].iter().any(|w| {
            matches!(*w, "--quiet" | "--silent" | "--max-count")
                || w.starts_with("--max-count=")
                || (w.starts_with('-') && !w.starts_with("--") && w.contains(['q', 'm']))
        }),
        _ => false,
    }
}

#[test]
fn the_pipe_guard_sees_each_way_of_writing_a_pipe() {
    let lines = |text: &str| -> Vec<usize> {
        pipes_into_early_readers(text)
            .into_iter()
            .map(|(no, _)| no)
            .collect()
    };
    // Review S2: a pipe continued on the next line (after `|`, or before it
    // after a `\`), and `|&`. A finding is reported at the line of its `|`.
    let text = r#"set -euo pipefail
if printf '%s\n' "$x" |
    grep -q foo; then :; fi
if seq 1 100000 |& grep -q 5; then :; fi
seq 1 100000 \
    | head -n 1
x=$(seq 9 | grep -lq 5)
"#;
    assert_eq!(lines(text), [2, 4, 6, 7], "{text}");
    // Not a pipe into one: `||`, a reader that reads it all, a comment.
    let text = r#"a || grep -q x f
printf x | grep -x y
# printf x | grep -q y
printf x | awk '{ n++ } END { exit !n }'
"#;
    assert_eq!(lines(text), Vec::<usize>::new(), "{text}");
}

/// The six release archives' targets, their archive kinds and npm keys.
const NPM_TARGETS: [(&str, &str, &str); 6] = [
    ("aarch64-apple-darwin", "tar.gz", "darwin-arm64"),
    ("x86_64-apple-darwin", "tar.gz", "darwin-x64"),
    ("x86_64-unknown-linux-musl", "tar.gz", "linux-x64"),
    ("aarch64-unknown-linux-musl", "tar.gz", "linux-arm64"),
    ("x86_64-pc-windows-msvc", "zip", "win32-x64"),
    ("aarch64-pc-windows-msvc", "zip", "win32-arm64"),
];

/// The seven npm tarballs' release asset names.
const NPM_ASSETS: [&str; 7] = [
    "npm-vinex-darwin-arm64.tgz",
    "npm-vinex-darwin-x64.tgz",
    "npm-vinex-linux-arm64.tgz",
    "npm-vinex-linux-x64.tgz",
    "npm-vinex-win32-arm64.tgz",
    "npm-vinex-win32-x64.tgz",
    "npm-vinex.tgz",
];

/// A stand-in for `npm`, first on `PATH` in the npm script tests. It logs
/// each call (`<cwd>: <args>`) to `$NPM_STUB_LOG`. `pack --pack-destination
/// <dir>` makes `<dir>/<name>-<version>.tgz` of the working directory under
/// `package/`, as npm does. `view <pkg>@<v> dist.integrity` prints the
/// integrity stored for that version in `$NPM_STUB_STORE`, or plays
/// `NPM_STUB_VIEW` (`e404`: the package doesn't exist; `empty`: that version
/// doesn't; `error`: a network failure); unset, `e404` when nothing of the
/// package is stored, `empty` otherwise. `publish <tgz> --tag <t> --access
/// public` stores the tarball's integrity under its name and version.
/// `NPM_STUB_WITHHOLD=<pkg>` publishes that package but never shows it;
/// `NPM_STUB_LAG=<n>` hides each published package from its next `n` views.
/// `view <pkg> versions --json` prints a JSON array of the versions stored
/// and those in `$NPM_STUB_VERSIONS` (space-separated), or E404 when there
/// are none (`error` as above).
/// `view <pkg> name` prints `<pkg>` when a version of it is stored or
/// `NPM_STUB_TAKEN` is set, else E404; `whoami` prints `ci`, or fails
/// without a login when `NPM_STUB_NO_LOGIN` is set (trusted publishing has
/// none); `owner ls @vinexhq/vinex` prints `$NPM_STUB_OWNERS` (default `ci
/// <ci@example.com>`), and `owner ls` of any other package
/// `$NPM_STUB_SCOPE_OWNERS` (the same default).
const NPM_STUB: &str = r#"#!/bin/sh
printf '%s: %s\n' "$(pwd)" "$*" >>"$NPM_STUB_LOG"
store=${NPM_STUB_STORE:-/nonexistent}
field() {
    sed -n "s/^  \"$1\": \"\(.*\)\",*$/\1/p" "$2"
}
integrity() {
    python3 -I -c 'import base64, hashlib, sys; print("sha512-" + base64.b64encode(hashlib.sha512(open(sys.argv[1], "rb").read()).digest()).decode())' "$1"
}
case "$1" in
--version)
    echo "${NPM_STUB_VERSION:-11.6.2}"
    ;;
pack)
    dest=.
    if [ "${2:-}" = --pack-destination ]; then dest=$3; fi
    name=$(field name package.json)
    version=$(field version package.json)
    file="$(printf '%s' "$name" | tr -d @ | tr / -)-$version.tgz"
    tmp=$(mktemp -d)
    cp -R . "$tmp/package"
    tar czf "$dest/$file" -C "$tmp" package
    rm -rf "$tmp"
    echo "$file"
    ;;
whoami)
    if [ -n "${NPM_STUB_NO_LOGIN:-}" ]; then
        echo "npm error code ENEEDAUTH" >&2
        exit 1
    fi
    echo ci
    ;;
owner)
    case "$3" in
    @vinexhq/vinex) printf '%s\n' "${NPM_STUB_OWNERS:-ci <ci@example.com>}" ;;
    *) printf '%s\n' "${NPM_STUB_SCOPE_OWNERS:-ci <ci@example.com>}" ;;
    esac
    ;;
view)
    spec=$2
    if [ "${3:-}" = name ]; then
        if [ "${NPM_STUB_VIEW:-}" = error ]; then
            echo "npm error code ETIMEDOUT" >&2
            exit 1
        fi
        if [ -n "${NPM_STUB_TAKEN:-}" ] || ls "$store" 2>/dev/null | grep -q "^$(printf '%s' "$spec" | tr / _)@"; then
            echo "$spec"
            exit 0
        fi
        echo "npm error code E404" >&2
        exit 1
    fi
    if [ "${3:-}" = versions ]; then
        if [ "${NPM_STUB_VIEW:-}" = error ]; then
            echo "npm error code ETIMEDOUT" >&2
            exit 1
        fi
        key=$(printf '%s' "$spec" | tr / _)
        list=$( (ls "$store" 2>/dev/null | sed -n "s/^$key@\([^/]*[0-9]\)$/\1/p"; for v in ${NPM_STUB_VERSIONS:-}; do echo "$v"; done) | sed 's/.*/"&"/' | paste -sd, -)
        if [ -z "$list" ]; then
            echo "npm error code E404" >&2
            exit 1
        fi
        echo "[$list]"
        exit 0
    fi
    pkg=${spec%@*}
    version=${spec##*@}
    key=$(printf '%s' "$pkg" | tr / _)
    if [ "${NPM_STUB_VIEW:-}" = error ]; then
        echo "npm error code ETIMEDOUT" >&2
        exit 1
    fi
    if [ "$pkg" = "${NPM_STUB_WITHHOLD:-}" ]; then
        echo "npm error code E404" >&2
        exit 1
    fi
    if [ -f "$store/$key@$version" ]; then
        lag=0
        if [ -f "$store/$key@$version.lag" ]; then lag=$(cat "$store/$key@$version.lag"); fi
        if [ "$lag" -gt 0 ]; then
            echo $((lag - 1)) >"$store/$key@$version.lag"
        else
            cat "$store/$key@$version"
            exit 0
        fi
    fi
    mode=${NPM_STUB_VIEW:-}
    if [ -z "$mode" ]; then
        if ls "$store" 2>/dev/null | grep -q "^$key@"; then mode=empty; else mode=e404; fi
    fi
    if [ "$mode" = e404 ]; then
        echo "npm error code E404" >&2
        echo "npm error 404 Not Found - GET http://127.0.0.1:4873/$pkg - no such package available" >&2
        exit 1
    fi
    ;;
publish)
    tgz=$2
    tmp=$(mktemp -d)
    tar xzf "$tgz" -C "$tmp" package/package.json
    name=$(field name "$tmp/package/package.json")
    version=$(field version "$tmp/package/package.json")
    rm -rf "$tmp"
    key=$(printf '%s' "$name" | tr / _)
    mkdir -p "$store"
    integrity "$tgz" >"$store/$key@$version"
    echo "${NPM_STUB_LAG:-0}" >"$store/$key@$version.lag"
    echo "+ $name@$version"
    ;;
*)
    echo "npm stub: unexpected call: $*" >&2
    exit 3
    ;;
esac
"#;

/// An npm script test's scratch directory: `distrib/` (the six release
/// archives, each `vinex` holding its target's name), `bin/npm` (the stub),
/// its log and store, and `out/`.
struct NpmFixture {
    dir: std::path::PathBuf,
}

impl NpmFixture {
    fn new(name: &str) -> NpmFixture {
        let fixture = NpmFixture {
            dir: scratch(&format!("npm-{name}")),
        };
        let distrib = fixture.distrib();
        std::fs::create_dir(&distrib).unwrap();
        for (target, kind, _) in NPM_TARGETS {
            let exe = if kind == "zip" { "vinex.exe" } else { "vinex" };
            let top = fixture.dir.join("src").join(target);
            let files = if kind == "zip" {
                top.clone()
            } else {
                top.join(format!("vinex-{target}"))
            };
            std::fs::create_dir_all(&files).unwrap();
            for f in [
                "CHANGELOG.md",
                "LICENSE-APACHE",
                "LICENSE-MIT",
                "README.md",
                "THIRD-PARTY-NOTICES.txt",
            ] {
                std::fs::write(files.join(f), format!("{f} of {target}\n")).unwrap();
            }
            std::fs::write(files.join(exe), format!("binary of {target}\n")).unwrap();
            let archive = distrib.join(format!("vinex-{target}.{kind}"));
            let status = if kind == "zip" {
                Command::new("zip")
                    .arg("-qr")
                    .arg(&archive)
                    .arg(".")
                    .current_dir(&files)
                    .status()
            } else {
                Command::new("tar")
                    .arg("czf")
                    .arg(&archive)
                    .arg("-C")
                    .arg(&top)
                    .arg(format!("vinex-{target}"))
                    .env("COPYFILE_DISABLE", "1")
                    .status()
            };
            assert!(status.expect("tar/zip runs").success());
        }
        let bin = fixture.dir.join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::fs::write(bin.join("npm"), NPM_STUB).unwrap();
        let chmod = Command::new("chmod")
            .arg("+x")
            .arg(bin.join("npm"))
            .status()
            .expect("chmod runs");
        assert!(chmod.success());
        std::fs::write(fixture.dir.join("npm.log"), "").unwrap();
        fixture
    }

    fn distrib(&self) -> std::path::PathBuf {
        self.dir.join("distrib")
    }

    fn out(&self) -> std::path::PathBuf {
        self.dir.join("out")
    }

    /// `sh scripts/<script> <args>`, the stubs first on `PATH`, a scratch
    /// `HOME`, and `env` set: its exit code, stdout and stderr.
    fn script(
        &self,
        script: &str,
        args: &[&std::ffi::OsStr],
        env: &[(&str, &str)],
    ) -> (Option<i32>, String, String) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let home = self.dir.join("home");
        let tmp = self.dir.join("tmp");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();
        let mut command = isolated("sh");
        command
            .arg(root.join("scripts").join(script))
            .args(args)
            .current_dir(&self.dir)
            .env("PATH", path)
            .env("HOME", &home)
            .env("TMPDIR", &tmp)
            .env("NPM_STUB_LOG", self.dir.join("npm.log"))
            .env("NPM_STUB_STORE", self.dir.join("store"))
            .env("GH_STUB_LOG", self.dir.join("gh.log"))
            .env("GH_STUB_STORE", self.dir.join("gh-store"));
        for (name, value) in env {
            command.env(name, value);
        }
        let out = command.output().expect("sh runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// `sh scripts/npm-packages.sh <distrib> 0.1.0-alpha.1 <out>`.
    fn packages(&self) -> (Option<i32>, String, String) {
        let (distrib, out) = (self.distrib(), self.out());
        self.script(
            "npm-packages.sh",
            &[distrib.as_os_str(), ALPHA.as_ref(), out.as_os_str()],
            &[],
        )
    }

    /// A fixture whose stub `gh` serves the six archives as release
    /// `v0.1.0-alpha.1`'s, with their `sha256.sum` (dist's `<digest>
    /// *<name>` lines, and a line for an archive not downloaded).
    fn released(name: &str) -> NpmFixture {
        let fixture = NpmFixture::new(name);
        let store = fixture.dir.join("gh-store");
        std::fs::create_dir(&store).unwrap();
        let mut sums = String::new();
        for (target, kind, _) in NPM_TARGETS {
            let archive = format!("vinex-{target}.{kind}");
            std::fs::copy(fixture.distrib().join(&archive), store.join(&archive)).unwrap();
            sums.push_str(&format!("{} *{archive}\n", sha256(&store.join(&archive))));
        }
        sums.push_str(&format!("{} *source.tar.gz\n\n", "0".repeat(64)));
        std::fs::write(store.join("sha256.sum"), sums).unwrap();
        std::fs::remove_dir_all(fixture.distrib()).unwrap();
        let gh = fixture.dir.join("bin").join("gh");
        std::fs::write(&gh, GH_STUB).unwrap();
        let chmod = Command::new("chmod")
            .arg("+x")
            .arg(&gh)
            .status()
            .expect("chmod runs");
        assert!(chmod.success());
        fixture
    }

    /// `sh scripts/npm-packages.sh --release v0.1.0-alpha.1 <out>`.
    fn release(&self, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
        let out = self.out();
        self.script(
            "npm-packages.sh",
            &[
                "--release".as_ref(),
                "v0.1.0-alpha.1".as_ref(),
                out.as_os_str(),
            ],
            env,
        )
    }

    /// The stub `gh`'s calls, one line each.
    fn gh_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("gh.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The stub `npm`'s calls, one line each.
    fn npm_calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("npm.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The staged package `key` (`vinex` or a platform key).
    fn staged(&self, key: &str) -> std::path::PathBuf {
        self.out().join("staging").join(key)
    }
}

impl Drop for NpmFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The files under `dir`, relative, sorted.
fn files_under(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, found);
            } else {
                let rel = path.strip_prefix(base).unwrap();
                found.push(rel.to_string_lossy().into_owned());
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, dir, &mut found);
    found.sort();
    found
}

/// M5 phase 2: npm-packages.sh stages seven packages from the six archives,
/// each platform package holding its archive's binary, byte for byte.
#[test]
fn npm_packages_builds_seven_packages() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = NpmFixture::new("builds");
    let (code, out, err) = fixture.packages();
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let mut listed: Vec<String> = std::fs::read_dir(fixture.out())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n != "staging")
        .collect();
    listed.sort();
    let mut expected: Vec<String> = NPM_ASSETS.iter().map(|a| a.to_string()).collect();
    expected.push("integrities.txt".into());
    expected.sort();
    assert_eq!(listed, expected);
    for (target, kind, key) in NPM_TARGETS {
        let exe = if kind == "zip" {
            "bin/vinex.exe"
        } else {
            "bin/vinex"
        };
        let staged = fixture.staged(key);
        let mut want = vec![
            "LICENSE-APACHE",
            "LICENSE-MIT",
            "README.md",
            "THIRD-PARTY-NOTICES.txt",
            exe,
            "package.json",
        ];
        want.sort();
        assert_eq!(files_under(&staged), want, "{key}");
        let binary = std::fs::read_to_string(staged.join(exe)).unwrap();
        assert_eq!(binary, format!("binary of {target}\n"));
        let notices = std::fs::read_to_string(staged.join("THIRD-PARTY-NOTICES.txt")).unwrap();
        assert_eq!(notices, format!("THIRD-PARTY-NOTICES.txt of {target}\n"));
        let mode = std::fs::metadata(staged.join(exe))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755, "{key}");
    }
}

/// M5 phase 2: the seven `package.json` files say what npm and its
/// provenance check need, and no package has a script.
#[test]
fn npm_packages_writes_the_package_fields() {
    let fixture = NpmFixture::new("fields");
    let (code, out, err) = fixture.packages();
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let read = |key: &str| -> serde_json::Value {
        let text = std::fs::read_to_string(fixture.staged(key).join("package.json")).unwrap();
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{key}: {e}\n{text}"))
    };
    let vinex = read("vinex");
    assert_eq!(vinex["name"], "@vinexhq/vinex");
    assert_eq!(vinex["version"], ALPHA);
    assert_eq!(vinex["bin"], serde_json::json!({"vinex": "bin/vinex.js"}));
    assert_eq!(vinex["engines"]["node"], ">=18");
    let mut optional = serde_json::Map::new();
    for (_, _, key) in NPM_TARGETS {
        optional.insert(format!("@vinexhq/vinex-{key}"), ALPHA.into());
    }
    assert_eq!(
        vinex["optionalDependencies"],
        serde_json::Value::Object(optional)
    );
    let mut all = vec![("vinex", vinex)];
    for (_, _, key) in NPM_TARGETS {
        let p = read(key);
        let (os, cpu) = key.split_once('-').unwrap();
        assert_eq!(p["name"], format!("@vinexhq/vinex-{key}"));
        assert_eq!(p["version"], ALPHA);
        assert_eq!(p["os"], serde_json::json!([os]), "{key}");
        assert_eq!(p["cpu"], serde_json::json!([cpu]), "{key}");
        assert_eq!(p["preferUnplugged"], true, "{key}");
        assert!(p.get("bin").is_none(), "{key}");
        all.push((key, p));
    }
    for (key, p) in all {
        assert_eq!(p["license"], "MIT OR Apache-2.0", "{key}");
        assert_eq!(p["homepage"], "https://github.com/vinexhq/vinex", "{key}");
        assert_eq!(
            p["repository"],
            serde_json::json!({"type": "git", "url": "git+https://github.com/vinexhq/vinex.git"}),
            "{key}"
        );
        assert!(p.get("scripts").is_none(), "{key}");
    }
}

/// M5 phase 2: the staged launcher knows its version.
#[test]
fn npm_packages_bakes_the_version_into_the_launcher() {
    let fixture = NpmFixture::new("launcher");
    let (code, out, err) = fixture.packages();
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let launcher = std::fs::read_to_string(fixture.staged("vinex").join("bin/vinex.js")).unwrap();
    assert!(
        launcher.contains(&format!("const VERSION = \"{ALPHA}\";")),
        "{launcher}"
    );
    assert!(!launcher.contains("__VINEX_VERSION__"), "{launcher}");
    assert!(launcher.starts_with("#!/usr/bin/env node\n"));
}

/// npm's `dist.integrity` of a file: `sha512-` and the base64 of its
/// SHA-512, computed here from `shasum`'s hex.
fn npm_integrity(file: &Path) -> String {
    let out = Command::new("shasum")
        .args(["-a", "512"])
        .arg(file)
        .output()
        .expect("shasum runs");
    assert!(out.status.success());
    let hex = String::from_utf8_lossy(&out.stdout);
    let hex = hex.split_whitespace().next().unwrap();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            if i <= chunk.len() {
                b64.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                b64.push('=');
            }
        }
    }
    format!("sha512-{b64}")
}

/// M5 phase 2: integrities.txt lists each tarball's npm integrity, sorted.
#[test]
fn npm_packages_lists_integrities() {
    let fixture = NpmFixture::new("integrities");
    let (code, out, err) = fixture.packages();
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let listed = std::fs::read_to_string(fixture.out().join("integrities.txt")).unwrap();
    let expected: String = NPM_ASSETS
        .iter()
        .map(|a| format!("{a} {}\n", npm_integrity(&fixture.out().join(a))))
        .collect();
    assert_eq!(listed, expected);
}

/// M5 phase 2: a missing archive is named, and nothing is packed.
#[test]
fn npm_packages_names_a_missing_archive() {
    let fixture = NpmFixture::new("missing");
    std::fs::remove_file(fixture.distrib().join("vinex-aarch64-pc-windows-msvc.zip")).unwrap();
    let (code, out, err) = fixture.packages();
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.contains("vinex-aarch64-pc-windows-msvc.zip"), "{err}");
    assert!(!fixture.out().exists());
    assert!(fixture.npm_calls().is_empty());
}

/// M5 phase 2: a wrong command line is a usage error.
#[test]
fn npm_packages_exits_2_on_a_usage_error() {
    let fixture = NpmFixture::new("usage");
    for args in [&[][..], &["only-one"][..], &["d", "1.0 beta", "o"][..]] {
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
        let (code, _, err) = fixture.script("npm-packages.sh", &args, &[]);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(err.starts_with("usage: sh "), "{err}");
    }
}

impl NpmFixture {
    /// The seven tarballs in `out/`, made by npm-packages.sh with the stub;
    /// the stub's log is emptied after.
    fn tarballs(name: &str) -> NpmFixture {
        let fixture = NpmFixture::new(name);
        let (code, out, err) = fixture.packages();
        assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
        std::fs::write(fixture.dir.join("npm.log"), "").unwrap();
        fixture
    }

    /// `sh scripts/npm-publish.sh <args> out 0.1.0-alpha.1 alpha`.
    fn publish(&self, args: &[&str], env: &[(&str, &str)]) -> (Option<i32>, String, String) {
        let out = self.out();
        let mut all: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
        all.extend([out.as_os_str(), ALPHA.as_ref(), "alpha".as_ref()]);
        let mut env = env.to_vec();
        if !env.iter().any(|(k, _)| *k == "NPM_PUBLISH_INTERVAL_S") {
            env.push(("NPM_PUBLISH_INTERVAL_S", "0"));
        }
        self.script("npm-publish.sh", &all, &env)
    }

    /// The packages the stub was asked to publish, in order.
    fn published(&self) -> Vec<String> {
        self.npm_calls()
            .iter()
            .filter_map(|c| c.split_once(": publish ").map(|(_, rest)| rest.to_owned()))
            .collect()
    }

    /// Stores `pkg@0.1.0-alpha.1` in the stub registry with `integrity`.
    fn store(&self, pkg: &str, integrity: &str) {
        let store = self.dir.join("store");
        std::fs::create_dir_all(&store).unwrap();
        let key = pkg.replace('/', "_");
        std::fs::write(
            store.join(format!("{key}@{ALPHA}")),
            format!("{integrity}\n"),
        )
        .unwrap();
    }
}

/// The package of the npm tarball named `asset` (the inverse of
/// `npm_asset`).
fn npm_package(asset: &str) -> String {
    match asset.strip_prefix("npm-vinex-") {
        Some(key) => format!("@vinexhq/vinex-{}", key.strip_suffix(".tgz").unwrap()),
        None => "@vinexhq/vinex".into(),
    }
}

/// The asset name of package `pkg`.
fn npm_asset(pkg: &str) -> String {
    match pkg.strip_prefix("@vinexhq/vinex-") {
        Some(key) => format!("npm-vinex-{key}.tgz"),
        None => "npm-vinex.tgz".into(),
    }
}

/// The six platform packages, in the table's order.
const NPM_PLATFORMS: [&str; 6] = [
    "@vinexhq/vinex-darwin-arm64",
    "@vinexhq/vinex-darwin-x64",
    "@vinexhq/vinex-linux-x64",
    "@vinexhq/vinex-linux-arm64",
    "@vinexhq/vinex-win32-x64",
    "@vinexhq/vinex-win32-arm64",
];

/// M5 phase 2: an empty registry gets the six platform packages, then
/// @vinexhq/vinex, each with the dist-tag.
#[test]
fn npm_publish_publishes_platforms_then_vinex() {
    let fixture = NpmFixture::tarballs("publish-order");
    let (code, out, err) = fixture.publish(&[], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let published = fixture.published();
    let mut expected: Vec<String> = NPM_PLATFORMS
        .iter()
        .map(|p| {
            format!(
                "{} --tag alpha --access public",
                fixture.out().join(npm_asset(p)).display()
            )
        })
        .collect();
    expected.push(format!(
        "{} --tag alpha --access public",
        fixture.out().join("npm-vinex.tgz").display()
    ));
    assert_eq!(published, expected);
    for pkg in NPM_PLATFORMS.iter().chain(&["@vinexhq/vinex"]) {
        assert!(
            out.lines().any(|l| l == format!("published {pkg}@{ALPHA}")),
            "{pkg}:\n{out}"
        );
    }
}

/// M5 phase 2: a package already published with the same tarball is
/// skipped (a re-run), and a second run publishes nothing.
#[test]
fn npm_publish_skips_an_equal_integrity() {
    let fixture = NpmFixture::tarballs("publish-skip");
    let linux = "@vinexhq/vinex-linux-x64";
    fixture.store(linux, &npm_integrity(&fixture.out().join(npm_asset(linux))));
    let (code, out, err) = fixture.publish(&[], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        out.lines().any(|l| l == format!("skip {linux}@{ALPHA}")),
        "{out}"
    );
    let published = fixture.published();
    assert_eq!(published.len(), 6, "{published:#?}");
    assert!(!published
        .iter()
        .any(|p| p.contains("npm-vinex-linux-x64.tgz")));
    std::fs::write(fixture.dir.join("npm.log"), "").unwrap();
    let (code, out, err) = fixture.publish(&[], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert!(fixture.published().is_empty(), "{out}");
    assert_eq!(
        out.lines().filter(|l| l.starts_with("skip ")).count(),
        7,
        "{out}"
    );
}

/// M5 phase 2: a version published with another tarball is burnt: the
/// script fails, and @vinexhq/vinex is never published.
#[test]
fn npm_publish_fails_on_another_integrity() {
    let fixture = NpmFixture::tarballs("publish-other");
    let linux = "@vinexhq/vinex-linux-x64";
    fixture.store(linux, "sha512-AAAA");
    let (code, out, err) = fixture.publish(&[], &[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.contains(linux) && err.contains("sha512-AAAA"), "{err}");
    // It stops there: the two packages before linux-x64 were published, no
    // other one (and never `vinex`).
    let published = fixture.published();
    assert_eq!(published.len(), 2, "{published:#?}");
    assert!(
        published.iter().all(|p| p.contains("npm-vinex-darwin-")),
        "{published:#?}"
    );
}

/// M5 phase 2: `npm view` printing nothing (the package exists, the version
/// doesn't) means "not published".
#[test]
fn npm_publish_treats_an_empty_view_as_not_published() {
    let fixture = NpmFixture::tarballs("publish-empty");
    let (code, out, err) = fixture.publish(&[], &[("NPM_STUB_VIEW", "empty")]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(fixture.published().len(), 7, "{out}");
}

/// M5 phase 2: E404 (the package doesn't exist) means "not published".
#[test]
fn npm_publish_treats_an_e404_as_not_published() {
    let fixture = NpmFixture::tarballs("publish-e404");
    // The stub answers E404 for anything it hasn't stored.
    let (code, out, err) = fixture.publish(&[], &[("NPM_STUB_VIEW", "e404")]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(fixture.published().len(), 7, "{out}");
}

/// M5 phase 2: any other failure of `npm view` stops the script before it
/// publishes anything.
#[test]
fn npm_publish_fails_on_any_other_error() {
    let fixture = NpmFixture::tarballs("publish-error");
    let (code, out, err) = fixture.publish(&[], &[("NPM_STUB_VIEW", "error")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.contains("ETIMEDOUT"), "{err}");
    assert!(fixture.published().is_empty());
}

/// M5 phase 2: packages that take a while to show are waited for.
#[test]
fn npm_publish_waits_for_a_lagging_package() {
    let fixture = NpmFixture::tarballs("publish-lag");
    let env = [("NPM_STUB_LAG", "2"), ("NPM_PUBLISH_TRIES", "5")];
    let (code, out, err) = fixture.publish(&[], &env);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let calls = fixture.npm_calls();
    let vinex = calls
        .iter()
        .position(|c| c.contains("publish ") && c.contains("npm-vinex.tgz"))
        .expect("vinex published");
    // Before vinex's publish, each platform package was seen with its
    // integrity: its last view came after its lag ran out.
    for pkg in NPM_PLATFORMS {
        let views = calls[..vinex]
            .iter()
            .filter(|c| c.ends_with(&format!("view {pkg}@{ALPHA} dist.integrity")))
            .count();
        assert!(views >= 4, "{pkg}: {views} views\n{calls:#?}");
    }
}

/// M5 phase 2: a platform package that never shows stops the script before
/// @vinexhq/vinex, quickly.
#[test]
fn npm_publish_gives_up_without_publishing_vinex() {
    let fixture = NpmFixture::tarballs("publish-withhold");
    let env = [
        ("NPM_STUB_WITHHOLD", "@vinexhq/vinex-win32-arm64"),
        ("NPM_PUBLISH_TRIES", "3"),
    ];
    let start = std::time::Instant::now();
    let (code, out, err) = fixture.publish(&[], &env);
    let took = start.elapsed();
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.contains("@vinexhq/vinex-win32-arm64"), "{err}");
    assert!(
        !fixture
            .published()
            .iter()
            .any(|p| p.contains("npm-vinex.tgz")),
        "{:#?}",
        fixture.published()
    );
    // NPM_PUBLISH_INTERVAL_S=0 is honoured: the default (10 s) would take
    // 20 s. Not 1 s: under the whole suite's load the run took 1.02 s once.
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}

/// M5 phase 2: `--expect` refuses any set of tarballs other than the listed
/// one, before any npm call.
#[test]
fn npm_publish_expect_refuses_another_tarball() {
    let fixture = NpmFixture::tarballs("publish-expect");
    let listed = std::fs::read_to_string(fixture.out().join("integrities.txt")).unwrap();
    let expect = fixture.dir.join("expect.txt");
    let run = |text: &str| {
        std::fs::write(&expect, text).unwrap();
        std::fs::write(fixture.dir.join("npm.log"), "").unwrap();
        let (code, out, err) = fixture.publish(&["--expect", expect.to_str().unwrap()], &[]);
        assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
        assert!(fixture.npm_calls().is_empty(), "{:#?}", fixture.npm_calls());
        err
    };
    // One integrity altered.
    let altered = listed.replacen(
        "npm-vinex-linux-x64.tgz sha512-",
        "npm-vinex-linux-x64.tgz sha512-X",
        1,
    );
    let err = run(&altered);
    assert!(err.contains("npm-vinex-linux-x64.tgz"), "{err}");
    // A tarball missing from the file.
    let without: String = listed
        .lines()
        .filter(|l| !l.starts_with("npm-vinex-darwin-x64.tgz "))
        .map(|l| format!("{l}\n"))
        .collect();
    let err = run(&without);
    assert!(err.contains("npm-vinex-darwin-x64.tgz is not in"), "{err}");
    // A listed name missing from the directory.
    let extra = format!("{listed}npm-vinex-freebsd-x64.tgz sha512-AAAA\n");
    let err = run(&extra);
    assert!(
        err.contains("npm-vinex-freebsd-x64.tgz, listed in"),
        "{err}"
    );
    // The file as made: published.
    std::fs::write(&expect, &listed).unwrap();
    let (code, out, err) = fixture.publish(&["--expect", expect.to_str().unwrap()], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
}

/// M5 phase 2: a tarball of another version stops the script before any
/// publish.
#[test]
fn npm_publish_refuses_a_version_mismatch() {
    let fixture = NpmFixture::tarballs("publish-version");
    let out = fixture.out();
    let (code, stdout, err) = fixture.script(
        "npm-publish.sh",
        &[out.as_os_str(), "0.1.0-alpha.2".as_ref(), "alpha".as_ref()],
        &[("NPM_PUBLISH_TRIES", "2"), ("NPM_PUBLISH_INTERVAL_S", "0")],
    );
    assert_eq!(code, Some(1), "stdout:\n{stdout}\nstderr:\n{err}");
    assert!(err.contains("not 0.1.0-alpha.2"), "{err}");
    assert!(fixture.published().is_empty());
}

/// M5 phase 2: a wrong command line is a usage error.
#[test]
fn npm_publish_exits_2_on_a_usage_error() {
    let fixture = NpmFixture::new("publish-usage");
    for args in [
        &[][..],
        &["dir", ALPHA][..],
        &["--expect"][..],
        &["dir", ALPHA, "--tag"][..],
        &["dir", "1 0", "alpha"][..],
    ] {
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
        let (code, _, err) = fixture.script("npm-publish.sh", &args, &[]);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(err.starts_with("usage: sh "), "{err}");
    }
    assert!(fixture.npm_calls().is_empty());
}

/// `python3 -I scripts/mcp-smoke.py <command>...` in a scratch directory with
/// a scratch HOME: its exit code, stdout and stderr, and how long it took.
fn mcp_smoke(
    dir: &Path,
    command: &[&std::ffi::OsStr],
) -> (Option<i32>, String, String, std::time::Duration) {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/mcp-smoke.py");
    let start = std::time::Instant::now();
    let out = Command::new("python3")
        .arg("-I")
        .arg(script)
        .args(command)
        .current_dir(dir)
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .output()
        .expect("python3 runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        start.elapsed(),
    )
}

/// M5 phase 2: the MCP smoke check passes against the real server, quickly.
#[test]
fn mcp_smoke_passes_against_the_binary() {
    let dir = scratch("mcp-smoke-pass");
    let root = dir.join("root");
    std::fs::create_dir_all(&root).unwrap();
    let (code, out, err, took) = mcp_smoke(
        &dir,
        &[
            common::binary().as_os_str(),
            "mcp".as_ref(),
            "--root".as_ref(),
            root.as_os_str(),
        ],
    );
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert!(out.starts_with("mcp-smoke: ok ("), "{out}");
    assert!(took < std::time::Duration::from_secs(3), "{took:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A fake MCP server for `mcp-smoke.py`'s failing cases; its first argument
/// picks how it misbehaves: `no-tools` (an empty tools/list), `hello` (a
/// line that isn't JSON first), `no-exit` (starts a child, as npx does,
/// writes both pids to its second argument, and ignores the end of input), `slow` (answers tools/call after
/// 500 ms and exits at once at the end of input, even before answering).
const MCP_FAKE: &str = r#"
import json, os, queue, sys, threading, time
mode = sys.argv[1]
requests = queue.Queue()
def read():
    for line in sys.stdin:
        requests.put(json.loads(line))
    if mode == "no-exit":
        return
    os._exit(0)
threading.Thread(target=read, daemon=True).start()
if mode == "no-exit":
    import subprocess
    child = subprocess.Popen(["sleep", "60"])
    with open(sys.argv[2], "w") as f:
        f.write(f"{os.getpid()} {child.pid}")
if mode == "hello":
    print("hello", flush=True)
def answer(id, result):
    print(json.dumps({"jsonrpc": "2.0", "id": id, "result": result}), flush=True)
while True:
    m = requests.get()
    method = m.get("method")
    if method == "initialize":
        answer(m["id"], {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}},
                         "serverInfo": {"name": "fake", "version": "1"}})
    elif method == "tools/list":
        answer(m["id"], {"tools": [] if mode == "no-tools" else [{"name": "vinex_eval"}]})
    elif method == "tools/call":
        if mode == "slow":
            time.sleep(0.5)
        answer(m["id"], {"isError": False, "structuredContent": {"value": {"display": "2"}},
                         "content": []})
"#;

/// Runs `mcp-smoke.py` against the fake in `mode`, in a scratch directory.
fn mcp_smoke_fake(
    mode: &str,
) -> (
    Option<i32>,
    String,
    String,
    std::time::Duration,
    std::path::PathBuf,
) {
    let dir = scratch(&format!("mcp-smoke-{mode}"));
    let fake = dir.join("fake.py");
    std::fs::write(&fake, MCP_FAKE).unwrap();
    let pid = dir.join("pid");
    let (code, out, err, took) = mcp_smoke(
        &dir,
        &[
            "python3".as_ref(),
            "-I".as_ref(),
            fake.as_os_str(),
            mode.as_ref(),
            pid.as_os_str(),
        ],
    );
    (code, out, err, took, dir)
}

/// M5 phase 2: a server without vinex_eval fails the smoke check.
#[test]
fn mcp_smoke_fails_without_vinex_eval() {
    let (code, out, err, _, dir) = mcp_smoke_fake("no-tools");
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(out.contains("vinex_eval"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// M5 phase 2: a stdout line that isn't JSON fails the smoke check.
#[test]
fn mcp_smoke_fails_on_a_non_json_line() {
    let (code, out, err, _, dir) = mcp_smoke_fake("hello");
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(out.contains("not JSON"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// M5 phase 2: a server that doesn't exit at the end of input fails the
/// smoke check after 5 s, and is stopped.
#[test]
fn mcp_smoke_fails_when_the_server_does_not_exit() {
    let (code, out, err, took, dir) = mcp_smoke_fake("no-exit");
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(out.contains("did not exit"), "{out}");
    assert!(took >= std::time::Duration::from_secs(5), "{took:?}");
    assert!(took < std::time::Duration::from_secs(8), "{took:?}");
    // Neither the fake nor its child is left (an orphan is reaped soon).
    let pids = std::fs::read_to_string(dir.join("pid")).unwrap();
    for pid in pids.split_whitespace() {
        let alive = || {
            Command::new("kill")
                .args(["-0", pid])
                .status()
                .unwrap()
                .success()
        };
        let start = std::time::Instant::now();
        while alive() && start.elapsed() < std::time::Duration::from_secs(2) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(!alive(), "pid {pid} of {pids} is still running");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// M5 phase 2: the smoke check closes stdin only after the last response:
/// a server that answers late and exits at the end of input passes.
#[test]
fn mcp_smoke_waits_before_closing() {
    let (code, out, err, _, dir) = mcp_smoke_fake("slow");
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert!(out.starts_with("mcp-smoke: ok (1 tools)"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// M5 phase 2: `--release` downloads a release's archives, checks them
/// against its sha256.sum and verifies each one's attestation, then builds
/// the packages at the tag's version.
#[test]
fn npm_packages_release_verifies_before_staging() {
    let fixture = NpmFixture::released("release-ok");
    let (code, out, err) = fixture.release(&[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let calls = fixture.gh_calls();
    assert_eq!(calls.len(), 7, "{calls:#?}");
    assert!(
        calls[0].starts_with("release download v0.1.0-alpha.1 --repo vinexhq/vinex "),
        "{}",
        calls[0]
    );
    let mut verified: Vec<String> = Vec::new();
    for call in &calls[1..] {
        let rest = call.strip_prefix("attestation verify ").expect(call);
        let (file, flags) = rest.split_once(' ').unwrap();
        assert_eq!(
            flags,
            "--repo vinexhq/vinex --signer-workflow vinexhq/vinex/.github/workflows/release.yml \
             --source-ref refs/heads/main"
        );
        verified.push(
            Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        );
    }
    verified.sort();
    let mut archives: Vec<String> = NPM_TARGETS
        .iter()
        .map(|(t, k, _)| format!("vinex-{t}.{k}"))
        .collect();
    archives.sort();
    assert_eq!(verified, archives);
    let packs = fixture.npm_calls();
    assert_eq!(
        packs.iter().filter(|c| c.contains(": pack ")).count(),
        7,
        "{packs:#?}"
    );
    for key in ["vinex", "linux-x64"] {
        let manifest = std::fs::read_to_string(fixture.staged(key).join("package.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(manifest["version"], ALPHA);
    }
    assert_eq!(
        std::fs::read_to_string(fixture.staged("linux-x64").join("bin/vinex")).unwrap(),
        "binary of x86_64-unknown-linux-musl\n"
    );
}

/// M5 phase 2: an archive whose attestation doesn't verify stops `--release`
/// before anything is packed; every archive is still checked.
#[test]
fn npm_packages_release_stops_on_a_failed_attestation() {
    let fixture = NpmFixture::released("release-attest");
    let archive = "vinex-x86_64-pc-windows-msvc.zip";
    let (code, out, err) = fixture.release(&[("GH_STUB_ATTEST_FAIL", archive)]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.contains(&format!(
            "npm-packages: the attestation of {archive} does not verify\n"
        )),
        "{err}"
    );
    assert_eq!(fixture.gh_calls().len(), 7, "{:#?}", fixture.gh_calls());
    assert!(fixture.npm_calls().is_empty(), "{:#?}", fixture.npm_calls());
    assert!(!fixture.out().join("staging").exists());
}

/// M5 phase 2: an archive that isn't the one sha256.sum names stops
/// `--release` before any attestation or `npm pack`.
#[test]
fn npm_packages_release_stops_on_a_checksum_mismatch() {
    let fixture = NpmFixture::released("release-sum");
    let archive = "vinex-aarch64-unknown-linux-musl.tar.gz";
    let (code, out, err) = fixture.release(&[("GH_STUB_CORRUPT", archive)]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        format!("npm-packages: {archive} does not match release v0.1.0-alpha.1's sha256.sum\n")
    );
    assert_eq!(fixture.gh_calls().len(), 1, "{:#?}", fixture.gh_calls());
    assert!(fixture.npm_calls().is_empty(), "{:#?}", fixture.npm_calls());
    assert!(!fixture.out().join("staging").exists());
}

/// M5 phase 2: `--release` takes a release tag.
#[test]
fn npm_packages_release_exits_2_on_a_malformed_tag() {
    let fixture = NpmFixture::released("release-usage");
    for tag in ["0.1.0-alpha.1", "v1", "v0.1.0;x", "v"] {
        let (code, _, err) = fixture.script(
            "npm-packages.sh",
            &["--release".as_ref(), tag.as_ref(), "out".as_ref()],
            &[],
        );
        assert_eq!(code, Some(2), "{tag}: {err}");
        assert!(err.starts_with("usage: sh "), "{err}");
    }
    assert!(fixture.gh_calls().is_empty());
}

/// The npm launcher hint for a missing platform package (M5 design §1.5),
/// for this version: what `npm-check.sh omit-optional` also pins.
fn launcher_missing_lines(key: &str) -> String {
    format!(
        "error[path]: the package @vinexhq/vinex-{key}@{ALPHA} is missing; vinex needs it to run on this platform\n  \
         hint: npm install @vinexhq/vinex@{ALPHA} --include=optional; with npx, delete the _npx directory in npm's cache \
         (the directory `npm config get cache` prints), then run the npx command again\n"
    )
}

/// This host's npm platform key, as the launcher computes it.
fn node_key() -> String {
    let out = Command::new("node")
        .args(["-p", "process.platform + '-' + process.arch"])
        .output()
        .expect("node runs (a missing tool fails, never skips)");
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

impl NpmFixture {
    /// An install of the staged @vinexhq/vinex under `<dir>/app/node_modules`, with
    /// this host's platform package holding `binary` (a shell script) as its
    /// `bin/vinex`, or without it.
    fn installed(&self, binary: Option<&str>) -> std::path::PathBuf {
        let (code, out, err) = self.packages();
        assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
        let modules = self.dir.join("app").join("node_modules");
        let vinex = modules.join("@vinexhq").join("vinex");
        std::fs::create_dir_all(vinex.join("bin")).unwrap();
        for f in ["package.json", "bin/vinex.js"] {
            std::fs::copy(self.staged("vinex").join(f), vinex.join(f)).unwrap();
        }
        if let Some(binary) = binary {
            let key = node_key();
            let platform = modules.join("@vinexhq").join(format!("vinex-{key}"));
            std::fs::create_dir_all(platform.join("bin")).unwrap();
            std::fs::write(
                platform.join("package.json"),
                format!(r#"{{"name": "@vinexhq/vinex-{key}", "version": "{ALPHA}"}}"#),
            )
            .unwrap();
            let bin = platform.join("bin").join("vinex");
            std::fs::write(&bin, binary).unwrap();
            assert!(Command::new("chmod")
                .arg("755")
                .arg(&bin)
                .status()
                .unwrap()
                .success());
        }
        vinex.join("bin").join("vinex.js")
    }
}

/// M5 phase 2 (review S1): without its platform package, the launcher exits
/// 2 with the two lines, whose hint works on npm 10, 11 and 12.
#[test]
fn npm_launcher_names_the_missing_package() {
    let fixture = NpmFixture::new("launcher-missing");
    let launcher = fixture.installed(None);
    let out = Command::new("node")
        .arg(&launcher)
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        launcher_missing_lines(&node_key())
    );
}

/// M5 phase 2 (review S2, design D9): alpha.1 has no `mcp` command, so its
/// main package says the MCP server arrives in alpha.2; later versions name
/// it.
#[test]
fn npm_packages_says_alpha1_has_no_mcp_server() {
    let fixture = NpmFixture::new("alpha1-text");
    let (distrib, out) = (fixture.distrib(), fixture.out());
    for (version, mcp) in [(ALPHA, false), ("0.1.0-alpha.2", true)] {
        let (code, stdout, err) = fixture.script(
            "npm-packages.sh",
            &[distrib.as_os_str(), version.as_ref(), out.as_os_str()],
            &[],
        );
        assert_eq!(code, Some(0), "stdout:\n{stdout}\nstderr:\n{err}");
        let manifest =
            std::fs::read_to_string(fixture.staged("vinex").join("package.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        let description = manifest["description"].as_str().unwrap();
        let readme = std::fs::read_to_string(fixture.staged("vinex").join("README.md")).unwrap();
        // Every npm spec names the main package as published (design D8).
        for (k, _) in readme.match_indices("vinex@") {
            assert!(readme[..k].ends_with("@vinexhq/"), "{readme}");
        }
        assert!(
            readme.contains(&format!("npm install -g @vinexhq/vinex@{version}\n")),
            "{readme}"
        );
        if mcp {
            assert!(
                description.ends_with("a CLI and MCP server for agents"),
                "{description}"
            );
            assert!(
                readme.contains(&format!("npx -y @vinexhq/vinex@{version} mcp --root .")),
                "{readme}"
            );
            assert!(!readme.contains("alpha.2 adds"), "{readme}");
        } else {
            assert!(
                description.ends_with("a CLI; its MCP server arrives in 0.1.0-alpha.2"),
                "{description}"
            );
            assert!(
                readme.contains(
                    "This version has no MCP server: `vinex mcp` arrives in 0.1.0-alpha.2."
                ),
                "{readme}"
            );
            assert!(!readme.contains(" mcp --root"), "{readme}");
        }
    }
}

/// The main package is @vinexhq/vinex (design D8, 2026-12-17): from alpha.2
/// the platform packages point to it. alpha.1's six are on npm already, so
/// their text stays as published, byte for byte (the unscoped `vinex` they
/// name was never published).
#[test]
fn npm_platform_packages_name_the_main_package_after_alpha1() {
    let fixture = NpmFixture::new("platform-text");
    let (distrib, out) = (fixture.distrib(), fixture.out());
    for (version, main) in [(ALPHA, "`vinex`"), ("0.1.0-alpha.2", "`@vinexhq/vinex`")] {
        let (code, stdout, err) = fixture.script(
            "npm-packages.sh",
            &[distrib.as_os_str(), version.as_ref(), out.as_os_str()],
            &[],
        );
        assert_eq!(code, Some(0), "stdout:\n{stdout}\nstderr:\n{err}");
        let package = if version == ALPHA {
            "the vinex package"
        } else {
            "the @vinexhq/vinex package"
        };
        let manifest =
            std::fs::read_to_string(fixture.staged("linux-arm64").join("package.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(
            manifest["description"],
            format!("The vinex binary for Linux arm64; installed by {package}")
        );
        let readme =
            std::fs::read_to_string(fixture.staged("linux-arm64").join("README.md")).unwrap();
        assert_eq!(
            readme,
            format!(
                "# @vinexhq/vinex-linux-arm64\n\nThe vinex binary for Linux arm64. \
                 Install {main} instead: https://github.com/vinexhq/vinex\n"
            )
        );
    }
}

/// M5 phase 2 (review S4): a relative directory (`out`, no slash) reaches
/// `npm publish` as an absolute path. npm reads `out/npm-vinex.tgz` as the
/// GitHub repository `out/npm-vinex.tgz`, not as a file.
#[test]
fn npm_publish_passes_npm_an_absolute_tarball_path() {
    let fixture = NpmFixture::tarballs("publish-relative");
    let (code, out, err) = fixture.script(
        "npm-publish.sh",
        &["out".as_ref(), ALPHA.as_ref(), "alpha".as_ref()],
        &[("NPM_PUBLISH_INTERVAL_S", "0")],
    );
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let published = fixture.published();
    assert_eq!(published.len(), 7, "{published:#?}");
    let out_dir = std::fs::canonicalize(fixture.out()).unwrap();
    for call in &published {
        let tarball = Path::new(call.split(' ').next().unwrap());
        assert!(tarball.is_absolute(), "{call}");
        assert_eq!(
            std::fs::canonicalize(tarball.parent().unwrap()).unwrap(),
            out_dir,
            "{call}"
        );
    }
}

/// M5 phase 2 (review S5): @vinexhq/vinex taken by someone else stops the
/// script before any publish: the six platform versions are never burnt
/// for a main package that can't follow.
#[test]
fn npm_publish_refuses_a_vinex_owned_by_someone_else() {
    let fixture = NpmFixture::tarballs("publish-taken");
    let env = [
        ("NPM_STUB_TAKEN", "1"),
        (
            "NPM_STUB_OWNERS",
            "mallory <mallory@example.com>\nmal2 <m2@example.com>",
        ),
    ];
    let (code, out, err) = fixture.publish(&[], &env);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(fixture.published().is_empty(), "{:#?}", fixture.published());
    assert_eq!(
        err,
        "npm-publish: the package @vinexhq/vinex exists and ci is not one of its owners (mallory, mal2); nothing was published\n"
    );
}

/// M5 phase 2 (review S5): @vinexhq/vinex existing and ours (a re-run, or a
/// later release) goes on.
#[test]
fn npm_publish_goes_on_when_vinex_is_ours() {
    let fixture = NpmFixture::tarballs("publish-ours");
    let env = [
        ("NPM_STUB_TAKEN", "1"),
        (
            "NPM_STUB_OWNERS",
            "someone <s@example.com>\nci <ci@example.com>",
        ),
    ];
    let (code, out, err) = fixture.publish(&[], &env);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(fixture.published().len(), 7);
    assert!(
        out.starts_with("@vinexhq/vinex exists; ci is one of its owners\n"),
        "{out}"
    );
    // The main package's name, asked about as it is published (design D8):
    // never the unscoped `vinex`, which npm refuses as too similar to others.
    let calls = fixture.npm_calls();
    let asked: Vec<&str> = calls
        .iter()
        .filter_map(|c| c.split_once(": ").map(|(_, args)| args))
        .filter(|args| args.ends_with(" name") || args.starts_with("owner ls "))
        .collect();
    assert_eq!(
        asked,
        ["view @vinexhq/vinex name", "owner ls @vinexhq/vinex"],
        "{calls:#?}"
    );
}

/// M5 phase 2 (review N2): a tarball under another package's name stops the
/// script before any npm call, not after the packages before it.
#[test]
fn npm_publish_refuses_a_misnamed_tarball_before_any_publish() {
    let fixture = NpmFixture::tarballs("publish-swapped");
    let out = fixture.out();
    let (x64, arm64) = (
        out.join("npm-vinex-linux-x64.tgz"),
        out.join("npm-vinex-linux-arm64.tgz"),
    );
    std::fs::rename(&x64, out.join("swap")).unwrap();
    std::fs::rename(&arm64, &x64).unwrap();
    std::fs::rename(out.join("swap"), &arm64).unwrap();
    let (code, stdout, err) = fixture.publish(&[], &[]);
    assert_eq!(code, Some(1), "stdout:\n{stdout}\nstderr:\n{err}");
    assert_eq!(
        err,
        "npm-publish: npm-vinex-linux-x64.tgz is not @vinexhq/vinex-linux-x64\n"
    );
    assert!(fixture.npm_calls().is_empty(), "{:#?}", fixture.npm_calls());
}

/// M5 phase 2 (review N1): a binary ended by SIGUSR1 doesn't make the
/// launcher raise it on itself, which would open Node's inspector; the
/// launcher exits 128 + the signal's number at once.
#[test]
fn npm_launcher_exits_at_once_after_sigusr1() {
    let fixture = NpmFixture::new("launcher-usr1");
    let launcher = fixture.installed(Some("#!/bin/sh\nkill -USR1 $$\n"));
    let usr1 = Command::new("sh")
        .args(["-c", "kill -l USR1 2>/dev/null || echo 10"])
        .output()
        .unwrap();
    let number: i32 = String::from_utf8_lossy(&usr1.stdout)
        .trim()
        .parse()
        .unwrap_or(10);
    let start = std::time::Instant::now();
    let out = Command::new("node")
        .arg(&launcher)
        .arg("--version")
        .output()
        .unwrap();
    let took = start.elapsed();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("Debugger"), "{stderr}");
    assert_eq!(out.status.code(), Some(128 + number), "{stderr}");
    assert!(took < std::time::Duration::from_millis(900), "{took:?}");
}

impl NpmFixture {
    /// The seven tarballs of `version` in `out/`, and the stub `gh` in
    /// `bin/`; the stubs' logs emptied.
    fn release_tarballs(name: &str, version: &str) -> NpmFixture {
        let fixture = NpmFixture::new(name);
        let (distrib, out) = (fixture.distrib(), fixture.out());
        let (code, stdout, err) = fixture.script(
            "npm-packages.sh",
            &[distrib.as_os_str(), version.as_ref(), out.as_os_str()],
            &[],
        );
        assert_eq!(code, Some(0), "stdout:\n{stdout}\nstderr:\n{err}");
        // `--pattern '*.tgz'` downloads the tarballs only: release.yml
        // keeps integrities.txt in its log.
        std::fs::remove_dir_all(out.join("staging")).unwrap();
        std::fs::remove_file(out.join("integrities.txt")).unwrap();
        let gh = fixture.dir.join("bin").join("gh");
        std::fs::write(&gh, GH_STUB).unwrap();
        let chmod = Command::new("chmod").arg("+x").arg(&gh).status();
        assert!(chmod.expect("chmod runs").success());
        std::fs::write(fixture.dir.join("npm.log"), "").unwrap();
        std::fs::write(fixture.dir.join("gh.log"), "").unwrap();
        fixture
    }

    /// `sh scripts/npm-release.sh out <version>`.
    fn npm_release(&self, version: &str, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
        let out = self.out();
        let mut env = env.to_vec();
        env.push(("NPM_PUBLISH_INTERVAL_S", "0"));
        self.script("npm-release.sh", &[out.as_os_str(), version.as_ref()], &env)
    }

    /// The tarballs `gh attestation verify` was asked about, with their flags.
    fn attestations(&self) -> Vec<String> {
        self.gh_calls()
            .into_iter()
            .filter_map(|c| c.strip_prefix("attestation verify ").map(str::to_owned))
            .collect()
    }
}

/// The seven tarballs' names.
fn npm_tarballs() -> Vec<String> {
    let mut all: Vec<String> = NPM_PLATFORMS.iter().map(|p| npm_asset(p)).collect();
    all.push("npm-vinex.tgz".into());
    all
}

/// `gh attestation verify`'s flags for a tarball release.yml made on main.
const NPM_ATTESTATION_FLAGS: &str = "--repo vinexhq/vinex \
--signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main";

/// M5 phase 4: every tarball's attestation is verified, then the seven
/// packages are published under `alpha` (a stable version is on npm).
#[test]
fn npm_release_publishes_with_the_alpha_tag_after_verifying_every_tarball() {
    let fixture = NpmFixture::release_tarballs("release-alpha", ALPHA);
    let (code, out, err) = fixture.npm_release(ALPHA, &[("NPM_STUB_VERSIONS", "0.0.1")]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let mut verified = fixture.attestations();
    verified.sort();
    let mut expected: Vec<String> = npm_tarballs()
        .iter()
        .map(|t| {
            format!(
                "{} {NPM_ATTESTATION_FLAGS}",
                fixture.out().join(t).display()
            )
        })
        .collect();
    expected.sort();
    assert_eq!(verified, expected);
    let published = fixture.published();
    assert_eq!(published.len(), 7, "{published:?}");
    assert!(
        published
            .iter()
            .all(|p| p.ends_with(" --tag alpha --access public")),
        "{published:?}"
    );
}

/// While @vinexhq/vinex has no stable version on npm, a prerelease is
/// published under `latest`, so `npx -y @vinexhq/vinex` runs the newest one.
#[test]
fn npm_release_publishes_a_prerelease_as_latest_before_any_stable_version() {
    let fixture = NpmFixture::release_tarballs("release-first-latest", ALPHA);
    let env = [("NPM_STUB_VERSIONS", "0.1.0-alpha.0")];
    let (code, out, err) = fixture.npm_release(ALPHA, &env);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let published = fixture.published();
    assert_eq!(published.len(), 7, "{published:?}");
    assert!(
        published
            .iter()
            .all(|p| p.ends_with(" --tag latest --access public")),
        "{published:?}"
    );
}

/// A first publish (@vinexhq/vinex is E404) is a prerelease's `latest`;
/// a registry that can't list the versions stops the release before any
/// publish.
#[test]
fn npm_release_asks_the_registry_for_stable_versions_before_publishing() {
    let fixture = NpmFixture::release_tarballs("release-first-e404", ALPHA);
    let (code, out, err) = fixture.npm_release(ALPHA, &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let published = fixture.published();
    assert_eq!(published.len(), 7, "{published:?}");
    assert!(
        published
            .iter()
            .all(|p| p.ends_with(" --tag latest --access public")),
        "{published:?}"
    );
    let fixture = NpmFixture::release_tarballs("release-versions-down", ALPHA);
    let (code, out, err) = fixture.npm_release(ALPHA, &[("NPM_STUB_VIEW", "error")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.contains("ETIMEDOUT") && err.contains("versions"),
        "{err}"
    );
    assert!(fixture.published().is_empty());
}

/// M5 phase 4: trusted publishing has no login (`npm whoami` fails): an
/// existing @vinexhq/vinex must share an owner with the platform packages instead,
/// or nothing is published.
#[test]
fn npm_release_checks_the_owners_of_vinex_without_a_login() {
    let fixture = NpmFixture::release_tarballs("release-owners", ALPHA);
    let env = [("NPM_STUB_TAKEN", "1"), ("NPM_STUB_NO_LOGIN", "1")];
    let (code, out, err) = fixture.npm_release(ALPHA, &env);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(fixture.published().len(), 7);
    let fixture = NpmFixture::release_tarballs("release-squatted", ALPHA);
    let env = [
        ("NPM_STUB_TAKEN", "1"),
        ("NPM_STUB_NO_LOGIN", "1"),
        ("NPM_STUB_OWNERS", "mallory <mallory@example.com>"),
    ];
    let (code, out, err) = fixture.npm_release(ALPHA, &env);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.contains("mallory") && err.contains("ci"), "{err}");
    assert!(fixture.published().is_empty());
}

/// M5 phase 4: `-rc.N` is published under `next` (a stable version is on
/// npm), a release under `latest`.
#[test]
fn npm_release_maps_rc_to_next_and_a_release_to_latest() {
    for (version, tag) in [("0.1.0-rc.2", "next"), ("0.1.0", "latest")] {
        let fixture = NpmFixture::release_tarballs(&format!("release-{tag}"), version);
        let (code, out, err) = fixture.npm_release(version, &[("NPM_STUB_VERSIONS", "0.0.1")]);
        assert_eq!(code, Some(0), "{version}: stdout:\n{out}\nstderr:\n{err}");
        let published = fixture.published();
        assert_eq!(published.len(), 7, "{published:?}");
        let suffix = format!(" --tag {tag} --access public");
        assert!(
            published.iter().all(|p| p.ends_with(&suffix)),
            "{published:?}"
        );
    }
}

/// M5 phase 4: a prerelease other than alpha and rc has no dist-tag: a
/// usage error, before anything is verified or published.
#[test]
fn npm_release_refuses_an_unknown_prerelease() {
    let fixture = NpmFixture::release_tarballs("release-beta", ALPHA);
    for version in ["0.1.0-beta.1", "0.1.0-alpha", "0.1.0-rc.1.2", "v0.1.0"] {
        let (code, _, err) = fixture.npm_release(version, &[]);
        assert_eq!(code, Some(2), "{version}: {err}");
    }
    assert!(fixture.gh_calls().is_empty() && fixture.npm_calls().is_empty());
}

/// M5 phase 4: one attestation that doesn't verify stops the release
/// before npm is called at all.
#[test]
fn npm_release_stops_before_publishing_when_an_attestation_fails() {
    let fixture = NpmFixture::release_tarballs("release-attest", ALPHA);
    let env = [("GH_STUB_ATTEST_FAIL", "npm-vinex-linux-x64.tgz")];
    let (code, out, err) = fixture.npm_release(ALPHA, &env);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.contains("npm-vinex-linux-x64.tgz"), "{err}");
    assert!(fixture.npm_calls().is_empty(), "{:?}", fixture.npm_calls());
}

/// M5 phase 4: exactly the seven tarballs: one missing, or one more, and
/// nothing is verified or published.
#[test]
fn npm_release_refuses_a_missing_or_extra_tarball() {
    let fixture = NpmFixture::release_tarballs("release-set", ALPHA);
    let gone = fixture.out().join("npm-vinex-win32-arm64.tgz");
    let kept = fixture.dir.join("kept.tgz");
    std::fs::rename(&gone, &kept).unwrap();
    let (code, _, err) = fixture.npm_release(ALPHA, &[]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("npm-vinex-win32-arm64.tgz"), "{err}");
    std::fs::rename(&kept, &gone).unwrap();
    std::fs::write(fixture.out().join("npm-vinex-freebsd-x64.tgz"), "x").unwrap();
    let (code, _, err) = fixture.npm_release(ALPHA, &[]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("npm-vinex-freebsd-x64.tgz"), "{err}");
    assert!(fixture.gh_calls().is_empty() && fixture.npm_calls().is_empty());
}

/// M5 phase 4: trusted publishing needs npm 11.5.1 or later.
#[test]
fn npm_release_refuses_npm_older_than_11_5_1() {
    let fixture = NpmFixture::release_tarballs("release-npm", ALPHA);
    for old in ["11.5.0", "10.9.2", "9.99.99"] {
        let (code, _, err) = fixture.npm_release(ALPHA, &[("NPM_STUB_VERSION", old)]);
        assert_eq!(code, Some(1), "{old}: {err}");
        assert!(err.contains(old), "{err}");
        assert!(fixture.published().is_empty());
    }
    let (code, out, err) = fixture.npm_release(ALPHA, &[("NPM_STUB_VERSION", "11.5.1")]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
}

/// The stubs `verify-npm.sh` runs: `npx` and `npm`, each logging its calls
/// (with the npm cache it was given), their output chosen by variables.
const VERIFY_NPX_STUB: &str = r#"#!/bin/sh
printf 'npx %s (cache %s)\n' "$*" "${npm_config_cache:-}" >>"$VERIFY_STUB_LOG"
if [ -n "${NPX_STUB_FAIL:-}" ]; then
    echo "npm error code E404" >&2
    exit 1
fi
echo "${NPX_STUB_OUT:-vinex 0.1.0-alpha.2}"
"#;

const VERIFY_NPM_STUB: &str = r#"#!/bin/sh
printf 'npm %s (in %s, cache %s)\n' "$*" "$(pwd)" "${npm_config_cache:-}" >>"$VERIFY_STUB_LOG"
case "$1 ${2:-}" in
"init -y") echo '{"name": "scratch"}' >package.json ;;
"install --save-exact") echo "added 2 packages in 1s" ;;
"audit signatures")
    if [ -n "${NPM_STUB_AUDIT:-}" ]; then
        printf '%b\n' "$NPM_STUB_AUDIT"
    else
        printf 'audited 2 packages in 1s\n\n2 packages have verified registry signatures\n\n2 packages have verified attestations\n'
    fi
    exit "${NPM_STUB_AUDIT_EXIT:-0}"
    ;;
*)
    echo "npm stub: unexpected call: $*" >&2
    exit 3
    ;;
esac
"#;

/// `sh scripts/verify-npm.sh <args>` with the stubs first on `PATH`: its
/// exit code, stdout, stderr, and the stubs' calls.
fn verify_npm(
    name: &str,
    args: &[&str],
    env: &[(&str, &str)],
) -> (Option<i32>, String, String, Vec<String>) {
    let dir = scratch(&format!("verify-npm-{name}"));
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for (stub, text) in [("npx", VERIFY_NPX_STUB), ("npm", VERIFY_NPM_STUB)] {
        std::fs::write(bin.join(stub), text).unwrap();
        let chmod = Command::new("chmod").arg("+x").arg(bin.join(stub)).status();
        assert!(chmod.expect("chmod runs").success());
    }
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let log = dir.join("stub.log");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let mut command = isolated("sh");
    command
        .arg(root.join("scripts").join("verify-npm.sh"))
        .args(args)
        .current_dir(&dir)
        .env(
            "PATH",
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env("HOME", &home)
        .env("TMPDIR", &tmp)
        .env("VERIFY_STUB_LOG", &log)
        .env_remove("npm_config_cache");
    for (k, v) in env {
        command.env(k, v);
    }
    let out = command.output().expect("sh runs");
    let calls = std::fs::read_to_string(&log)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        calls,
    )
}

/// M5 phase 4: `npx` prints the version, from a scratch cache; then a
/// scratch project's install has every package's signature and attestation
/// verified.
#[test]
fn verify_npm_passes_when_version_signatures_and_attestations_check_out() {
    let (code, out, err, calls) = verify_npm("passes", &["0.1.0-alpha.2"], &[]);
    assert_eq!(
        code,
        Some(0),
        "stdout:\n{out}\nstderr:\n{err}\ncalls: {calls:?}"
    );
    let npx = calls
        .iter()
        .find(|c| c.starts_with("npx "))
        .expect("npx ran");
    assert!(
        npx.starts_with("npx -y @vinexhq/vinex@0.1.0-alpha.2 --version (cache "),
        "{npx}"
    );
    assert!(!npx.ends_with("(cache )"), "a scratch npm cache: {npx}");
    let npm: Vec<&str> = calls
        .iter()
        .filter_map(|c| c.strip_prefix("npm "))
        .map(|c| c.split(" (in ").next().unwrap_or(c))
        .collect();
    assert_eq!(
        npm,
        [
            "init -y",
            "install --save-exact @vinexhq/vinex@0.1.0-alpha.2",
            "audit signatures"
        ]
    );
}

/// M5 phase 4: `npx` printing another version fails.
#[test]
fn verify_npm_fails_on_a_wrong_version() {
    let env = [("NPX_STUB_OUT", "vinex 0.1.0-alpha.1")];
    let (code, _, err, _) = verify_npm("wrong-version", &["0.1.0-alpha.2"], &env);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("vinex 0.1.0-alpha.1"), "{err}");
}

/// M5 phase 4: a package without a verified attestation, or one whose
/// signature or attestation is missing or invalid, fails, even when
/// `npm audit signatures` itself exits 0.
#[test]
fn verify_npm_fails_when_an_attestation_is_missing() {
    for audit in [
        "audited 2 packages in 1s\\n\\n2 packages have verified registry signatures\\n\\n1 package has a verified attestation",
        "audited 2 packages in 1s\\n\\n2 packages have verified registry signatures",
        "audited 2 packages in 1s\\n\\n2 packages have verified registry signatures\\n\\n2 packages have verified attestations\\n\\n1 package has a missing attestation",
        "audited 2 packages in 1s\\n\\n1 package has a verified registry signature\\n\\n2 packages have verified attestations",
        "audited 1 package in 1s\\n\\n1 package has a verified registry signature\\n\\n1 package has a verified attestation",
    ] {
        let env = [("NPM_STUB_AUDIT", audit)];
        let (code, out, err, _) = verify_npm("attestation", &["0.1.0-alpha.2"], &env);
        assert_eq!(code, Some(1), "{audit}: stdout:\n{out}\nstderr:\n{err}");
    }
    let env = [("NPM_STUB_AUDIT_EXIT", "1")];
    let (code, _, err, _) = verify_npm("audit-exit", &["0.1.0-alpha.2"], &env);
    assert_eq!(code, Some(1), "{err}");
}

/// M5 phase 4: `npx` failing (the version isn't installable) fails.
#[test]
fn verify_npm_fails_when_npx_fails() {
    let env = [("NPX_STUB_FAIL", "1")];
    let (code, _, err, calls) = verify_npm("npx-fails", &["0.1.0-alpha.2"], &env);
    assert_eq!(code, Some(1), "{err}");
    assert!(
        err.contains("npx -y @vinexhq/vinex@0.1.0-alpha.2 --version failed"),
        "{err}"
    );
    assert!(!calls.iter().any(|c| c.starts_with("npm ")), "{calls:?}");
}

/// M5 phase 4: a usage error without a version, or with something else.
#[test]
fn verify_npm_exits_2_without_a_version() {
    for args in [&[][..], &[""], &["0.1.0", "extra"], &["latest; rm"]] {
        let (code, _, err, calls) = verify_npm("usage", args, &[]);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(calls.is_empty(), "{calls:?}");
    }
}

/// The six archives and the source tarball of a release, in the order
/// dist's `sha256.sum` lists them in the Homebrew fixtures.
const BREW_SUMMED: [&str; 7] = [
    "vinex-aarch64-apple-darwin.tar.gz",
    "vinex-x86_64-apple-darwin.tar.gz",
    "vinex-aarch64-unknown-linux-musl.tar.gz",
    "vinex-x86_64-unknown-linux-musl.tar.gz",
    "vinex-aarch64-pc-windows-msvc.zip",
    "vinex-x86_64-pc-windows-msvc.zip",
    "source.tar.gz",
];

/// The fixture digest of `name` in the Homebrew fixtures: 64 lowercase hex
/// digits, letters among them, different for each file.
fn brew_digest(name: &str) -> String {
    let i = BREW_SUMMED.iter().position(|n| *n == name).unwrap();
    format!(
        "{}{}",
        "abcdef9"[i..=i].repeat(32),
        "0123456789abcdef".repeat(2)
    )
}

/// A `sha256.sum` as dist 0.34 writes it: `<digest> *<name>` lines for
/// `names`, then an empty line.
fn brew_sums(names: &[&str]) -> String {
    let mut text: String = names
        .iter()
        .map(|n| format!("{} *{n}\n", brew_digest(n)))
        .collect();
    text.push('\n');
    text
}

/// The formula `homebrew-formula.sh` writes for `version`, its archives
/// under `base`, with the fixture digests (M5 phase 6, "the formula,
/// exactly").
fn brew_formula(version: &str, base: &str) -> String {
    let d = brew_digest;
    format!(
        r##"# Generated by scripts/homebrew-formula.sh for vinex {version}. Do not edit:
# each release's attested vinex.rb replaces this file.
class Vinex < Formula
  desc "Plain-text, reactive calculations with exact arithmetic, units and currencies"
  homepage "https://github.com/vinexhq/vinex"
  version "{version}"
  license any_of: ["MIT", "Apache-2.0"]

  on_macos do
    on_arm do
      url "{base}/vinex-aarch64-apple-darwin.tar.gz"
      sha256 "{}"
    end
    on_intel do
      url "{base}/vinex-x86_64-apple-darwin.tar.gz"
      sha256 "{}"
    end
  end

  on_linux do
    on_arm do
      url "{base}/vinex-aarch64-unknown-linux-musl.tar.gz"
      sha256 "{}"
    end
    on_intel do
      url "{base}/vinex-x86_64-unknown-linux-musl.tar.gz"
      sha256 "{}"
    end
  end

  def install
    bin.install "vinex"
    prefix.install "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-NOTICES.txt"
  end

  test do
    assert_equal "vinex #{{version}}", shell_output("#{{bin}}/vinex --version").strip
    assert_equal "2", shell_output("#{{bin}}/vinex eval '1 + 1'").strip
  end
end
"##,
        d("vinex-aarch64-apple-darwin.tar.gz"),
        d("vinex-x86_64-apple-darwin.tar.gz"),
        d("vinex-aarch64-unknown-linux-musl.tar.gz"),
        d("vinex-x86_64-unknown-linux-musl.tar.gz"),
    )
}

/// The base URL of a release's assets on GitHub.
fn github_base(version: &str) -> String {
    format!("https://github.com/vinexhq/vinex/releases/download/v{version}")
}

/// `sh scripts/homebrew-formula.sh <args>` with a scratch `HOME`, `TMPDIR`
/// and working directory holding `sha256.sum` (`sums`): its exit code,
/// stdout and stderr. `{sums}` in an argument is that file's path.
fn homebrew_formula(name: &str, sums: &str, args: &[&str]) -> (Option<i32>, String, String) {
    let dir = scratch(&format!("brew-formula-{name}"));
    let home = dir.join("home");
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&tmp).unwrap();
    let file = dir.join("sha256.sum");
    std::fs::write(&file, sums).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = isolated("sh")
        .arg(root.join("scripts/homebrew-formula.sh"))
        .args(
            args.iter()
                .map(|a| a.replace("{sums}", &file.display().to_string())),
        )
        .current_dir(&dir)
        .env("HOME", &home)
        .env("TMPDIR", &tmp)
        .output()
        .expect("sh runs");
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// M5 phase 6 (brew-1): the release formula, byte for byte, from dist's
/// `sha256.sum`, with the GitHub release as the base.
#[test]
fn homebrew_formula_writes_the_release_formula() {
    let (code, out, err) = homebrew_formula(
        "release",
        &brew_sums(&BREW_SUMMED),
        &["0.1.0-alpha.2", "{sums}"],
    );
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(err, "");
    assert_eq!(
        out,
        brew_formula("0.1.0-alpha.2", &github_base("0.1.0-alpha.2"))
    );
}

/// M5 phase 6 (brew-1): with a `<base-url>` (brew-check's local server),
/// only the four `url` lines' prefix changes.
#[test]
fn homebrew_formula_with_a_base_url_changes_only_the_url_prefix() {
    let sums = brew_sums(&BREW_SUMMED);
    let local = "http://127.0.0.1:8000";
    let (code, out, err) = homebrew_formula("local", &sums, &["0.1.0-alpha.2", "{sums}", local]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(err, "");
    let github = github_base("0.1.0-alpha.2");
    let release = brew_formula("0.1.0-alpha.2", &github);
    assert_eq!(out.replace(local, &github), release);
    let differ = out
        .lines()
        .zip(release.lines())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(out.lines().count(), release.lines().count());
    assert_eq!(differ, 4, "{out}");
}

/// M5 phase 6 (brew-1): an archive without a line in `sha256.sum` is named,
/// and no formula is written.
#[test]
fn homebrew_formula_names_an_archive_missing_from_sha256_sum() {
    let names: Vec<&str> = BREW_SUMMED
        .into_iter()
        .filter(|n| *n != "vinex-x86_64-apple-darwin.tar.gz")
        .collect();
    let (code, out, err) =
        homebrew_formula("missing", &brew_sums(&names), &["0.1.0-alpha.2", "{sums}"]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "sha256.sum: no line for vinex-x86_64-apple-darwin.tar.gz\n"
    );
    assert_eq!(out, "");
}

/// M5 phase 6 (brew-1): an archive listed twice, or with a digest that isn't
/// 64 lowercase hex digits, is named; no formula is written.
#[test]
fn homebrew_formula_refuses_a_duplicated_or_malformed_line() {
    let good = brew_sums(&BREW_SUMMED);
    let twice = format!(
        "{good}{} *vinex-aarch64-unknown-linux-musl.tar.gz\n",
        brew_digest("source.tar.gz")
    );
    let short = good.replace(
        &format!(
            "{} *vinex-x86_64-unknown-linux-musl.tar.gz",
            brew_digest("vinex-x86_64-unknown-linux-musl.tar.gz")
        ),
        &format!(
            "{} *vinex-x86_64-unknown-linux-musl.tar.gz",
            &brew_digest("vinex-x86_64-unknown-linux-musl.tar.gz")[1..]
        ),
    );
    let upper = good.replace(
        &brew_digest("vinex-aarch64-apple-darwin.tar.gz"),
        &brew_digest("vinex-aarch64-apple-darwin.tar.gz").to_uppercase(),
    );
    for (name, sums, expected) in [
        (
            "twice",
            twice,
            "sha256.sum: more than one line for vinex-aarch64-unknown-linux-musl.tar.gz\n",
        ),
        (
            "short",
            short,
            "sha256.sum: malformed line for vinex-x86_64-unknown-linux-musl.tar.gz\n",
        ),
        (
            "upper",
            upper,
            "sha256.sum: malformed line for vinex-aarch64-apple-darwin.tar.gz\n",
        ),
    ] {
        let (code, out, err) = homebrew_formula(name, &sums, &["0.1.0-alpha.2", "{sums}"]);
        assert_eq!(code, Some(1), "{name}: stdout:\n{out}\nstderr:\n{err}");
        assert_eq!(err, expected, "{name}");
        assert_eq!(out, "", "{name}");
    }
}

/// M5 phase 6 (brew-1): a version that isn't `X.Y.Z[-pre]`, a missing or
/// extra argument, and a base URL ending in `/` (or one that isn't a plain
/// http(s) URL: it is written into Ruby strings) are usage errors.
#[test]
fn homebrew_formula_exits_2_on_a_bad_version_or_usage() {
    let sums = brew_sums(&BREW_SUMMED);
    for args in [
        &["0.1", "{sums}"][..],
        &["v0.1.0", "{sums}"],
        &["0.1.0-alpha.2\"", "{sums}"],
        &["0.1.0-", "{sums}"],
        &["0.1.0-alpha.2"],
        &[],
        &["0.1.0-alpha.2", "{sums}", "http://127.0.0.1:8000/"],
        &["0.1.0-alpha.2", "{sums}", "http://127.0.0.1:8000/\"#{x}"],
        &["0.1.0-alpha.2", "{sums}", "file:///tmp"],
        &["0.1.0-alpha.2", "{sums}", "http://127.0.0.1:8000", "extra"],
    ] {
        let (code, out, err) = homebrew_formula("usage", &sums, args);
        assert_eq!(code, Some(2), "{args:?}: stdout:\n{out}\nstderr:\n{err}");
        assert!(err.starts_with("usage: "), "{args:?}: {err}");
        assert_eq!(out, "", "{args:?}");
    }
}

/// The names between `files="` and the closing `"` in a script.
fn script_files(script: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(script);
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text
        .find("\nfiles=\"")
        .unwrap_or_else(|| panic!("{script}"))
        + 8;
    let end = start + text[start..].find('"').unwrap();
    text[start..end].lines().map(str::to_owned).collect()
}

/// M5 phase 6 (brew-3): release.yml attests, draft-release.sh drafts and
/// verify-assets.sh checks the same 26 files, `vinex.rb` among them, each
/// once; `verify-assets.sh --list` prints its list (global's check reads it).
#[test]
fn release_file_lists_agree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workflow = std::fs::read_to_string(root.join(".github/workflows/release.yml")).unwrap();
    let attested: Vec<String> = workflow
        .lines()
        .filter_map(|l| l.trim().strip_prefix("${{ runner.temp }}/dist/"))
        .map(str::to_owned)
        .collect();
    let drafted = script_files("scripts/draft-release.sh");
    let out = isolated("sh")
        .args(["scripts/verify-assets.sh", "--list"])
        .current_dir(root)
        .output()
        .expect("sh runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let listed: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_owned)
        .collect();
    let mut expected: Vec<String> = RELEASE_FILES.iter().map(|f| f.to_string()).collect();
    expected.sort();
    assert_eq!(expected.len(), 26);
    assert!(expected.iter().any(|f| f == "vinex.rb"));
    for (what, mut list) in [
        ("release.yml's subject-path", attested),
        ("draft-release.sh's files", drafted),
        ("verify-assets.sh --list", listed),
    ] {
        list.sort();
        assert_eq!(list, expected, "{what}");
    }
}

/// M5 phase 6: `vinex.rb` is a release asset; a release without it fails.
#[test]
fn verify_assets_fails_when_vinex_rb_is_missing() {
    let fixture = DraftFixture::new("verify-no-formula", true);
    std::fs::remove_file(fixture.dist().join("vinex.rb")).unwrap();
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(err, "missing asset vinex.rb\n");
}

/// M5 phase 6: `vinex.rb`'s digests are `sha256.sum`'s for the four Unix
/// archives (an attestation binds bytes, not meaning: an attested
/// `vinex.rb` from another run passes it).
#[test]
fn verify_assets_fails_when_vinex_rb_disagrees_with_sha256_sum() {
    let fixture = DraftFixture::new("verify-formula-digest", true);
    let formula = fixture.dist().join("vinex.rb");
    let digest = sha256(&fixture.dist().join("vinex-aarch64-apple-darwin.tar.gz"));
    let text = std::fs::read_to_string(&formula).unwrap();
    assert_eq!(text.matches(&digest).count(), 1);
    std::fs::write(&formula, text.replace(&digest, &"0".repeat(64))).unwrap();
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "vinex.rb: sha256 for vinex-aarch64-apple-darwin.tar.gz is not sha256.sum's\n"
    );
}

/// M5 phase 6: a `vinex.rb` for another release (its URLs and `version`
/// name `v0.1.0-alpha.1`) in a `0.1.0-alpha.2` release fails, naming each
/// URL and the version.
#[test]
fn verify_assets_fails_when_vinex_rb_names_another_version() {
    let fixture = DraftFixture::new("verify-formula-version", true);
    let manifest = fixture.dist().join("dist-manifest.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace("0.1.0-alpha.1", "0.1.0-alpha.2")).unwrap();
    for asset in NPM_ASSETS {
        fixture.write_npm_tarball(asset, &npm_package(asset), "0.1.0-alpha.2");
    }
    let (code, out, err) = fixture.script("verify-assets.sh", &["--version", "0.1.0-alpha.2"], &[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    let mut expected = String::new();
    for archive in &BREW_SUMMED[..4] {
        expected.push_str(&format!(
            "vinex.rb: url https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.1/{archive} is not in release v0.1.0-alpha.2\n"
        ));
    }
    expected.push_str("vinex.rb: version 0.1.0-alpha.1, not 0.1.0-alpha.2\n");
    assert_eq!(err, expected);
}

/// M5 phase 6 (phase 2 review N4): an attestation binds no name, and the
/// npm tarballs aren't in `sha256.sum`; each tarball must hold its own
/// package at the release's version. Two swapped tarballs are each named.
#[test]
fn verify_assets_fails_when_npm_tarballs_are_swapped() {
    let fixture = DraftFixture::new("verify-npm-swap", true);
    let dist = fixture.dist();
    std::fs::rename(dist.join("npm-vinex-linux-x64.tgz"), dist.join("swap")).unwrap();
    std::fs::rename(
        dist.join("npm-vinex-linux-arm64.tgz"),
        dist.join("npm-vinex-linux-x64.tgz"),
    )
    .unwrap();
    std::fs::rename(dist.join("swap"), dist.join("npm-vinex-linux-arm64.tgz")).unwrap();
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "npm-vinex-linux-x64.tgz is @vinexhq/vinex-linux-arm64, not @vinexhq/vinex-linux-x64\n\
         npm-vinex-linux-arm64.tgz is @vinexhq/vinex-linux-x64, not @vinexhq/vinex-linux-arm64\n"
    );

    // The right package at another version, and a file that isn't a tarball.
    let fixture = DraftFixture::new("verify-npm-version", true);
    fixture.write_npm_tarball("npm-vinex.tgz", "@vinexhq/vinex", "0.1.0-alpha.0");
    std::fs::write(fixture.dist().join("npm-vinex-win32-x64.tgz"), "x").unwrap();
    let (code, out, err) = fixture.verify(&[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "npm-vinex.tgz is version 0.1.0-alpha.0, not 0.1.0-alpha.1\n\
         npm-vinex-win32-x64.tgz: cannot read package/package.json\n"
    );
}

/// A stand-in for `brew`, first on `PATH` in the brew-check and tap tests.
/// It logs each call's arguments to `$BREW_STUB_LOG` and plays a Homebrew
/// whose taps and Cellar are under `$BREW_STUB_ROOT`. `tap-new --no-git
/// <user>/<repo>` makes the tap's `Formula/`; `--repository <user>/<repo>`
/// prints the tap's directory; `install --formula <tap>/vinex` fills the
/// prefix with the files the formula installs, but leaves out
/// `$BREW_STUB_OMIT` (one file name); `--prefix <tap>/vinex` prints the
/// prefix.
/// `BREW_STUB_FAIL=<subcommand>` makes that subcommand fail.
const BREW_STUB: &str = r#"#!/bin/sh
printf '%s\n' "$*" >>"$BREW_STUB_LOG"
root=$BREW_STUB_ROOT
prefix=$root/Cellar/vinex/0.1.0-alpha.2
if [ "$1" = "${BREW_STUB_FAIL:-}" ]; then
    echo "Error: $1 failed (stub)" >&2
    exit 1
fi
case "$1" in
tap-new)
    user=${3%%/*}
    mkdir -p "$root/Library/Taps/$user/homebrew-${3#*/}/Formula"
    ;;
--repository)
    user=${2%%/*}
    echo "$root/Library/Taps/$user/homebrew-${2#*/}"
    ;;
install)
    mkdir -p "$prefix/bin"
    for f in vinex LICENSE-MIT LICENSE-APACHE THIRD-PARTY-NOTICES.txt; do
        [ "$f" = "${BREW_STUB_OMIT:-}" ] && continue
        if [ "$f" = vinex ]; then echo vinex >"$prefix/bin/vinex"; else echo "$f" >"$prefix/$f"; fi
    done
    ;;
--prefix)
    echo "$prefix"
    ;;
uninstall)
    rm -rf "$root/Cellar/vinex"
    ;;
untap)
    user=${2%%/*}
    rm -rf "$root/Library/Taps/$user/homebrew-${2#*/}"
    ;;
test | audit) ;;
*)
    echo "brew stub: unexpected call: $*" >&2
    exit 3
    ;;
esac
"#;

/// A brew-check test's scratch directory: `dist/` (a fixture `sha256.sum`
/// and the release `vinex.rb` the generator writes from it), `bin/brew`
/// (the stub), its log and root, and a scratch `HOME` and `TMPDIR`.
struct BrewFixture {
    dir: std::path::PathBuf,
}

/// The local server's base URL in the brew-check tests.
const LOCAL_BASE: &str = "http://127.0.0.1:8000";

impl BrewFixture {
    fn new(name: &str) -> BrewFixture {
        let fixture = BrewFixture {
            dir: scratch(&format!("brew-check-{name}")),
        };
        let dist = fixture.dist();
        for sub in ["dist", "bin", "home", "tmp", "root"] {
            std::fs::create_dir_all(fixture.dir.join(sub)).unwrap();
        }
        std::fs::write(dist.join("sha256.sum"), brew_sums(&BREW_SUMMED)).unwrap();
        std::fs::write(
            dist.join("vinex.rb"),
            brew_formula("0.1.0-alpha.2", &github_base("0.1.0-alpha.2")),
        )
        .unwrap();
        std::fs::write(fixture.dir.join("bin/brew"), BREW_STUB).unwrap();
        let chmod = Command::new("chmod")
            .arg("+x")
            .arg(fixture.dir.join("bin/brew"))
            .status()
            .expect("chmod runs");
        assert!(chmod.success());
        std::fs::write(fixture.dir.join("brew.log"), "").unwrap();
        fixture
    }

    fn dist(&self) -> std::path::PathBuf {
        self.dir.join("dist")
    }

    /// The stub's tap directory for `vinexhq-check/tap`.
    fn tap(&self) -> std::path::PathBuf {
        self.dir
            .join("root/Library/Taps/vinexhq-check/homebrew-tap")
    }

    /// `sh scripts/brew-check.sh <args>` with the stub first on `PATH`;
    /// `{dist}` in an argument is `dist/`'s path.
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> (Option<i32>, String, String) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let dist = self.dist().display().to_string();
        let mut command = isolated("sh");
        command
            .arg(root.join("scripts/brew-check.sh"))
            .args(args.iter().map(|a| a.replace("{dist}", &dist)))
            .current_dir(root)
            .env("PATH", path)
            .env("HOME", self.dir.join("home"))
            .env("TMPDIR", self.dir.join("tmp"))
            .env("BREW_STUB_LOG", self.dir.join("brew.log"))
            .env("BREW_STUB_ROOT", self.dir.join("root"));
        for (name, value) in env {
            command.env(name, value);
        }
        let out = command.output().expect("sh runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// The stub's calls, one line each.
    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("brew.log"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for BrewFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// brew-check's arguments for `equivalence` and `install`.
const BREW_LOCAL: [&str; 6] = [
    "--dist",
    "{dist}",
    "--version",
    "0.1.0-alpha.2",
    "--base",
    LOCAL_BASE,
];

/// `[<subcommand>, --dist …, --version …, --base …]`.
fn brew_args(subcommand: &str) -> Vec<&str> {
    let mut args = vec![subcommand];
    args.extend(BREW_LOCAL);
    args
}

/// M5 phase 6 (S14): the formula generated for the local server, with the
/// GitHub base put back, is the run's `vinex.rb` byte for byte.
#[test]
fn brew_check_equivalence_passes_the_same_formula() {
    let fixture = BrewFixture::new("equivalent");
    let (code, out, err) = fixture.run(&brew_args("equivalence"), &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(fixture.calls(), Vec::<String>::new());
}

/// M5 phase 6 (S14): any difference but the URL prefix (here a line added
/// to the run's `vinex.rb`) fails, with the unified diff on stdout naming
/// the line.
#[test]
fn brew_check_equivalence_fails_on_any_other_difference() {
    let fixture = BrewFixture::new("not-equivalent");
    let formula = fixture.dist().join("vinex.rb");
    let text = std::fs::read_to_string(&formula).unwrap();
    std::fs::write(
        &formula,
        text.replace("  def install\n", "  depends_on \"jq\"\n\n  def install\n"),
    )
    .unwrap();
    let (code, out, err) = fixture.run(&brew_args("equivalence"), &[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(out.starts_with("--- "), "{out}");
    assert!(out.lines().any(|l| l == "-  depends_on \"jq\""), "{out}");
    assert_eq!(
        out.lines()
            .filter(|l| (l.starts_with('-') || l.starts_with('+'))
                && !l.starts_with("---")
                && !l.starts_with("+++"))
            .count(),
        2,
        "{out}"
    );
}

/// M5 phase 6: `install` makes a local tap without git, writes the formula
/// for the local server in it, installs from it and finds the licences and
/// notices in the prefix.
#[test]
fn brew_check_install_uses_a_local_tap() {
    let fixture = BrewFixture::new("install");
    let (code, out, err) = fixture.run(&brew_args("install"), &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        fixture.calls(),
        [
            "tap-new --no-git vinexhq-check/tap",
            "--repository vinexhq-check/tap",
            "install --formula vinexhq-check/tap/vinex",
            "--prefix vinexhq-check/tap/vinex",
        ]
    );
    assert_eq!(
        std::fs::read_to_string(fixture.tap().join("Formula/vinex.rb")).unwrap(),
        brew_formula("0.1.0-alpha.2", LOCAL_BASE)
    );
}

/// M5 phase 6: a prefix without the notices (a formula whose `install`
/// forgot them) fails `install`, naming the file.
#[test]
fn brew_check_install_fails_without_the_notices_in_the_prefix() {
    let fixture = BrewFixture::new("install-notices");
    let (code, out, err) = fixture.run(
        &brew_args("install"),
        &[("BREW_STUB_OMIT", "THIRD-PARTY-NOTICES.txt")],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    let prefix = fixture.dir.join("root/Cellar/vinex/0.1.0-alpha.2");
    assert_eq!(
        err,
        format!(
            "brew-check: {}/THIRD-PARTY-NOTICES.txt is missing\n",
            prefix.display()
        )
    );
}

/// M5 phase 6: `test` runs the formula's test block from the local tap; a
/// failing `brew test` fails it.
#[test]
fn brew_check_fails_when_brew_fails() {
    let fixture = BrewFixture::new("test");
    let (code, out, err) = fixture.run(&["test"], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(fixture.calls(), ["test vinexhq-check/tap/vinex"]);

    let fixture = BrewFixture::new("test-fails");
    let (code, out, err) = fixture.run(&["test"], &[("BREW_STUB_FAIL", "test")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
}

/// M5 phase 6: `audit` puts the run's `vinex.rb` (the GitHub URLs, the
/// bytes users get) in the local tap, then audits it strictly, offline.
#[test]
fn brew_check_audits_the_release_formula() {
    let fixture = BrewFixture::new("audit");
    let (code, out, err) = fixture.run(&brew_args("install"), &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let (code, out, err) = fixture.run(&["audit", "--dist", "{dist}"], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        std::fs::read_to_string(fixture.tap().join("Formula/vinex.rb")).unwrap(),
        std::fs::read_to_string(fixture.dist().join("vinex.rb")).unwrap()
    );
    let calls = fixture.calls();
    assert_eq!(
        calls[calls.len() - 2..],
        [
            "--repository vinexhq-check/tap",
            "audit --strict --formula vinexhq-check/tap/vinex"
        ]
    );

    let (code, out, err) = fixture.run(
        &["audit", "--dist", "{dist}"],
        &[("BREW_STUB_FAIL", "audit")],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
}

/// M5 phase 6: `cleanup` uninstalls vinex and removes the local tap; with
/// nothing installed or tapped (an earlier step failed) it still exits 0,
/// and a tap it can't remove fails it. (Uninstalling also drops the trust
/// the install recorded: seen on Homebrew 7.0.20, review N6.)
#[test]
fn brew_check_cleanup_uninstalls_and_untaps() {
    let fixture = BrewFixture::new("cleanup");
    let (code, out, err) = fixture.run(&brew_args("install"), &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    std::fs::write(fixture.dir.join("brew.log"), "").unwrap();
    let (code, out, err) = fixture.run(&["cleanup"], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        fixture.calls(),
        [
            "uninstall --formula vinexhq-check/tap/vinex",
            "--repository vinexhq-check/tap",
            "untap vinexhq-check/tap",
        ]
    );
    assert!(!fixture.tap().exists());

    let fixture = BrewFixture::new("cleanup-nothing");
    let (code, out, err) = fixture.run(&["cleanup"], &[("BREW_STUB_FAIL", "uninstall")]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        fixture.calls(),
        [
            "uninstall --formula vinexhq-check/tap/vinex",
            "--repository vinexhq-check/tap",
        ]
    );

    let fixture = BrewFixture::new("cleanup-untap");
    let (code, out, err) = fixture.run(&brew_args("install"), &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let (code, out, err) = fixture.run(&["cleanup"], &[("BREW_STUB_FAIL", "untap")]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
}

/// M5 phase 6: an unknown subcommand, a missing option and an option the
/// subcommand doesn't take are usage errors; `brew` isn't called.
#[test]
fn brew_check_exits_2_on_a_usage_error() {
    let fixture = BrewFixture::new("usage");
    for args in [
        &[][..],
        &["upgrade"],
        &["install", "--dist", "{dist}", "--version", "0.1.0-alpha.2"],
        &["equivalence", "--dist", "{dist}"],
        &["audit"],
        &["test", "--dist", "{dist}"],
        &["cleanup", "--base", LOCAL_BASE],
        &["install", "--dist"],
    ] {
        let (code, out, err) = fixture.run(args, &[]);
        assert_eq!(code, Some(2), "{args:?}: stdout:\n{out}\nstderr:\n{err}");
        assert!(err.starts_with("usage: "), "{args:?}: {err}");
    }
    assert_eq!(fixture.calls(), Vec::<String>::new());
}

/// A tap-update test's scratch directory (M5 phase 6 task 4): `release/`
/// (what the `gh` stub serves for `release download`: the `vinex.rb` and
/// `sha256.sum` of release 0.1.0-alpha.2, made by `homebrew-formula.sh`),
/// `bin/` (the `gh` and `brew` stubs), their logs, `out/`, and a scratch
/// `HOME` and `TMPDIR`.
struct TapFixture {
    dir: std::path::PathBuf,
}

impl TapFixture {
    fn new(name: &str) -> TapFixture {
        let fixture = TapFixture {
            dir: scratch(&format!("tap-{name}")),
        };
        for sub in ["release", "bin", "home", "tmp", "root", "work"] {
            std::fs::create_dir_all(fixture.dir.join(sub)).unwrap();
        }
        let release = fixture.dir.join("release");
        std::fs::write(release.join("sha256.sum"), brew_sums(&BREW_SUMMED)).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let out = Command::new("sh")
            .arg(root.join("scripts/homebrew-formula.sh"))
            .arg("0.1.0-alpha.2")
            .arg(release.join("sha256.sum"))
            .output()
            .expect("sh runs");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::write(release.join("vinex.rb"), out.stdout).unwrap();
        for (stub, text) in [("gh", GH_STUB), ("brew", BREW_STUB)] {
            std::fs::write(fixture.dir.join("bin").join(stub), text).unwrap();
            let chmod = Command::new("chmod")
                .arg("+x")
                .arg(fixture.dir.join("bin").join(stub))
                .status()
                .expect("chmod runs");
            assert!(chmod.success());
        }
        for log in ["gh.log", "brew.log"] {
            std::fs::write(fixture.dir.join(log), "").unwrap();
        }
        fixture
    }

    /// `sh packaging/homebrew-tap/update.sh <args>` run in `cwd` with the
    /// stubs first on `PATH`; `{dir}` in an argument is the fixture's
    /// directory.
    fn run_in(
        &self,
        cwd: &Path,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> (Option<i32>, String, String) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let dir = self.dir.display().to_string();
        let mut command = isolated("sh");
        command
            .arg(root.join("packaging/homebrew-tap/update.sh"))
            .args(args.iter().map(|a| a.replace("{dir}", &dir)))
            .current_dir(cwd)
            .env("PATH", path)
            .env("HOME", self.dir.join("home"))
            .env("TMPDIR", self.dir.join("tmp"))
            .env("GH_STUB_LOG", self.dir.join("gh.log"))
            .env("GH_STUB_STORE", self.dir.join("release"))
            .env("BREW_STUB_LOG", self.dir.join("brew.log"))
            .env("BREW_STUB_ROOT", self.dir.join("root"));
        for (name, value) in env {
            command.env(name, value);
        }
        let out = command.output().expect("sh runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// `update.sh <args>` run in `work/`.
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> (Option<i32>, String, String) {
        self.run_in(&self.dir.join("work"), args, env)
    }

    /// The calls a stub (`gh` or `brew`) logged, one line each.
    fn calls(&self, stub: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(format!("{stub}.log")))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for TapFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The flags of the tap's `gh attestation verify`: made by vinex's
/// release.yml, run on main.
const TAP_ATTESTATION_FLAGS: &str = "--repo vinexhq/vinex \
    --signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main";

/// M5 phase 6 (brew-4): `fetch` downloads the release's `vinex.rb` and
/// `sha256.sum`, verifies both attestations, then checks the formula's
/// digests, URLs and version against the release.
#[test]
fn tap_update_fetch_verifies_both_attestations_then_the_digests() {
    let fixture = TapFixture::new("fetch");
    let (code, out, err) = fixture.run(&["fetch", "0.1.0-alpha.2", "out"], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let work = fixture.dir.join("work");
    assert_eq!(
        fixture.calls("gh"),
        [
            "release download v0.1.0-alpha.2 --repo vinexhq/vinex --pattern vinex.rb \
             --pattern sha256.sum --dir out"
                .to_string(),
            format!("attestation verify out/vinex.rb {TAP_ATTESTATION_FLAGS}"),
            format!("attestation verify out/sha256.sum {TAP_ATTESTATION_FLAGS}"),
        ]
    );
    assert_eq!(
        std::fs::read(work.join("out/vinex.rb")).unwrap(),
        std::fs::read(fixture.dir.join("release/vinex.rb")).unwrap()
    );
    assert!(
        out.ends_with("update: vinex.rb agrees with release v0.1.0-alpha.2's sha256.sum\n"),
        "{out}"
    );
    assert_eq!(files_under(&work), ["out/sha256.sum", "out/vinex.rb"]);
}

/// M5 phase 6 (brew-4): a formula whose digest for an archive differs from
/// `sha256.sum`'s is refused, naming the archive.
#[test]
fn tap_update_fetch_refuses_a_sha256_that_differs_from_sha256_sum() {
    let fixture = TapFixture::new("fetch-digest");
    let formula = fixture.dir.join("release/vinex.rb");
    let digest = brew_digest("vinex-x86_64-unknown-linux-musl.tar.gz");
    let text = std::fs::read_to_string(&formula).unwrap();
    std::fs::write(&formula, text.replace(&digest, &"0".repeat(64))).unwrap();
    let (code, out, err) = fixture.run(&["fetch", "0.1.0-alpha.2", "out"], &[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "update: vinex.rb: sha256 for vinex-x86_64-unknown-linux-musl.tar.gz is not sha256.sum's\n"
    );
    assert!(!out.contains("agrees"), "{out}");
}

/// M5 phase 6 (brew-4): a formula whose attestation doesn't verify is
/// refused before anything else is checked or reported as passed.
#[test]
fn tap_update_fetch_refuses_a_formula_whose_attestation_fails() {
    let fixture = TapFixture::new("fetch-attestation");
    let (code, out, err) = fixture.run(
        &["fetch", "0.1.0-alpha.2", "out"],
        &[("GH_STUB_ATTEST_FAIL", "vinex.rb")],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.ends_with("update: the attestation of vinex.rb does not verify\n"),
        "{err}"
    );
    assert_eq!(out, "");
    assert_eq!(fixture.calls("gh").len(), 2, "{:?}", fixture.calls("gh"));

    let fixture = TapFixture::new("fetch-attestation-sums");
    let (code, out, err) = fixture.run(
        &["fetch", "0.1.0-alpha.2", "out"],
        &[("GH_STUB_ATTEST_FAIL", "sha256.sum")],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        err.ends_with("update: the attestation of sha256.sum does not verify\n"),
        "{err}"
    );
    assert_eq!(out, "");
}

/// M5 phase 6 review N3: a release made before `vinex.rb` existed (alpha.1)
/// is reported as having none, not as a failed attestation.
#[test]
fn tap_update_fetch_reports_a_release_without_the_formula() {
    for missing in ["vinex.rb", "sha256.sum"] {
        let fixture = TapFixture::new(&format!("fetch-no-{missing}"));
        std::fs::remove_file(fixture.dir.join("release").join(missing)).unwrap();
        let (code, out, err) = fixture.run(&["fetch", "0.1.0-alpha.2", "out"], &[]);
        assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
        assert_eq!(
            err,
            format!("update: release v0.1.0-alpha.2 has no {missing}\n")
        );
        assert_eq!(fixture.calls("gh").len(), 1, "{:?}", fixture.calls("gh"));
    }
}

/// M5 phase 6 (brew-4): a formula of another release (alpha.1's URLs and
/// `version`, digests equal to this release's `sha256.sum`), and one whose
/// only fault is its `version` line, are refused, naming each fault.
#[test]
fn tap_update_fetch_refuses_urls_or_a_version_for_another_release() {
    let fixture = TapFixture::new("fetch-other-release");
    let formula = fixture.dir.join("release/vinex.rb");
    let text = std::fs::read_to_string(&formula).unwrap();
    std::fs::write(&formula, text.replace("0.1.0-alpha.2", "0.1.0-alpha.1")).unwrap();
    let (code, out, err) = fixture.run(&["fetch", "0.1.0-alpha.2", "out"], &[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    for archive in &BREW_SUMMED[..4] {
        let line = format!(
            "update: vinex.rb: url https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.1/{archive} is not in release v0.1.0-alpha.2\n"
        );
        assert!(err.contains(&line), "{line} in:\n{err}");
    }
    assert!(
        err.contains("update: vinex.rb: version 0.1.0-alpha.1, not 0.1.0-alpha.2\n"),
        "{err}"
    );
    assert!(!out.contains("agrees"), "{out}");

    let fixture = TapFixture::new("fetch-other-version");
    let formula = fixture.dir.join("release/vinex.rb");
    let text = std::fs::read_to_string(&formula).unwrap();
    std::fs::write(
        &formula,
        text.replace("  version \"0.1.0-alpha.2\"\n", "  version \"0.1.0\"\n"),
    )
    .unwrap();
    let (code, out, err) = fixture.run(&["fetch", "0.1.0-alpha.2", "out"], &[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(err, "update: vinex.rb: version 0.1.0, not 0.1.0-alpha.2\n");
}

/// M5 phase 6 (brew-4): a version that isn't `X.Y.Z[-pre]` (the workflow's
/// input, typed by a person) is a usage error, before any `gh` call.
#[test]
fn tap_update_fetch_exits_2_on_a_bad_version() {
    let fixture = TapFixture::new("fetch-usage");
    for args in [
        &["fetch", "latest", "out"][..],
        &["fetch", "v0.1.0", "out"],
        &["fetch", "0.1.0;rm -rf /", "out"],
        &["fetch", "0.1.0\n0.1.0", "out"],
        &["fetch", "", "out"],
        &["fetch", "0.1.0"],
        &["fetch", "0.1.0", ""],
        &["publish", "0.1.0", "out"],
        &[],
    ] {
        let (code, out, err) = fixture.run(args, &[]);
        assert_eq!(code, Some(2), "{args:?}: stdout:\n{out}\nstderr:\n{err}");
        assert!(err.starts_with("usage: "), "{args:?}: {err}");
    }
    assert_eq!(fixture.calls("gh"), Vec::<String>::new());
}

/// Writes `Formula/vinex.rb` for `version` under `dir`, as the tap holds it.
fn write_tap_formula(dir: &Path, version: &str) {
    std::fs::create_dir_all(dir.join("Formula")).unwrap();
    std::fs::write(
        dir.join("Formula/vinex.rb"),
        brew_formula(version, &github_base(version)),
    )
    .unwrap();
}

/// M5 phase 6 review S1: a dispatch for a version older than the tap's
/// formula (a pasted example, a typo) is refused before anything is
/// downloaded.
#[test]
fn tap_update_fetch_refuses_a_version_older_than_the_taps() {
    let fixture = TapFixture::new("fetch-older");
    write_tap_formula(&fixture.dir.join("work"), "0.1.0-alpha.3");
    let (code, out, err) = fixture.run(&["fetch", "0.1.0-alpha.2", "out"], &[]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "update: the tap has vinex 0.1.0-alpha.3, newer than 0.1.0-alpha.2: \
         dispatch the version just released\n"
    );
    assert_eq!(out, "");
    assert_eq!(fixture.calls("gh"), Vec::<String>::new());
}

/// M5 phase 6 review S1: versions are ordered as SemVer orders them (its
/// §11 example, then numbers that sort wrongly as strings or overflow a
/// double): each version is refused over the next one, and the next one
/// (and the same one) passes over it.
#[test]
fn tap_update_fetch_orders_versions_as_semver_does() {
    let ascending = [
        "0.9.0",
        "0.10.0-alpha",
        "0.10.0",
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
        "1.0.1-0",
        "1.0.1-9",
        "1.0.1-10",
        "1.0.1-a",
        "1.0.1",
        "1.9.0",
        "1.10.0",
        "9.0.0",
        "10.0.0-alpha.99999999999999999998",
        "10.0.0-alpha.99999999999999999999",
        "99999999999999999998.0.0",
        "99999999999999999999.0.0",
    ];
    let fixture = TapFixture::new("fetch-order");
    let work = fixture.dir.join("work");
    for pair in ascending.windows(2) {
        let (lower, higher) = (pair[0], pair[1]);
        write_tap_formula(&work, higher);
        let (code, _, err) = fixture.run(&["fetch", lower, "out"], &[]);
        assert_eq!(code, Some(1), "{lower} over {higher}: {err}");
        assert!(
            err.starts_with(&format!(
                "update: the tap has vinex {higher}, newer than {lower}:"
            )),
            "{lower} over {higher}: {err}"
        );
        for (current, dispatched) in [(lower, higher), (higher, higher)] {
            write_tap_formula(&work, current);
            let (_, _, err) = fixture.run(&["fetch", dispatched, "out"], &[]);
            assert!(
                !err.contains("newer than"),
                "{dispatched} over {current}: {err}"
            );
        }
    }
}

/// M5 phase 6 review S1: a tap formula whose version can't be read is
/// reported, not taken as older.
#[test]
fn tap_update_fetch_refuses_a_tap_formula_without_a_version() {
    let fixture = TapFixture::new("fetch-unreadable");
    let work = fixture.dir.join("work");
    write_tap_formula(&work, "0.1.0-alpha.2");
    let formula = work.join("Formula/vinex.rb");
    let text = std::fs::read_to_string(&formula).unwrap();
    for broken in [
        text.replace("  version \"0.1.0-alpha.2\"\n", ""),
        text.replace(
            "  version \"0.1.0-alpha.2\"\n",
            "  version \"0.1.0-alpha.2\"\n  version \"0.1.0\"\n",
        ),
        text.replace("  version \"0.1.0-alpha.2\"\n", "  version \"latest\"\n"),
    ] {
        std::fs::write(&formula, broken).unwrap();
        let (code, out, err) = fixture.run(&["fetch", "0.1.0-alpha.3", "out"], &[]);
        assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
        assert_eq!(err, "update: cannot read the version of Formula/vinex.rb\n");
    }
    assert_eq!(fixture.calls("gh"), Vec::<String>::new());
}

/// M5 phase 6 (brew-4): `test` puts the formula in a local tap, installs it
/// (from the public release's URLs), tests and audits it, then uninstalls
/// it and removes the tap.
#[test]
fn tap_update_test_installs_tests_and_audits_in_a_local_tap() {
    let fixture = TapFixture::new("test");
    let (code, out, err) = fixture.run(&["test", "{dir}/release/vinex.rb"], &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        fixture.calls("brew"),
        [
            "tap-new --no-git vinexhq-update/tap",
            "--repository vinexhq-update/tap",
            "install --formula vinexhq-update/tap/vinex",
            "test vinexhq-update/tap/vinex",
            "audit --strict --formula vinexhq-update/tap/vinex",
            "uninstall --formula vinexhq-update/tap/vinex",
            "untap vinexhq-update/tap",
        ]
    );

    // A tap that can't be removed fails the step; the formula tested was
    // the one given.
    let fixture = TapFixture::new("test-untap");
    let (code, out, err) = fixture.run(
        &["test", "{dir}/release/vinex.rb"],
        &[("BREW_STUB_FAIL", "untap")],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    let tapped = fixture
        .dir
        .join("root/Library/Taps/vinexhq-update/homebrew-tap/Formula/vinex.rb");
    assert_eq!(
        std::fs::read(tapped).unwrap(),
        std::fs::read(fixture.dir.join("release/vinex.rb")).unwrap()
    );
}

/// M5 phase 6 (brew-4): a failing `brew test` fails `test`: no audit runs,
/// and the local tap is still removed.
#[test]
fn tap_update_test_stops_at_the_first_failing_brew_step() {
    let fixture = TapFixture::new("test-fails");
    let (code, out, err) = fixture.run(
        &["test", "{dir}/release/vinex.rb"],
        &[("BREW_STUB_FAIL", "test")],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    let calls = fixture.calls("brew");
    assert!(!calls.iter().any(|c| c.starts_with("audit")), "{calls:?}");
    assert_eq!(calls.last().unwrap(), "untap vinexhq-update/tap");
    assert!(!out.contains("passes"), "{out}");
}

impl TapFixture {
    /// `git <args>` in `dir`, isolated; its trimmed stdout.
    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = isolated("git")
            .args([
                "-c",
                "user.name=Maintainer",
                "-c",
                "user.email=m@example.com",
            ])
            .args(args)
            .current_dir(dir)
            .env("HOME", self.dir.join("home"))
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// A bare `origin.git` whose `main` has one commit (the tap's README),
    /// cloned as `work/tap`, as update.yml's checkout leaves it.
    fn tap_repo(&self) -> std::path::PathBuf {
        let origin = self.dir.join("origin.git");
        let seed = self.dir.join("seed");
        std::fs::create_dir_all(&seed).unwrap();
        self.git(
            &self.dir,
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        );
        self.git(&seed, &["init", "-q", "-b", "main"]);
        std::fs::write(seed.join("README.md"), "# vinex's Homebrew tap\n").unwrap();
        self.git(&seed, &["add", "README.md"]);
        self.git(&seed, &["commit", "-q", "-m", "the tap"]);
        self.git(&seed, &["push", "-q", origin.to_str().unwrap(), "main"]);
        let work = self.dir.join("work");
        self.git(&work, &["clone", "-q", origin.to_str().unwrap(), "tap"]);
        work.join("tap")
    }

    /// `origin`'s `main`: `<subject>|<author name> <author email>` per commit,
    /// newest first.
    fn origin_log(&self) -> Vec<String> {
        self.git(
            &self.dir.join("origin.git"),
            &["log", "--format=%s|%an <%ae>", "main"],
        )
        .lines()
        .map(str::to_owned)
        .collect()
    }
}

/// M5 phase 6 (brew-4): a formula the tap doesn't have yet (the first
/// release) is committed by github-actions[bot] as `vinex <version>` and
/// pushed to `main`; the commit changes only `Formula/vinex.rb`.
#[test]
fn tap_update_commit_commits_and_pushes_a_new_formula() {
    let fixture = TapFixture::new("commit");
    let tap = fixture.tap_repo();
    let (code, out, err) = fixture.run_in(
        &tap,
        &["commit", "{dir}/release/vinex.rb", "0.1.0-alpha.2"],
        &[],
    );
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        fixture.origin_log(),
        [
            "vinex 0.1.0-alpha.2|github-actions[bot] <41898282+github-actions[bot]@users.noreply.github.com>",
            "the tap|Maintainer <m@example.com>",
        ]
    );
    let origin = fixture.dir.join("origin.git");
    assert_eq!(
        fixture.git(&origin, &["show", "--format=", "--name-status", "main"]),
        "A\tFormula/vinex.rb"
    );
    assert_eq!(
        fixture.git(&origin, &["show", "main:Formula/vinex.rb"]),
        std::fs::read_to_string(fixture.dir.join("release/vinex.rb"))
            .unwrap()
            .trim()
    );
}

/// M5 phase 6 (brew-4): re-dispatching for the version the tap already has
/// (a `commit` job re-run after its push) commits and pushes nothing.
#[test]
fn tap_update_commit_skips_an_unchanged_formula() {
    let fixture = TapFixture::new("commit-same");
    let tap = fixture.tap_repo();
    let args = ["commit", "{dir}/release/vinex.rb", "0.1.0-alpha.2"];
    let (code, out, err) = fixture.run_in(&tap, &args, &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    let before = fixture.origin_log();
    let head = fixture.git(&tap, &["rev-parse", "HEAD"]);
    let (code, out, err) = fixture.run_in(&tap, &args, &[]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out,
        "update: Formula/vinex.rb is already vinex 0.1.0-alpha.2\n"
    );
    assert_eq!(fixture.origin_log(), before);
    assert_eq!(fixture.git(&tap, &["rev-parse", "HEAD"]), head);
}

/// M5 phase 6 review S1: `commit` refuses to replace the tap's formula with
/// an older vinex (the guard that holds even if `fetch`'s was bypassed);
/// nothing is committed or pushed.
#[test]
fn tap_update_commit_refuses_an_older_version() {
    let fixture = TapFixture::new("commit-older");
    let tap = fixture.tap_repo();
    write_tap_formula(&tap, "0.1.0-alpha.3");
    fixture.git(&tap, &["add", "Formula/vinex.rb"]);
    fixture.git(&tap, &["commit", "-q", "-m", "vinex 0.1.0-alpha.3"]);
    fixture.git(&tap, &["push", "-q", "origin", "HEAD:main"]);
    let before = fixture.origin_log();
    let (code, out, err) = fixture.run_in(
        &tap,
        &["commit", "{dir}/release/vinex.rb", "0.1.0-alpha.2"],
        &[],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "update: the tap has vinex 0.1.0-alpha.3, newer than 0.1.0-alpha.2: \
         dispatch the version just released\n"
    );
    assert_eq!(fixture.origin_log(), before);
    assert_eq!(fixture.git(&tap, &["status", "--porcelain"]), "");
}

/// M5 phase 6 review N1: dispatched from another branch, `commit` would
/// push that branch's unreviewed commits to `main` with the formula; it
/// refuses unless HEAD is `origin/main`.
#[test]
fn tap_update_commit_refuses_a_head_other_than_main() {
    let fixture = TapFixture::new("commit-branch");
    let tap = fixture.tap_repo();
    fixture.git(&tap, &["switch", "-q", "-c", "wip"]);
    std::fs::write(tap.join("evil.txt"), "unreviewed\n").unwrap();
    fixture.git(&tap, &["add", "evil.txt"]);
    fixture.git(&tap, &["commit", "-q", "-m", "unreviewed"]);
    let before = fixture.origin_log();
    let (code, out, err) = fixture.run_in(
        &tap,
        &["commit", "{dir}/release/vinex.rb", "0.1.0-alpha.2"],
        &[],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        err,
        "update: HEAD is not the tap's main: dispatch update.yml from main\n"
    );
    assert_eq!(fixture.origin_log(), before);
    assert!(!tap.join("Formula").exists());
}

/// M5 phase 6 (brew-4): a push that fails (origin gone) fails `commit`; a
/// bad version is a usage error before the tap is touched.
#[test]
fn tap_update_commit_fails_when_git_fails() {
    let fixture = TapFixture::new("commit-push");
    let tap = fixture.tap_repo();
    std::fs::rename(fixture.dir.join("origin.git"), fixture.dir.join("gone.git")).unwrap();
    let (code, out, err) = fixture.run_in(
        &tap,
        &["commit", "{dir}/release/vinex.rb", "0.1.0-alpha.2"],
        &[],
    );
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert!(err.ends_with("update: git push failed\n"), "{err}");

    let fixture = TapFixture::new("commit-usage");
    let tap = fixture.tap_repo();
    for args in [
        &["commit", "{dir}/release/vinex.rb", "latest"][..],
        &["commit", "{dir}/release/vinex.rb"],
        &["commit", "", "0.1.0-alpha.2"],
    ] {
        let (code, out, err) = fixture.run_in(&tap, args, &[]);
        assert_eq!(code, Some(2), "{args:?}: stdout:\n{out}\nstderr:\n{err}");
    }
    assert!(!tap.join("Formula").exists());
}

/// The lines of job `name` in a workflow (from `  <name>:` to the next job
/// or the end).
fn workflow_job<'a>(workflow: &'a str, name: &str) -> Vec<&'a str> {
    let mut lines = workflow
        .lines()
        .skip_while(|l| *l != "jobs:")
        .skip_while(|l| *l != format!("  {name}:"));
    let first = lines
        .next()
        .unwrap_or_else(|| panic!("no job {name}:\n{workflow}"));
    std::iter::once(first)
        .chain(lines.take_while(|l| {
            l.is_empty() || l.starts_with("   ") || l.trim_start().starts_with('#')
        }))
        .collect()
}

/// M5 phase 6 review N2: each of the formula's four branches is installed
/// on a runner of its OS and CPU, the same four wherever it is installed:
/// vinex's brew-check and the tap's update.yml and test.yml. An Intel Mac
/// can't run an arm64 binary from a swapped `on_arm`/`on_intel` block
/// (Apple silicon would, through Rosetta), and the Linux arm64 branch is
/// installed nowhere else.
#[test]
fn brew_installs_run_on_every_branch_of_the_formula() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (file, job) in [
        (".github/workflows/release.yml", "brew-check"),
        (
            "packaging/homebrew-tap/.github/workflows/update.yml",
            "test",
        ),
        ("packaging/homebrew-tap/.github/workflows/test.yml", "test"),
    ] {
        let workflow = std::fs::read_to_string(root.join(file)).unwrap();
        let lines = workflow_job(&workflow, job);
        let runners: Vec<&str> = lines
            .iter()
            .filter(|l| l.trim_start().starts_with("runner: ["))
            .map(|l| l.trim())
            .collect();
        assert_eq!(
            runners,
            ["runner: [macos-15, macos-15-intel, ubuntu-22.04, ubuntu-22.04-arm]"],
            "{file} {job}"
        );
    }
}

/// M5 phase 6 (brew-4, design S15): the tap's update.yml commits only after
/// the formula passed its tests on both runners; only `commit` can write;
/// the typed version reaches the scripts through `env:`, never interpolated
/// into a `run:` block.
#[test]
fn tap_update_yml_commits_only_after_both_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workflow =
        std::fs::read_to_string(root.join("packaging/homebrew-tap/.github/workflows/update.yml"))
            .unwrap();
    let commit = workflow_job(&workflow, "commit");
    let needs: Vec<&str> = commit
        .iter()
        .filter(|l| l.trim_start().starts_with("needs:"))
        .copied()
        .collect();
    assert_eq!(needs, ["    needs: [fetch, test]"], "{commit:#?}");
    for job in ["fetch", "test", "commit"] {
        let writes = workflow_job(&workflow, job)
            .iter()
            .any(|l| l.trim() == "contents: write");
        assert_eq!(writes, job == "commit", "{job}");
    }
    assert_eq!(workflow.matches("contents: write").count(), 1);
    // A `run:` block: its line and the more indented lines after it.
    let lines: Vec<&str> = workflow.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let Some(at) = line.find("run:") else {
            continue;
        };
        let indent = line.len() - line.trim_start().len();
        let mut block = vec![&line[at..]];
        block.extend(
            lines[i + 1..]
                .iter()
                .take_while(|l| l.trim().is_empty() || l.len() - l.trim_start().len() > indent),
        );
        for l in block {
            assert!(!l.contains("${{"), "an expression in a run: block: {l}");
        }
    }
    assert!(
        workflow.contains("VERSION: ${{ inputs.version }}"),
        "{workflow}"
    );
}
