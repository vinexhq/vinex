//! Fuzz target: the expression lexer on arbitrary UTF-8.
#![no_main]

use libfuzzer_sys::fuzz_target;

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
    let src = src.to_owned();
    on_cli_stack(move || {
        let _ = vinex::lexer::lex(&src);
    });
});
