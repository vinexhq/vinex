//! The files the release archives carry and the configuration that produces
//! them (plans/m4-installable-alpha.md §1.3, §4).

use std::path::Path;

fn read(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The lines of the notices section whose heading starts with `heading`, up
/// to the next rule.
fn section<'a>(notices: &'a str, heading: &str) -> Vec<&'a str> {
    let rule = "-".repeat(76);
    let mut lines = notices.lines().skip_while(|l| !l.starts_with(heading));
    let first = lines
        .next()
        .unwrap_or_else(|| panic!("no section {heading:?} in THIRD-PARTY-NOTICES.txt"));
    std::iter::once(first)
        .chain(lines.take_while(|l| *l != rule))
        .collect()
}

/// M4 S1: the Rust standard library is used under Apache-2.0, whose text is
/// LICENSE-APACHE, with the crates it is built from named; nothing points the
/// reader to a file only a Rust toolchain has.
#[test]
fn the_notices_name_the_standard_library_and_its_crates() {
    let notices = read("THIRD-PARTY-NOTICES.txt");
    let std = section(&notices, "The Rust standard library");
    assert_eq!(std[0], "The Rust standard library (Apache-2.0)", "{std:#?}");
    let text = std.join("\n");
    assert!(text.contains("LICENSE-APACHE"), "{text}");
    assert!(
        text.contains("https://github.com/rust-lang/rust/blob/"),
        "{text}"
    );
    assert!(!text.contains("share/doc"), "{text}");
    // The section refers to it for the standard library's Unicode tables.
    section(&notices, "Unicode License v3 (Unicode-3.0)");
    for krate in ["hashbrown", "gimli", "addr2line", "rustc-demangle"] {
        assert!(
            std.iter().any(|l| l.starts_with(&format!("  - {krate} "))),
            "{krate} not named:\n{text}"
        );
    }
}

/// The strings of the array `key = [ … ]` in a TOML file (one level, as
/// these files write them), sorted.
fn toml_list(file: &str, key: &str) -> Vec<String> {
    let text = read(file);
    let start = text
        .lines()
        .position(|l| l.trim_start().starts_with(&format!("{key} = [")))
        .unwrap_or_else(|| panic!("no `{key} = [` in {file}"));
    let mut array = String::new();
    for line in text.lines().skip(start) {
        // Comments may follow an entry; strings here hold no `#`.
        array.push_str(line.split('#').next().unwrap());
        if line.contains(']') {
            break;
        }
    }
    let inside = &array[array.find('[').unwrap() + 1..array.rfind(']').unwrap()];
    let mut items: Vec<String> = inside
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_matches('"').to_string())
        .collect();
    items.sort();
    items
}

/// M4 review N1: dist builds, cargo-about lists and cargo-deny checks the
/// same six targets, and cargo-about accepts the licences cargo-deny allows.
/// A target missing from one would ship crates nobody checked.
#[test]
fn release_targets_and_licences_agree_across_the_configuration() {
    let targets = toml_list("dist-workspace.toml", "targets");
    assert_eq!(targets.len(), 6, "{targets:?}");
    assert_eq!(toml_list("about.toml", "targets"), targets, "about.toml");
    assert_eq!(toml_list("deny.toml", "targets"), targets, "deny.toml");
    assert_eq!(
        toml_list("about.toml", "accepted"),
        toml_list("deny.toml", "allow"),
        "about.toml `accepted` and deny.toml `allow`"
    );
}

/// M4 phase 6: the README's Install section gives the commands for the
/// crate's version: the download-then-run form (what install-check.sh's
/// case 26 runs), the PowerShell one-liner and `cargo install`; and (M5
/// phase 6) the Homebrew tap's, which follows the latest release.
#[test]
fn the_readme_installs_the_crates_version() {
    let readme = read("README.md");
    let v = env!("CARGO_PKG_VERSION");
    let base = format!("https://github.com/vinexhq/vinex/releases/download/v{v}");
    for line in [
        format!(
            "curl --proto '=https' --tlsv1.2 -LsSf {base}/vinex-installer.sh -o vinex-installer.sh && sh vinex-installer.sh"
        ),
        format!("curl --proto '=https' --tlsv1.2 -LsSf {base}/vinex-installer.sh | sh"),
        format!("powershell -ExecutionPolicy Bypass -c \"irm {base}/vinex-installer.ps1 | iex\""),
        format!("cargo install vinex --version {v} --locked"),
        "brew install vinexhq/tap/vinex".to_string(),
    ] {
        assert!(
            readme.lines().any(|l| l == line),
            "README.md has no line\n{line}"
        );
    }
}

#[test]
fn the_changelog_has_a_dated_section_for_the_crates_version() {
    let changelog = read("CHANGELOG.md");
    let v = env!("CARGO_PKG_VERSION");
    let heading = format!("## [{v}] - ");
    let lines: Vec<&str> = changelog.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with(&heading))
        .unwrap_or_else(|| panic!("CHANGELOG.md has no line starting {heading:?}"));
    let date = lines[at].strip_prefix(&heading).unwrap().as_bytes();
    let digit = |i: usize| date.get(i).is_some_and(u8::is_ascii_digit);
    assert!(
        date.len() == 10
            && [0, 1, 2, 3, 5, 6, 8, 9].into_iter().all(digit)
            && date[4] == b'-'
            && date[7] == b'-',
        "not a YYYY-MM-DD date: {}",
        lines[at]
    );
    let unreleased: Vec<usize> = (0..lines.len())
        .filter(|&i| lines[i] == "## [Unreleased]")
        .collect();
    assert!(
        unreleased.len() == 1 && unreleased[0] < at,
        "CHANGELOG.md needs exactly one `## [Unreleased]`, above {heading}"
    );
}
