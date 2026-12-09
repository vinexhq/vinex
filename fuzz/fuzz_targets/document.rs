//! Fuzz target: read an arbitrary `.vx` document and evaluate every value
//! and cell, as `vinex check` does.
#![no_main]

use libfuzzer_sys::fuzz_target;
use vinex::doc::{parse_doc, SrcLine};
use vinex::eval::Evaluator;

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

fuzz_target!(|data: &[u8]| {
    let Ok(src) = std::str::from_utf8(data) else {
        return;
    };
    let lines: Vec<SrcLine> = src
        .lines()
        .enumerate()
        .map(|(no, text)| SrcLine::new(no, text))
        .collect();
    on_stack(move || {
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        let _ = vinex::report::analyze(&doc, &ev, false);
    });
});
