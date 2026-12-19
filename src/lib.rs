//! vinex: plain-text reactive calculations. See SPEC.md.

pub mod ast;
pub mod commands;
pub mod dates;
pub mod doc;
pub mod edit;
pub mod emoji;
pub mod eval;
pub mod explain;
pub mod files;
pub mod fmt;
pub mod functions;
pub mod iso4217;
pub mod lexer;
pub mod limits;
pub mod lookalike;
pub mod markdown;
pub mod mcp;
pub mod num;
pub mod ops;
pub mod parser;
pub mod report;
pub mod resolve;
pub mod root;
pub mod text;
pub mod tools;
pub mod units;
pub mod util;
pub mod value;

/// Stack of the thread the CLI works on (design `plans/m1b-evaluator.md`
/// §3.3). Evaluation uses its own work stack; what still recurses is bounded
/// by the nesting limit of 256 (parsing, and showing values). A debug build
/// needs about 8 MB for the deepest files (macOS arm64, about 30 KB per
/// level of nesting); the test `the_deepest_files_need_at_most_half_the_cli_stack`
/// checks on every OS CI runs that they fit in half of this.
pub const STACK_SIZE: usize = 32 << 20;
