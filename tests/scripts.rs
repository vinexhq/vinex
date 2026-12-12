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
