//! Fuzz target: `vinex calc` round trip on an arbitrary `.vx` or Markdown
//! document. Applying calc's edits must not change any value (exactly) or
//! error, and a second calc must make no edits. `set --write` is not fuzzed
//! (fuzz/KNOWN.md). Inputs that run out of the small resource limits are
//! skipped, as `calc` writes nothing for them.
#![no_main]

use libfuzzer_sys::fuzz_target;
use std::path::Path;
use vinex::doc::{parse_doc, Doc, Sev};
use vinex::eval::Evaluator;
use vinex::files::{apply, from_text, Edit, Kind, Place};
use vinex::limits::{self, Counting, Limits};
use vinex::report::analyze;

/// Memory in use is counted, as in the CLI, for the memory limit.
#[global_allocator]
static ALLOC: Counting<std::alloc::System> = Counting(std::alloc::System);

/// Small resource limits (design §3.3): a run is seconds at most, and far
/// below libFuzzer's `-rss_limit_mb`, sanitizer overhead included.
const LIMITS: Limits = Limits {
    steps: 10_000_000,
    memory: 256 << 20,
    timeout: None,
};

/// Stack of the fuzzing thread. Sanitizer builds have their own frame sizes,
/// so this is measured here rather than taken from the CLI: the deepest
/// inputs (every kind of nesting 256 deep, as in `tests/evaluator.rs`, and
/// 50,000 values holding each other) need at most 2.5 MB in this build
/// (ASan, macOS arm64); 8 MB leaves a 3x margin.
const STACK: usize = 8 << 20;

/// Runs `work` on a thread with [`STACK`] and the [`LIMITS`], and re-raises
/// its panic so libFuzzer reports the crash.
fn on_stack(work: impl FnOnce() + Send + 'static) {
    let worker = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            limits::set(LIMITS);
            work()
        })
        .expect("start worker thread");
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
}

type Errors = Vec<(String, usize, String)>;

/// Every value and cell exactly (JSON, with the exact fraction), and every
/// error (code, line, message), as `check` sees them, over all the units of
/// the file; and calc's edits. Not the error column: writing a computed cell
/// moves the cells after it on the line.
fn observe(src: &str, markdown: bool) -> (Vec<String>, Errors, Vec<Edit>) {
    let file = from_text(Path::new("f"), src, markdown);
    let mut values = Vec::new();
    let mut errors = Vec::new();
    let mut edits = Vec::new();
    for unit in &file.units {
        let doc: Doc = parse_doc(&unit.lines);
        let ev = Evaluator::new(&doc);
        let a = analyze(&doc, &ev, markdown);
        values.extend((0..doc.values.len()).map(|i| ev.json(&ev.value(i)).to_string()));
        for (t, table) in doc.tables.iter().enumerate() {
            for r in 0..table.rows.len() {
                for c in 0..table.cols.len() {
                    values.push(ev.json(&ev.cell(t, r, c)).to_string());
                }
            }
        }
        errors.extend(
            a.diags
                .iter()
                .filter(|d| d.sev == Sev::Error)
                .map(|d| (d.code.clone(), d.line, d.msg.clone())),
        );
        // As `vinex calc`: nothing is written into a block that can't be
        // mapped back.
        edits.extend(
            a.edits
                .into_iter()
                .filter(|e| file.places.get(e.line) != Some(&Place::Unmapped)),
        );
    }
    (values, errors, edits)
}

fuzz_target!(|data: &[u8]| {
    // The first byte picks the mode: odd → Markdown (`vinex` blocks), even → `.vx`.
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let Ok(src) = std::str::from_utf8(rest) else {
        return;
    };
    let markdown = mode & 1 == 1;
    let src = src.to_string();
    on_stack(move || {
        let file = from_text(Path::new("f"), &src, markdown);
        let (values, errors, edits) = observe(&src, markdown);
        // Out of a resource: `calc` would write nothing.
        if limits::exceeded().is_some() {
            return;
        }
        let text = apply(&file, &edits).expect("calc's edits apply");
        // The version line, when added, moves every line down one.
        let shift = usize::from(edits.iter().any(|e| matches!(e.kind, Kind::Insert)));
        let errors: Vec<_> = errors
            .into_iter()
            .map(|(code, line, msg)| (code, line + shift, msg))
            .collect();
        limits::start_file();
        let (values2, errors2, edits2) = observe(&text, markdown);
        if limits::exceeded().is_some() {
            return;
        }
        assert_eq!(values, values2, "calc changed a value:\n{src}\n---\n{text}");
        assert_eq!(
            errors, errors2,
            "calc changed an error:\n{src}\n---\n{text}"
        );
        assert!(
            edits2.is_empty(),
            "a second calc edits again: {edits2:?}\n{text}"
        );
    });
});
