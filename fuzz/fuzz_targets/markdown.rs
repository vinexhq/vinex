//! Fuzz target: `vinex calc` on an arbitrary Markdown document. Reading the
//! blocks must not panic, and calc's edits must land only inside evaluated
//! vinex blocks: every other byte of the file is unchanged, no line is added
//! or removed, the document's blocks are read the same way afterwards, and
//! a second calc changes nothing.
//!
//! The input goes to `from_text` as the CLI's reader passes it, except that
//! text the reader refuses (a NUL byte) is fuzzed too: these invariants don't
//! rely on that refusal.
#![no_main]

use libfuzzer_sys::fuzz_target;
use std::path::Path;
use vinex::doc::parse_doc;
use vinex::eval::Evaluator;
use vinex::files::{apply, from_text, Edit, File, Place};
use vinex::markdown::blocks;
use vinex::report::analyze;

/// Stack of the fuzzing thread. Sanitizer builds have their own frame sizes,
/// so this is measured here rather than taken from the CLI: the deepest
/// inputs (every kind of nesting 256 deep, as in `tests/evaluator.rs`, and
/// 50,000 values holding each other) need at most 2.5 MB in this build
/// (ASan, macOS arm64); 8 MB leaves a 3x margin.
const STACK: usize = 8 << 20;

/// Runs `work` on a thread with [`STACK`], and re-raises its panic so
/// libFuzzer reports the crash.
fn on_stack(work: impl FnOnce() + Send + 'static) {
    let worker = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(work)
        .expect("start worker thread");
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
}

/// How the document's vinex blocks are read: fence line, attribute, nested,
/// closed, exact, and the content lines' positions.
type Shape = Vec<(usize, String, bool, bool, bool, Vec<(usize, usize)>)>;

/// `src` is the whole input: like `files::from_text`, which gave `file` its
/// lines, this skips one leading byte order mark before finding the blocks.
fn shape(src: &str, file: &File) -> Shape {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    blocks(src, &file.lines, &file.endings)
        .into_iter()
        .map(|b| {
            let lines = b.lines.iter().map(|l| (l.no, l.col)).collect();
            (b.fence, b.attr, b.nested, b.closed, b.exact, lines)
        })
        .collect()
}

/// calc's edits, as `vinex calc` makes them: none into a block that can't
/// be mapped back.
fn calc_edits(file: &File) -> Vec<Edit> {
    let mut edits = Vec::new();
    for unit in &file.units {
        let doc = parse_doc(&unit.lines);
        let ev = Evaluator::new(&doc);
        edits.extend(
            analyze(&doc, &ev, true)
                .edits
                .into_iter()
                .filter(|e| file.places.get(e.line) != Some(&Place::Unmapped)),
        );
    }
    edits
}

fuzz_target!(|data: &[u8]| {
    let Ok(src) = std::str::from_utf8(data) else {
        return;
    };
    let src = src.to_string();
    on_stack(move || {
        let file = from_text(Path::new("f.md"), &src, true);
        let edits = calc_edits(&file);
        let text = apply(&file, &edits).expect("calc's edits apply");
        let after = from_text(Path::new("f.md"), &text, true);
        assert_eq!(
            after.lines.len(),
            file.lines.len(),
            "lines added:\n{src}\n---\n{text}"
        );
        assert_eq!(
            after.endings, file.endings,
            "line endings changed:\n{src}\n---\n{text}"
        );
        for (i, (old, new)) in file.lines.iter().zip(&after.lines).enumerate() {
            match file.places[i] {
                Place::At(c) => assert_eq!(
                    old.get(..c),
                    new.get(..c),
                    "line {} changed before its block's column:\n{src}\n---\n{text}",
                    i + 1
                ),
                _ => assert_eq!(
                    old,
                    new,
                    "line {} outside a writable block changed:\n{src}\n---\n{text}",
                    i + 1
                ),
            }
        }
        assert_eq!(
            shape(&text, &after),
            shape(&src, &file),
            "calc changed how the blocks are read:\n{src}\n---\n{text}"
        );
        assert_eq!(
            after.places, file.places,
            "calc changed what may be written"
        );
        let again = calc_edits(&after);
        assert!(
            again.is_empty(),
            "a second calc edits again: {again:?}\n{src}\n---\n{text}"
        );
    });
});
