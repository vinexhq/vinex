// A fixture for scripts/mutants.py (tests/builtins.rs reads it as text; it
// isn't compiled). `run/` is a cargo-mutants run that mutated this file.
// KNOWN.md recorded the survivor in `clamp` when `clamp` started on line 3:
// these seven lines were added above it since.
//
//
//
//
//
pub fn clamp(n: i64, top: i64) -> i64 {
    if n > top {
        return top;
    }
    n
}

pub fn half(n: i64) -> i64 {
    n / 2
}
