//! Resource limits (§14.6): evaluation steps, memory and wall-clock time.
//!
//! They never change a result, only whether a command finishes: running out
//! stops the work on the current file, which then fails with
//! `error[resource]` and is not written. Steps are counted per file; the
//! time limit is for the whole command. The budget belongs to the thread
//! doing the work.

use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
    /// For the whole command; none by default.
    pub timeout: Option<Duration>,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            steps: DEFAULT_STEPS,
            memory: DEFAULT_MEMORY,
            timeout: None,
        }
    }
}

/// The limit that stopped the work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exceeded {
    Steps(u64),
    Memory(usize),
    Time(Duration),
    /// The MCP client cancelled the call (SPEC §15.6).
    Cancelled,
}

impl Exceeded {
    /// What ran out for `what` (`` `model.vx` ``), and how to raise it: the
    /// flag on the command line; for `vinex mcp`, a restart with it.
    pub fn message(self, what: &str, surface: crate::commands::Surface) -> String {
        let (ran_out, flag) = match self {
            Exceeded::Steps(n) => (
                format!(
                    "{what} needs more than {} evaluation steps",
                    crate::num::group_thousands(&n.to_string())
                ),
                "--max-steps",
            ),
            Exceeded::Memory(n) => (
                format!("{what} needs more than {} of memory", show_size(n)),
                "--max-memory",
            ),
            Exceeded::Time(t) => (
                format!("{what} took longer than {}", show_duration(t)),
                "--timeout",
            ),
            // Never sent: a cancelled call gets no response.
            Exceeded::Cancelled => return format!("{what} was cancelled"),
        };
        match surface {
            crate::commands::Surface::Cli => format!("{ran_out}; raise the limit with {flag}"),
            crate::commands::Surface::Mcp => {
                format!("{ran_out}; restart vinex mcp with a higher {flag}")
            }
        }
    }
}

struct Budget {
    limits: Cell<Limits>,
    steps: Cell<u64>,
    exceeded: Cell<Option<Exceeded>>,
    deadline: Cell<Option<Instant>>,
    /// Checks until the clock is read again.
    tick: Cell<u32>,
    /// Set when the work is cancelled (an MCP call's).
    cancel: std::cell::RefCell<Option<Arc<AtomicBool>>>,
}

thread_local! {
    static BUDGET: Budget = const {
        Budget {
            limits: Cell::new(Limits {
                steps: DEFAULT_STEPS,
                memory: DEFAULT_MEMORY,
                timeout: None,
            }),
            steps: Cell::new(0),
            exceeded: Cell::new(None),
            deadline: Cell::new(None),
            tick: Cell::new(0),
            cancel: std::cell::RefCell::new(None),
        }
    };
}

/// How many checks pass between two readings of the clock.
const TICKS: u32 = 1024;

/// Sets the limits for this thread's work, and starts its clock.
pub fn set(limits: Limits) {
    BUDGET.with(|b| {
        b.limits.set(limits);
        // A timeout beyond what the clock can count is no deadline.
        b.deadline
            .set(limits.timeout.and_then(|t| Instant::now().checked_add(t)));
        b.exceeded.set(None);
    });
    start_file();
}

/// The flag that cancels this thread's work from now on (`None`: it can't
/// be cancelled).
pub fn set_cancel(flag: Option<Arc<AtomicBool>>) {
    BUDGET.with(|b| *b.cancel.borrow_mut() = flag);
}

/// Starts the work on a file: its steps start from zero. Time is for the
/// whole command, and a cancellation for all of it: once either is up,
/// every file fails.
pub fn start_file() {
    BUDGET.with(|b| {
        b.steps.set(0);
        if !matches!(
            b.exceeded.get(),
            Some(Exceeded::Time(_) | Exceeded::Cancelled)
        ) {
            b.exceeded.set(None);
        }
        clock(b);
    });
}

/// Whether the work was cancelled; if so, that is the limit exceeded.
fn cancelled(b: &Budget) -> bool {
    let set = b
        .cancel
        .borrow()
        .as_ref()
        .is_some_and(|f| f.load(Ordering::Relaxed));
    if set {
        b.exceeded.set(Some(Exceeded::Cancelled));
    }
    set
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
        if b.exceeded.get().is_some() || cancelled(b) {
            return false;
        }
        let steps = b.steps.get().saturating_add(n);
        b.steps.set(steps);
        let max = b.limits.get().steps;
        if steps > max {
            b.exceeded.set(Some(Exceeded::Steps(max)));
            return false;
        }
        // Many steps at once are work already done (a built-in's long
        // text): read the clock now, not only every `TICKS` checks.
        within(b) && (n < u64::from(TICKS) || clock(b))
    })
}

/// Checks the memory and time limits, reading the clock (for work that
/// isn't evaluation, every so often: reading, parsing, building output);
/// `false` once a limit is exceeded.
pub fn check() -> bool {
    BUDGET.with(|b| b.exceeded.get().is_none() && !cancelled(b) && within(b) && clock(b))
}

/// Reads the clock: `false`, with the time limit exceeded, past the
/// deadline.
fn clock(b: &Budget) -> bool {
    match (b.deadline.get(), b.limits.get().timeout) {
        (Some(deadline), Some(timeout)) if Instant::now() > deadline => {
            b.exceeded.set(Some(Exceeded::Time(timeout)));
            false
        }
        _ => true,
    }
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
    let limits = b.limits.get();
    if in_use() > limits.memory {
        b.exceeded.set(Some(Exceeded::Memory(limits.memory)));
        return false;
    }
    if b.deadline.get().is_some() {
        let tick = b.tick.get();
        b.tick.set((tick + 1) % TICKS);
        if tick == 0 {
            return clock(b);
        }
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
pub fn show_size(n: usize) -> String {
    for (unit, shift) in [("G", 30), ("M", 20), ("K", 10)] {
        if n >= 1 << shift && n.is_multiple_of(1 << shift) {
            return format!("{}{unit}", n >> shift);
        }
    }
    format!("{n} bytes")
}

/// A duration given as `30s`, `500ms`, `2m` or a number of seconds.
pub fn parse_duration(s: &str) -> Result<Duration, String> {
    let t = s.trim();
    let (digits, unit) = match t.find(|c: char| !c.is_ascii_digit()) {
        Some(i) => (&t[..i], &t[i..]),
        None => (t, "s"),
    };
    let n: u64 = digits
        .parse()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("`{s}` is not a duration such as 30s or 500ms"))?;
    match unit {
        "ms" => Ok(Duration::from_millis(n)),
        "s" => Ok(Duration::from_secs(n)),
        "m" => n
            .checked_mul(60)
            .map(Duration::from_secs)
            .ok_or_else(|| format!("`{s}` is too long")),
        _ => Err(format!("`{s}` is not a duration such as 30s or 500ms")),
    }
}

fn show_duration(t: Duration) -> String {
    if t.subsec_millis() == 0 {
        format!("{}s", t.as_secs())
    } else {
        format!("{}ms", t.as_millis())
    }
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
    fn a_cancelled_call_stops_at_its_next_step_or_check() {
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        set(Limits::default());
        set_cancel(Some(flag.clone()));
        assert!(step(1) && check());
        flag.store(true, Ordering::Relaxed);
        assert!(!step(1));
        assert_eq!(exceeded(), Some(Exceeded::Cancelled));
        set(Limits::default());
        set_cancel(Some(flag.clone()));
        assert!(!check());
        assert_eq!(exceeded(), Some(Exceeded::Cancelled));
        // A new file doesn't undo it; a new call (a new flag) does.
        start_file();
        assert!(!step(1));
        set(Limits::default());
        set_cancel(None);
        assert!(step(1) && check());
        assert_eq!(
            Exceeded::Cancelled.message("`m.vx`", crate::commands::Surface::Mcp),
            "`m.vx` was cancelled"
        );
    }

    #[test]
    fn a_large_charge_of_steps_reads_the_clock() {
        // A built-in's work on a long text is charged in one call (one step
        // per 100 bytes): it is not one cheap step of many, so the clock is
        // read then, not only every `TICKS` checks.
        // 50 ms leaves room for a preempted thread before the first
        // step; the sleep is twice that.
        set(Limits {
            timeout: Some(std::time::Duration::from_millis(50)),
            ..Limits::default()
        });
        assert!(step(1));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!step(100_000));
        assert_eq!(
            exceeded(),
            Some(Exceeded::Time(std::time::Duration::from_millis(50)))
        );
        set(Limits::default());
    }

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

    #[test]
    fn durations_are_milliseconds_seconds_or_minutes() {
        assert_eq!(parse_duration("500ms"), Ok(Duration::from_millis(500)));
        assert_eq!(parse_duration("30s"), Ok(Duration::from_secs(30)));
        assert_eq!(parse_duration("2m"), Ok(Duration::from_secs(120)));
        assert_eq!(parse_duration("15"), Ok(Duration::from_secs(15)));
        for bad in ["", "0s", "s", "1.5s", "-1s", "1h", "soon"] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
        assert_eq!(show_duration(Duration::from_millis(300)), "300ms");
        assert_eq!(show_duration(Duration::from_secs(30)), "30s");
    }

    #[test]
    fn a_timeout_beyond_the_clock_is_no_deadline() {
        std::thread::spawn(|| {
            set(Limits {
                timeout: Some(Duration::MAX),
                ..Limits::default()
            });
            assert!(check());
        })
        .join()
        .unwrap();
    }
}
