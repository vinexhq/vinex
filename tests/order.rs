//! Order independence (M1b design §6, phase 2): for random small files, every
//! order of evaluation gives the same values, the same errors and the same
//! cycle paths. The files mix values, a table with computed columns and a
//! function, and the operations that could hide a cycle: `IFERROR`, `IS…`,
//! `COUNT`, `&`, `XLOOKUP`, `AND`/`OR`, `??`, aggregates and table reads.

use vinex::doc::{parse_doc, SrcLine};
use vinex::eval::Evaluator;
use vinex::value::{display, Value};

/// A small deterministic generator (xorshift64*), so a failure names its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
}

const VALUES: usize = 5;
const ROWS: usize = 3;
const GRID: usize = 4;

/// Where an expression is written: a value, a computed column (the row's
/// own columns, `row()` and `prev()` can be read) or a grid cell (cell
/// references and ranges can be read).
#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Value,
    Row,
    Grid,
}

/// A random expression.
fn expr(rng: &mut Rng, depth: usize, scope: Scope) -> String {
    if depth == 0 || rng.below(3) == 0 {
        return atom(rng, scope);
    }
    let mut e = || expr(rng, depth - 1, scope);
    let (x, y, z) = (e(), e(), e());
    match rng.below(19) {
        0 => format!("{x} + {y}"),
        1 => format!("IF({x} > 2, {y}, {z})"),
        2 => format!("IFERROR({x}, {y})"),
        3 => format!("IF(ISERROR({x}), {y}, 1)"),
        4 => format!("IF(ISNUMBER({x}), 2, {y})"),
        5 => format!("COUNT([{x}, {y}])"),
        6 => format!("LEN({x} & \"\")"),
        7 => format!("XLOOKUP({x}, [1, 2, 3], [{y}, 5, {z}], 9)"),
        8 => format!("IF(AND({x} > 1, {y} > 1), 1, 0)"),
        9 => format!("IF({x} > 1 or {y} > 1, 1, 0)"),
        10 => format!("IF({x} > 1 and {y} > 1, 1, 0)"),
        11 => format!("({x} ?? {y})"),
        12 => format!("f({x})"),
        13 => format!("IFNA({x}, {y})"),
        14 if rng.below(3) == 0 => format!("ROWS(t where a > {x})"),
        15 => format!("h({x})"),
        16 => format!("IFS({x} > 2, {y}, {x} > 1, {z}, true, 0)"),
        17 => format!("SWITCH({x}, 1, {y}, 2, {z}, 0)"),
        _ => format!("({x} * 2 - {y})"),
    }
}

fn atom(rng: &mut Rng, scope: Scope) -> String {
    let extra = match scope {
        Scope::Value => 0,
        Scope::Row => 4,
        Scope::Grid => 3,
    };
    let n = rng.below(22 + extra);
    match (n, scope) {
        (0..=5, _) => format!("{}", rng.below(4) + 1),
        (6..=9, _) => format!("v{}", rng.below(VALUES)),
        (10 | 11, _) => format!("t[{}].{}", rng.below(ROWS) + 1, rng.pick(&["a", "b", "c"])),
        (12, _) => format!("SUM(t.{})", rng.pick(&["a", "b", "c"])),
        (13, _) => "blank".to_string(),
        (14, _) => "(1 / 0)".to_string(),
        (15, _) => "\"x\"".to_string(),
        (16, _) => "nosuch".to_string(),
        (17..=19, _) => "t.a".to_string(),
        (20, _) => format!("gg.B{}", rng.below(GRID) + 1),
        (21, _) => format!("SUM(gg.B1:B{})", rng.below(GRID) + 1),
        (_, Scope::Row) => match n {
            22 | 23 => rng.pick(&["a", "b", "c"]).to_string(),
            24 => "(prev(b) ?? 0)".to_string(),
            _ => "t[1 + MOD(row(), 3)].b".to_string(),
        },
        (_, Scope::Grid) => match n {
            22 | 23 => format!("B{}", rng.below(GRID) + 1),
            _ => format!("SUM(B{}:B{GRID})", rng.below(GRID) + 1),
        },
        (_, Scope::Value) => unreachable!(),
    }
}

/// A random file. Each value `vK` has a reader `rK = IFERROR(vK, 0)`, so
/// the test can check that whatever reads a cycle is that cycle.
fn file(rng: &mut Rng) -> String {
    let mut s = String::from("# vinex 0.1\n");
    s.push_str(&format!(
        "fn f(x) = IF(x > 1, x + v{}, 0)\n",
        rng.below(VALUES)
    ));
    // Calls itself when given more than 2.
    s.push_str("fn h(x) = IF(x > 2, h(x - 1), x)\n");
    for i in 0..VALUES {
        s.push_str(&format!("v{i} = {}\n", expr(rng, 2, Scope::Value)));
        s.push_str(&format!("r{i} = IFERROR(v{i}, 0)\n"));
    }
    s.push_str("table t\n");
    s.push_str(&format!(
        "| a | b = {} | c = {} |\n| - | - | - |\n",
        expr(rng, 2, Scope::Row),
        expr(rng, 2, Scope::Row)
    ));
    for r in 0..ROWS {
        s.push_str(&format!("| {} | | |\n", r + 1));
    }
    s.push_str("grid gg\n");
    for k in 1..=GRID {
        s.push_str(&format!("  B{k}: = {}\n", expr(rng, 1, Scope::Grid)));
    }
    s
}

#[derive(Clone, Copy, Debug)]
enum Target {
    Value(usize),
    Reader(usize),
    Cell(usize, usize),
    Column(usize),
    Table,
    Grid(usize),
}

/// A value's display; an error's code, message, origin and the places it
/// passed through (its `cause`, after ` via `).
fn shown(v: &Value, ev: &Evaluator) -> String {
    match v {
        Value::Error(e) => {
            let at = e.origin.map(|(s, span)| ev.source(s).loc(span.0));
            let (frames, omitted) = e.cause();
            let names: Vec<String> = frames.iter().map(|f| ev.frame_name(f)).collect();
            format!("!{}: {} at {at:?} via {names:?} +{omitted}", e.code, e.msg)
        }
        v => display(v, &ev.reg),
    }
}

/// Every target's result, evaluating them in `order`.
fn evaluate(text: &str, targets: &[Target], order: &[usize]) -> Vec<String> {
    let lines: Vec<SrcLine> = text
        .lines()
        .enumerate()
        .map(|(no, l)| SrcLine::new(no, l))
        .collect();
    let doc = parse_doc(&lines);
    assert!(
        doc.diags.iter().all(|d| d.code != "parse"),
        "the generator wrote a parse error: {:?}\n{text}",
        doc.diags
    );
    for k in 0..VALUES {
        assert_eq!(doc.values[2 * k].name, format!("v{k}"));
        assert_eq!(doc.values[2 * k + 1].name, format!("r{k}"));
    }
    let ev = Evaluator::new(&doc);
    let mut out = vec![String::new(); targets.len()];
    for &i in order {
        let v = match targets[i] {
            Target::Value(k) => ev.value(2 * k),
            Target::Reader(k) => ev.value(2 * k + 1),
            Target::Cell(r, c) => ev.cell(0, r, c),
            Target::Column(c) => ev.column(0, c),
            Target::Table => ev.table(0),
            Target::Grid(r) => ev.grid_cell(0, r + 1, 2),
        };
        out[i] = shown(&v, &ev);
    }
    out
}

#[test]
fn every_order_of_evaluation_gives_the_same_results() {
    let mut targets: Vec<Target> = (0..VALUES).map(Target::Value).collect();
    targets.extend((0..VALUES).map(Target::Reader));
    targets.extend((0..GRID).map(Target::Grid));
    for r in 0..ROWS {
        targets.push(Target::Cell(r, 1));
        targets.push(Target::Cell(r, 2));
    }
    targets.extend([Target::Column(1), Target::Column(2), Target::Table]);
    let (mut cycles, mut files) = (0, 0);
    for seed in 1..=500u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let text = file(&mut rng);
        let forward: Vec<usize> = (0..targets.len()).collect();
        let first = evaluate(&text, &targets, &forward);
        let mut orders = vec![forward.iter().rev().copied().collect::<Vec<_>>()];
        for _ in 0..10 {
            let mut o = forward.clone();
            for i in (1..o.len()).rev() {
                o.swap(i, rng.below(i + 1));
            }
            orders.push(o);
        }
        for order in orders {
            let got = evaluate(&text, &targets, &order);
            for (i, t) in targets.iter().enumerate() {
                assert_eq!(
                    got[i], first[i],
                    "seed {seed}: {t:?} differs when evaluated in order {order:?}\n{text}"
                );
            }
        }
        // A cycle wins at the point of reading: `rK` reads `vK`.
        for k in 0..VALUES {
            if first[k].starts_with("!cycle") {
                // The same error; `rK`'s passed through `vK`.
                let error = |s: &str| s.split(" via ").next().unwrap_or_default().to_string();
                assert_eq!(
                    error(&first[VALUES + k]),
                    error(&first[k]),
                    "seed {seed}: r{k} reads v{k}, a cycle, and isn't that cycle\n{text}"
                );
            }
        }
        files += 1;
        cycles += usize::from(first.iter().any(|s| s.starts_with("!cycle")));
    }
    // The generator must make cycles often enough to test them.
    assert!(
        cycles * 5 >= files,
        "only {cycles} of {files} files had a cycle"
    );
}
