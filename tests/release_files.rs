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
