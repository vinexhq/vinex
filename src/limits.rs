//! Resource limits (§14.6).
//!
//! They never change a result, only whether a command finishes: running out
//! stops the work on the current file, which then fails with
//! `error[resource]` and is not written. Steps are counted per file; the
//! time limit is for the whole command. The budget belongs to the thread
//! doing the work.

use std::cell::Cell;

/// Evaluation steps allowed per file by default: about 15 minutes of work.
pub const DEFAULT_STEPS: u64 = 10_000_000_000;

/// The limits a command runs under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub steps: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            steps: DEFAULT_STEPS,
        }
    }
}

/// The limit that stopped the work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exceeded {
    Steps(u64),
}

impl Exceeded {
    /// What ran out for `what` (`` `model.vx` ``), and the flag that
    /// raises it.
    pub fn message(self, what: &str) -> String {
        match self {
            Exceeded::Steps(n) => format!(
                "{what} needs more than {} evaluation steps; raise the limit with --max-steps",
                crate::num::group_thousands(&n.to_string())
            ),
        }
    }
}

struct Budget {
    limits: Cell<Limits>,
    steps: Cell<u64>,
    exceeded: Cell<Option<Exceeded>>,
}

thread_local! {
    static BUDGET: Budget = const {
        Budget {
            limits: Cell::new(Limits {
                steps: DEFAULT_STEPS,
            }),
            steps: Cell::new(0),
            exceeded: Cell::new(None),
        }
    };
}

/// Sets the limits for this thread's work.
pub fn set(limits: Limits) {
    BUDGET.with(|b| b.limits.set(limits));
    start_file();
}

/// Starts the work on a file: its steps start from zero.
pub fn start_file() {
    BUDGET.with(|b| {
        b.steps.set(0);
        b.exceeded.set(None);
    });
}

/// The limit that stopped the work on the current file, if any.
pub fn exceeded() -> Option<Exceeded> {
    BUDGET.with(|b| b.exceeded.get())
}

/// Counts `n` evaluation steps; `false` once a limit is exceeded.
pub fn step(n: u64) -> bool {
    BUDGET.with(|b| {
        if b.exceeded.get().is_some() {
            return false;
        }
        let steps = b.steps.get().saturating_add(n);
        b.steps.set(steps);
        let max = b.limits.get().steps;
        if steps > max {
            b.exceeded.set(Some(Exceeded::Steps(max)));
            return false;
        }
        true
    })
}
