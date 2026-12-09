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

/// A random expression. `row` is true inside the table's computed columns,
/// where the row's own columns and `row()` can be read.
fn expr(rng: &mut Rng, depth: usize, row: bool) -> String {
    if depth == 0 || rng.below(3) == 0 {
        return atom(rng, row);
    }
    let mut e = || expr(rng, depth - 1, row);
    let (x, y, z) = (e(), e(), e());
    match rng.below(16) {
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
        _ => format!("({x} * 2 - {y})"),
    }
}

fn atom(rng: &mut Rng, row: bool) -> String {
    match rng.below(if row { 24 } else { 20 }) {
        0..=5 => format!("{}", rng.below(4) + 1),
        6..=9 => format!("v{}", rng.below(VALUES)),
        10 | 11 => format!("t[{}].{}", rng.below(ROWS) + 1, rng.pick(&["a", "b", "c"])),
        12 => format!("SUM(t.{})", rng.pick(&["a", "b", "c"])),
        13 => "blank".to_string(),
        14 => "(1 / 0)".to_string(),
        15 => "\"x\"".to_string(),
        16 => "nosuch".to_string(),
        17..=19 => "t.a".to_string(),
        20 | 21 => rng.pick(&["a", "b", "c"]).to_string(),
        22 => "(prev(b) ?? 0)".to_string(),
        _ => "t[1 + MOD(row(), 3)].b".to_string(),
    }
}

fn file(rng: &mut Rng) -> String {
    let mut s = String::from("# vinex 0.1\n");
    s.push_str(&format!(
        "fn f(x) = IF(x > 1, x + v{}, 0)\n",
        rng.below(VALUES)
    ));
    for i in 0..VALUES {
        s.push_str(&format!("v{i} = {}\n", expr(rng, 2, false)));
    }
    s.push_str("table t\n");
    s.push_str(&format!(
        "| a | b = {} | c = {} |\n| - | - | - |\n",
        expr(rng, 2, true),
        expr(rng, 2, true)
    ));
    for r in 0..ROWS {
        s.push_str(&format!("| {} | | |\n", r + 1));
    }
    s
}

#[derive(Clone, Copy, Debug)]
enum Target {
    Value(usize),
    Cell(usize, usize),
    Column(usize),
    Table,
}

fn shown(v: &Value, ev: &Evaluator) -> String {
    match v {
        Value::Error(e) => {
            let at = e.origin.map(|(s, span)| ev.source(s).loc(span.0));
            format!("!{}: {} at {at:?}", e.code, e.msg)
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
    let ev = Evaluator::new(&doc);
    let mut out = vec![String::new(); targets.len()];
    for &i in order {
        let v = match targets[i] {
            Target::Value(k) => ev.value(k),
            Target::Cell(r, c) => ev.cell(0, r, c),
            Target::Column(c) => ev.column(0, c),
            Target::Table => ev.table(0),
        };
        out[i] = shown(&v, &ev);
    }
    out
}

#[test]
fn every_order_of_evaluation_gives_the_same_results() {
    let mut targets: Vec<Target> = (0..VALUES).map(Target::Value).collect();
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
        files += 1;
        cycles += usize::from(first.iter().any(|s| s.starts_with("!cycle")));
    }
    // The generator must make cycles often enough to test them.
    assert!(
        cycles * 5 >= files,
        "only {cycles} of {files} files had a cycle"
    );
}
