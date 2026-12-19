//! Fuzz target: `vinex fmt` on an arbitrary document, read as a `.vx` file
//! and as Markdown. When `fmt` refuses it (a static `parse`, `limit` or
//! `fence-attribute` error, text over the size limit) or it runs out of the
//! small resource limits, nothing is checked. Otherwise (design §6):
//! 1. idempotence: formatting the result changes nothing;
//! 2. meaning: every value's and cell's JSON, and every error, is the same
//!    before and after, as SPEC §14.7 compares diagnostics: lines taken
//!    through `fmt`'s line map, columns left out, an error by its code,
//!    severity, names and line, not by message or hint; `pragma` and
//!    `short-row`, which rules 1 and 7 remove, may go but never come (a
//!    `short-row` that appears is a lost cell);
//! 3. `fmt`'s own meaning check never fails: an `internal` answer would be a
//!    bug in its rules.
#![no_main]

use libfuzzer_sys::fuzz_target;
use serde_json::Value as Json;
use std::path::Path;
use vinex::doc::{parse_doc, Sev};
use vinex::eval::Evaluator;
use vinex::files::{from_text, File};
use vinex::fmt::{format, FmtError, Formatted};
use vinex::limits::{self, Counting, Limits};
use vinex::report::analyze;

/// Memory in use is counted, as in the CLI, for the memory limit.
#[global_allocator]
static ALLOC: Counting<std::alloc::System> = Counting(std::alloc::System);

/// The `calc` target's small limits: a run is seconds at most.
const LIMITS: Limits = Limits {
    steps: 10_000_000,
    memory: 256 << 20,
    timeout: None,
};

/// The `calc` target's stack (measured there, with a 3x margin).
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

/// An error as the meaning check compares it: 1-based line, code, whether
/// it is an error, names.
type Said = (usize, String, bool, Option<String>);

/// Every value and cell (JSON), and every diagnostic `check` reports, of
/// each unit of `file`; lines through `line` (1-based in, 1-based out).
fn observe(file: &File, line: &dyn Fn(u64) -> u64) -> (Vec<Json>, Vec<Said>) {
    let mut values = Vec::new();
    let mut errors = Vec::new();
    for unit in &file.units {
        let doc = parse_doc(&unit.lines);
        let ev = Evaluator::new(&doc);
        let a = analyze(&doc, &ev, file.markdown);
        values.extend((0..doc.values.len()).map(|i| ev.json(&ev.value(i))));
        for (t, table) in doc.tables.iter().enumerate() {
            for r in 0..table.rows.len() {
                for c in 0..table.cols.len() {
                    values.push(ev.json(&ev.cell(t, r, c)));
                }
            }
        }
        for (g, grid) in doc.grids.iter().enumerate() {
            for &(row, col) in grid.cells.keys() {
                values.push(ev.json(&ev.grid_cell(g, row, col)));
            }
        }
        errors.extend(a.diags.iter().map(|d| {
            let at = line(d.line as u64 + 1) as usize;
            (at, d.code.clone(), d.sev == Sev::Error, d.name.clone())
        }));
    }
    for v in &mut values {
        located(v, line);
    }
    errors.sort();
    (values, errors)
}

/// `v` as the meaning check compares it: in every object that says where
/// something is (an error, a `cause` frame), `line` through `line`, no
/// `col`, and an error's `message` and `hint` left out. Walked without
/// recursing.
fn located(v: &mut Json, line: &dyn Fn(u64) -> u64) {
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        match v {
            Json::Object(o) => {
                if let Some(Json::Number(n)) = o.get("line") {
                    if let Some(l) = n.as_u64() {
                        o.insert("line".into(), Json::from(line(l)));
                    }
                    o.remove("col");
                }
                if o.contains_key("code") {
                    o.remove("message");
                    o.remove("hint");
                }
                stack.extend(o.values_mut());
            }
            Json::Array(a) => stack.extend(a.iter_mut()),
            _ => {}
        }
    }
}

/// `src` laid out, or `None` when `fmt` refuses it or runs out.
fn formatted(file: &File) -> Option<Formatted> {
    if file.diags.iter().any(|d| d.sev == Sev::Error) {
        return None;
    }
    match format(file) {
        Ok(f) => Some(f),
        Err(FmtError::Refused(_) | FmtError::TooLarge | FmtError::Resource) => None,
        Err(FmtError::Internal(m)) => {
            panic!("fmt's meaning check failed: {m}")
        }
    }
}

fn check(src: &str, markdown: bool) {
    limits::start_file();
    let file = from_text(Path::new("f"), src, markdown);
    let Some(f) = formatted(&file) else {
        return;
    };
    if limits::exceeded().is_some() {
        return;
    }
    // (1) A second `fmt` changes nothing.
    let out = from_text(Path::new("f"), &f.text, markdown);
    limits::start_file();
    if let Some(again) = formatted(&out) {
        assert!(
            again.changes.is_empty(),
            "a second fmt changes the text: {:?}\n{src}\n---\n{}",
            again.changes,
            f.text
        );
    }
    if limits::exceeded().is_some() {
        return;
    }
    // (2) Every value, cell and error means the same.
    limits::start_file();
    let moved = |l: u64| {
        let k = l.saturating_sub(1) as usize;
        f.map.get(k).map_or(l, |&m| m as u64 + 1)
    };
    let before = observe(&file, &moved);
    if limits::exceeded().is_some() {
        return;
    }
    limits::start_file();
    let after = observe(&out, &|l| l);
    if limits::exceeded().is_some() {
        return;
    }
    assert_eq!(
        before.0, after.0,
        "fmt changed a value:\n{src}\n---\n{}",
        f.text
    );
    let fixed = |s: &&Said| s.1 == "pragma" || s.1 == "short-row";
    let kept = |v: &[Said]| v.iter().filter(|s| !fixed(s)).cloned().collect::<Vec<_>>();
    assert_eq!(
        kept(&before.1),
        kept(&after.1),
        "fmt changed an error:\n{src}\n---\n{}",
        f.text
    );
    let came: Vec<&Said> = after
        .1
        .iter()
        .filter(fixed)
        .filter(|s| !before.1.contains(s))
        .collect();
    assert!(
        came.is_empty(),
        "fmt made {came:?}:\n{src}\n---\n{}",
        f.text
    );
}

fuzz_target!(|data: &[u8]| {
    let Ok(src) = std::str::from_utf8(data) else {
        return;
    };
    let src = src.to_string();
    on_stack(move || {
        check(&src, false);
        check(&src, true);
    });
});
