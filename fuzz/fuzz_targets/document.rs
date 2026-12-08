//! Fuzz target: read an arbitrary `.vx` document and evaluate every value
//! and cell, as `vinex check` does.
#![no_main]

use libfuzzer_sys::fuzz_target;
use vinex::doc::{parse_doc, SrcLine};
use vinex::eval::Evaluator;

/// Runs `work` on a thread with the CLI's 1 GB stack, so recursion behaves as
/// in the binary, and re-raises its panic so libFuzzer reports the crash.
fn on_cli_stack(work: impl FnOnce() + Send + 'static) {
    let worker = std::thread::Builder::new()
        .stack_size(1 << 30)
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
        .map(|(no, text)| SrcLine {
            no,
            text: text.to_string(),
        })
        .collect();
    on_cli_stack(move || {
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        let _ = vinex::report::analyze(&doc, &ev, false);
    });
});
