//! Fuzz target: `vinex calc` round trip on an arbitrary `.vx` document.
//! Applying calc's edits must not change any value or error, and a second
//! calc must make no edits.
#![no_main]

use libfuzzer_sys::fuzz_target;
use std::path::Path;
use vinex::doc::{parse_doc, Doc, Sev};
use vinex::eval::Evaluator;
use vinex::files::{apply, from_text};
use vinex::report::{analyze, Analysis};
use vinex::value::display;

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

/// Every value's and cell's display, and every error (code, line, message),
/// as `check` sees them. Not the column: writing a computed cell moves the
/// cells after it on the line.
fn observe(src: &str) -> (Vec<String>, Vec<(String, usize, String)>, Analysis) {
    let file = from_text(Path::new("f.vx"), src, false);
    let doc: Doc = parse_doc(&file.units[0].lines);
    let ev = Evaluator::new(&doc);
    let a = analyze(&doc, &ev, false);
    let mut values: Vec<String> = (0..doc.values.len())
        .map(|i| display(&ev.value(i), &ev.reg))
        .collect();
    for (t, table) in doc.tables.iter().enumerate() {
        for r in 0..table.rows.len() {
            for c in 0..table.cols.len() {
                values.push(display(&ev.cell(t, r, c), &ev.reg));
            }
        }
    }
    let errors = a
        .diags
        .iter()
        .filter(|d| d.sev == Sev::Error)
        .map(|d| (d.code.clone(), d.line, d.msg.clone()))
        .collect();
    (values, errors, a)
}

fuzz_target!(|data: &[u8]| {
    let Ok(src) = std::str::from_utf8(data) else {
        return;
    };
    let src = src.to_string();
    on_cli_stack(move || {
        let file = from_text(Path::new("f.vx"), &src, false);
        let (values, errors, a) = observe(&src);
        let text = apply(&file, &a.edits).expect("calc's edits apply");
        // The version line, when added, moves every line down one.
        let shift = usize::from(a.edits.iter().any(|e| e.insert));
        let errors: Vec<_> = errors
            .into_iter()
            .map(|(code, line, msg)| (code, line + shift, msg))
            .collect();
        let (values2, errors2, a2) = observe(&text);
        assert_eq!(values, values2, "calc changed a value:\n{src}\n---\n{text}");
        assert_eq!(errors, errors2, "calc changed an error:\n{src}\n---\n{text}");
        assert!(
            a2.edits.is_empty(),
            "a second calc edits again: {:?}\n{text}",
            a2.edits
        );
    });
});
