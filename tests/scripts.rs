//! The repository's shell scripts, run as CI runs them (`sh`, Unix only).
#![cfg(unix)]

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

/// M4 case 18: `archive-check.sh` lists a release archive and names each
/// file that is missing from it or unexpected in it.
#[test]
fn archive_check_reports_missing_and_unexpected_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("vinex-archive-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let top = dir.join("vinex-x86_64-unknown-linux-musl");
    std::fs::create_dir_all(&top).unwrap();
    for name in ["vinex", "README.md", "extra.txt"] {
        std::fs::write(top.join(name), name).unwrap();
    }
    let archive = dir.join("vinex-x86_64-unknown-linux-musl.tar.gz");
    let tar = Command::new("tar")
        .arg("czf")
        .arg(&archive)
        .arg("-C")
        .arg(&dir)
        .arg("vinex-x86_64-unknown-linux-musl")
        // macOS's tar would add AppleDouble (`._*`) entries for extended attributes.
        .env("COPYFILE_DISABLE", "1")
        .status()
        .expect("tar runs");
    assert!(tar.success());
    let check = |expected: &[&str]| {
        let out = Command::new("sh")
            .arg("scripts/archive-check.sh")
            .arg(&archive)
            .arg("x86_64-unknown-linux-musl")
            .args(expected)
            .current_dir(root)
            .output()
            .expect("sh runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };

    let (code, out, err) = check(&["LICENSE-MIT", "README.md", "vinex"]);
    assert_eq!(code, Some(1), "stdout:\n{out}\nstderr:\n{err}");
    assert_eq!(
        out,
        "missing vinex-x86_64-unknown-linux-musl/LICENSE-MIT\n\
         unexpected vinex-x86_64-unknown-linux-musl/extra.txt\n",
        "stderr:\n{err}"
    );

    let (code, out, err) = check(&["README.md", "extra.txt", "vinex"]);
    assert_eq!(code, Some(0), "stdout:\n{out}\nstderr:\n{err}");
    assert!(
        !out.contains("missing") && !out.contains("unexpected"),
        "{out}"
    );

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
