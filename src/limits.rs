//! Resource limits (§14.6): evaluation steps and memory.
//!
//! They never change a result, only whether a command finishes: running out
//! stops the work on the current file, which then fails with
//! `error[resource]` and is not written. Steps are counted per file; the
//! time limit is for the whole command. The budget belongs to the thread
//! doing the work.

use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Evaluation steps allowed per file by default: about 15 minutes of work.
pub const DEFAULT_STEPS: u64 = 10_000_000_000;

/// Memory allowed by default, in bytes (2 GB).
pub const DEFAULT_MEMORY: usize = 2 << 30;

/// The limits a command runs under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub steps: u64,
    /// Bytes in use, as the [`Counting`] allocator counts them.
    pub memory: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            steps: DEFAULT_STEPS,
            memory: DEFAULT_MEMORY,
        }
    }
}

/// The limit that stopped the work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exceeded {
    Steps(u64),
    Memory(usize),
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
            Exceeded::Memory(n) => format!(
                "{what} needs more than {} of memory; raise the limit with --max-memory",
                show_size(n)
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
                memory: DEFAULT_MEMORY,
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

/// Takes back the limit that stopped the work, if any, so other work can
/// go on (for work whose result is optional, once it has stopped).
pub fn forgive() -> Option<Exceeded> {
    BUDGET.with(|b| b.exceeded.take())
}

/// Counts `n` evaluation steps and checks the memory in use; `false` once a
/// limit is exceeded.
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
        within(b)
    })
}

/// Checks the memory limit (for work that isn't evaluation: parsing,
/// building output); `false` once a limit is exceeded.
pub fn check() -> bool {
    BUDGET.with(|b| b.exceeded.get().is_none() && within(b))
}

/// Whether `bytes` more fit in the memory limit; when they don't, the limit
/// is exceeded (checked before a large allocation, such as text that
/// doubles).
pub fn afford(bytes: usize) -> bool {
    BUDGET.with(|b| {
        let max = b.limits.get().memory;
        if b.exceeded.get().is_none() && in_use().saturating_add(bytes) > max {
            b.exceeded.set(Some(Exceeded::Memory(max)));
        }
        b.exceeded.get().is_none()
    })
}

fn within(b: &Budget) -> bool {
    let max = b.limits.get().memory;
    if in_use() > max {
        b.exceeded.set(Some(Exceeded::Memory(max)));
        return false;
    }
    true
}

/// Bytes allocated and not yet freed through [`Counting`].
static IN_USE: AtomicUsize = AtomicUsize::new(0);

/// Bytes in use, as counted by the global allocator (zero when it isn't
/// [`Counting`]).
pub fn in_use() -> usize {
    IN_USE.load(Ordering::Relaxed)
}

/// A global allocator that counts the bytes in use, for the memory limit:
/// `#[global_allocator] static A: Counting<System> = Counting(System);`.
pub struct Counting<A>(pub A);

// SAFETY: every call is passed to the wrapped allocator unchanged; only the
// count of bytes in use is kept on the side.
unsafe impl<A: GlobalAlloc> GlobalAlloc for Counting<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc` is passed on as is.
        let p = unsafe { self.0.alloc(layout) };
        if !p.is_null() {
            IN_USE.fetch_add(layout.size(), Ordering::Relaxed);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract for `alloc_zeroed` is passed on as is.
        let p = unsafe { self.0.alloc_zeroed(layout) };
        if !p.is_null() {
            IN_USE.fetch_add(layout.size(), Ordering::Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract for `dealloc` is passed on as is.
        unsafe { self.0.dealloc(ptr, layout) };
        IN_USE.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller's contract for `realloc` is passed on as is.
        let p = unsafe { self.0.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            IN_USE.fetch_add(new_size, Ordering::Relaxed);
            IN_USE.fetch_sub(layout.size(), Ordering::Relaxed);
        }
        p
    }
}

/// `n` bytes as `512M`, `2G` or `64K`.
fn show_size(n: usize) -> String {
    for (unit, shift) in [("G", 30), ("M", 20), ("K", 10)] {
        if n >= 1 << shift && n.is_multiple_of(1 << shift) {
            return format!("{}{unit}", n >> shift);
        }
    }
    format!("{n} bytes")
}

/// A size given as `512M`, `2G`, `64K` or a number of bytes.
pub fn parse_size(s: &str) -> Result<usize, String> {
    let t = s.trim();
    let (digits, shift) = match t.char_indices().last() {
        Some((i, 'K' | 'k')) => (&t[..i], 10),
        Some((i, 'M' | 'm')) => (&t[..i], 20),
        Some((i, 'G' | 'g')) => (&t[..i], 30),
        _ => (t, 0),
    };
    digits
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_mul(1 << shift))
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("`{s}` is not a size such as 512M or 2G"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_bytes_or_binary_kilo_mega_and_gigabytes() {
        assert_eq!(parse_size("512M"), Ok(512 << 20));
        assert_eq!(parse_size("2G"), Ok(2 << 30));
        assert_eq!(parse_size("64k"), Ok(64 << 10));
        assert_eq!(parse_size("1000"), Ok(1000));
        for bad in ["", "0", "M", "1.5G", "-1M", "1T", "99999999999999999999G"] {
            assert!(parse_size(bad).is_err(), "{bad}");
        }
        assert_eq!(show_size(2 << 30), "2G");
        assert_eq!(show_size(50 << 20), "50M");
        assert_eq!(show_size(1000), "1000 bytes");
    }
}
