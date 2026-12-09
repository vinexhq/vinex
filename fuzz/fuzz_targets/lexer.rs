//! Fuzz target: the expression lexer on arbitrary UTF-8.
#![no_main]

use libfuzzer_sys::fuzz_target;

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
        let _ = vinex::lexer::lex(&src);
    });
});
