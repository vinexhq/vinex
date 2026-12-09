//! Fuzz target: parse an arbitrary expression and evaluate it against an
//! empty document, then display it, as `vinex eval` does.
#![no_main]

use libfuzzer_sys::fuzz_target;
use vinex::doc::{parse_doc, Source};
use vinex::eval::{Ctx, Evaluator};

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
    let src = src.to_owned();
    on_stack(move || {
        let doc = parse_doc(&[]);
        let mut ev = Evaluator::new(&doc);
        let id = ev.add_source(Source {
            text: src.clone(),
            map: vec![(0, usize::MAX, 0)],
        });
        if let Ok(e) = vinex::parser::parse_expression(&src, &ev.reg) {
            let v = ev.eval(&e, Ctx::top(id));
            let _ = vinex::value::display(&v, &ev.reg);
            let _ = vinex::value::to_json(&v, &ev.reg);
        }
    });
});
