//! Fuzz target: evaluate everything an arbitrary `.vx` document declares,
//! in two orders. Every value, cell, column, table and grid cell must be the
//! same whichever is evaluated first (§6.6), and nothing may crash or run
//! away: steps and memory are bounded by small resource limits (§14.6), and
//! an input that runs out of them is skipped.
#![no_main]

use libfuzzer_sys::fuzz_target;
use vinex::doc::{parse_doc, Doc, SrcLine};
use vinex::eval::Evaluator;
use vinex::limits::{self, Counting, Limits};

/// Memory in use is counted, as in the CLI, for the memory limit.
#[global_allocator]
static ALLOC: Counting<std::alloc::System> = Counting(std::alloc::System);

/// Small limits (design §3.3): a run is seconds at most, and far below
/// libFuzzer's `-rss_limit_mb`, sanitizer overhead included.
const LIMITS: Limits = Limits {
    steps: 10_000_000,
    memory: 256 << 20,
    timeout: None,
};

/// Stack of the fuzzing thread, as in the other targets (2.5 MB measured
/// for the deepest inputs under ASan; 8 MB leaves a 3x margin).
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

/// Something a command can ask for.
#[derive(Clone, Copy)]
enum Target {
    Value(usize),
    Cell(usize, usize, usize),
    Column(usize, usize),
    Table(usize),
    Grid(usize, usize, usize),
}

fn targets(doc: &Doc) -> Vec<Target> {
    let mut out: Vec<Target> = (0..doc.values.len()).map(Target::Value).collect();
    for (t, table) in doc.tables.iter().enumerate() {
        out.push(Target::Table(t));
        for c in 0..table.cols.len() {
            out.push(Target::Column(t, c));
            out.extend((0..table.rows.len()).map(|r| Target::Cell(t, r, c)));
        }
    }
    for (g, grid) in doc.grids.iter().enumerate() {
        out.extend(
            grid.cells
                .keys()
                .map(|&(row, col)| Target::Grid(g, row, col)),
        );
    }
    out
}

/// Every target's JSON, evaluated in `order` with a fresh evaluator; `None`
/// when that ran out of a resource limit.
fn observe(doc: &Doc, targets: &[Target], order: &[usize]) -> Option<Vec<String>> {
    limits::start_file();
    let ev = Evaluator::new(doc);
    let mut out = vec![String::new(); targets.len()];
    for &i in order {
        let v = match targets[i] {
            Target::Value(i) => ev.value(i),
            Target::Cell(t, r, c) => ev.cell(t, r, c),
            Target::Column(t, c) => ev.column(t, c),
            Target::Table(t) => ev.table(t),
            Target::Grid(g, row, col) => ev.grid_cell(g, row, col),
        };
        out[i] = ev.json(&v).to_string();
    }
    limits::exceeded().is_none().then_some(out)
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
    let src = src.to_string();
    on_stack(move || {
        let doc = parse_doc(&lines);
        let targets = targets(&doc);
        let forward: Vec<usize> = (0..targets.len()).collect();
        let backward: Vec<usize> = forward.iter().rev().copied().collect();
        let (Some(a), Some(b)) = (
            observe(&doc, &targets, &forward),
            observe(&doc, &targets, &backward),
        ) else {
            return;
        };
        assert_eq!(a, b, "the order of evaluation changed a result:\n{src}");
    });
});
