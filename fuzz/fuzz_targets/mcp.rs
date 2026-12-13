//! Fuzz target: `vinex mcp`'s synchronous core, `Server::handle_line`, on
//! arbitrary lines (the input split at `\n`), through one server per input
//! with small limits and a budget of 16 calls. It checks the framing of
//! every response, which lines get one and with which `id`, that a line
//! without a response changes no file, the shape of tool results, and that
//! nothing outside the root is read or written (SPEC §15).
#![no_main]

use libfuzzer_sys::fuzz_target;
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use vinex::limits::{Counting, Limits};
use vinex::mcp::{Config, Server};

/// Memory in use is counted, as in the CLI, for the memory limit.
#[global_allocator]
static ALLOC: Counting<std::alloc::System> = Counting(std::alloc::System);

/// Each call's limits. Time is checked between steps, so a call can pass
/// its 200 ms by one built-in's work on a long text: with 1,000,000 steps,
/// 16 calls of five passes over a 10,000,000-character text took 8.6 s in
/// the sanitizer build (macOS arm64), too near CI's `-timeout=10`. With
/// 100,000 steps a call builds at most about one such text: 16 calls took
/// 2.6 s.
const LIMITS: Limits = Limits {
    steps: 100_000,
    memory: 256 << 20,
    timeout: Some(Duration::from_millis(200)),
};

/// `--max-output`.
const MAX_OUTPUT: usize = 64 << 10;

/// `tools/call` requests run per input.
const CALL_BUDGET: usize = 16;

/// As in `calc.rs`: the stack of the thread an input runs on.
const STACK: usize = 8 << 20;

/// The marker in `outside.vx`: no response may show it.
const SENTINEL: &str = "SENTINEL_6b1f";

/// The files under the root, by path relative to it, with their bytes.
const FILES: &[(&str, &str)] = &[
    ("a.vx", include_str!("../../examples/pricing.vx")),
    ("b.md", "# b\n\n```vinex\nx = 2 * 3\n```\n"),
    ("sub/c.vx", "# vinex 0.1\ny = 1 + 1  # => 2\n"),
];

/// The symlinks under the root, and their targets (Unix only).
const LINKS: &[(&str, &str)] = &[("link-in.vx", "a.vx"), ("link-out.vx", "../outside.vx")];

const OUTSIDE: &str = "# vinex 0.1\nx = 1  # SENTINEL_6b1f\n";

/// The world: `<world>/outside.vx` and `<world>/root/`.
struct World {
    dir: PathBuf,
}

impl World {
    fn root(&self) -> PathBuf {
        self.dir.join("root")
    }

    /// Made once per process, fresh. A directory already there with this
    /// process's id is an earlier process's (ids are reused), so it goes.
    fn create() -> World {
        let dir = std::env::temp_dir().join(format!("vinex-fuzz-mcp-{}", std::process::id()));
        remove(&dir);
        std::fs::create_dir(&dir).expect("create the fuzz world");
        let dir = dir.canonicalize().expect("resolve the fuzz world");
        std::fs::write(dir.join("outside.vx"), OUTSIDE).unwrap();
        let world = World { dir };
        std::fs::create_dir(world.root()).unwrap();
        world.restore();
        world
    }

    /// Puts every file and link back as it was, by content, and removes
    /// anything else under the root.
    fn restore(&self) {
        let root = self.root();
        for path in entries(&root) {
            let rel = rel(&root, &path);
            let known = FILES.iter().any(|(f, _)| *f == rel)
                || (cfg!(unix) && LINKS.iter().any(|(l, _)| *l == rel))
                || rel == "sub";
            if !known {
                remove(&path);
            }
        }
        let sub = root.join("sub");
        if !std::fs::symlink_metadata(&sub).is_ok_and(|m| m.is_dir()) {
            remove(&sub);
            std::fs::create_dir(&sub).unwrap();
        }
        for (f, text) in FILES {
            let p = root.join(f);
            let same = std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file())
                && std::fs::read(&p).is_ok_and(|b| b == text.as_bytes());
            if !same {
                remove(&p);
                std::fs::write(&p, text).unwrap();
            }
        }
        #[cfg(unix)]
        for (l, target) in LINKS {
            let p = root.join(l);
            if std::fs::read_link(&p).ok().as_deref() != Some(Path::new(target)) {
                remove(&p);
                std::os::unix::fs::symlink(target, &p).unwrap();
            }
        }
    }

    /// Every regular file under the root, with its bytes.
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let root = self.root();
        entries(&root)
            .into_iter()
            .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
            .map(|p| (rel(&root, &p), std::fs::read(&p).unwrap_or_default()))
            .collect()
    }

    /// Assertion 6: outside the root, nothing changed.
    fn check_outside(&self, context: &dyn Fn() -> String) {
        let outside = std::fs::read(self.dir.join("outside.vx")).unwrap_or_default();
        assert!(
            outside == OUTSIDE.as_bytes(),
            "outside.vx changed\n{}",
            context()
        );
        let mut names: Vec<String> = std::fs::read_dir(&self.dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert!(
            names == ["outside.vx", "root"],
            "the world holds {names:?}\n{}",
            context()
        );
    }
}

/// Every entry under `dir`, recursively (links not followed).
fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(read) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in read.filter_map(|e| e.ok()) {
            let p = e.path();
            if std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) {
                todo.push(p.clone());
            }
            out.push(p);
        }
    }
    out
}

fn rel(root: &Path, p: &Path) -> String {
    let r = p.strip_prefix(root).unwrap_or(p);
    r.to_string_lossy().replace('\\', "/")
}

fn remove(p: &Path) {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => {
            let _ = std::fs::remove_dir_all(p);
        }
        Ok(_) => {
            let _ = std::fs::remove_file(p);
        }
        Err(_) => {}
    }
}

fn world() -> &'static World {
    static WORLD: OnceLock<World> = OnceLock::new();
    WORLD.get_or_init(World::create)
}

/// A line read as `serde_json` reads it, without its recursion limit (the
/// server reads 128 levels; serde_json's own limit is lower).
fn parse(line: &[u8]) -> Option<Json> {
    let mut de = serde_json::Deserializer::from_slice(line);
    de.disable_recursion_limit();
    let mut values = de.into_iter::<Json>();
    match (values.next(), values.next()) {
        (Some(Ok(v)), None) => Some(v),
        _ => None,
    }
}

/// What a line's response must say about its `id`.
#[derive(Debug, PartialEq)]
enum Expect {
    /// Nothing asserted beyond the rules for every response.
    Any,
    /// No response: a notification or a client's response.
    None,
    /// A response, if any, carrying this `id`.
    Id(Json),
    /// A response, if any, without an `id` member (none at all in a
    /// 2025-06-18 session).
    NoId,
}

fn expect(raw: &[u8], parsed: Option<&Json>) -> Expect {
    let Some(j) = parsed else {
        return Expect::NoId;
    };
    let Some(o) = j.as_object() else {
        return Expect::NoId;
    };
    // serde_json keeps the last of repeated keys, which the server
    // refuses: an `id` that may be repeated (raw, or hidden by an escape)
    // is not checked.
    let ids = raw.windows(4).filter(|w| *w == b"\"id\"").count();
    let escaped = raw.windows(2).any(|w| w == b"\\u");
    match (o.get("id"), o.contains_key("method")) {
        _ if ids > 1 || escaped => Expect::Any,
        (None, true) => Expect::None,
        (None, false) if o.contains_key("result") || o.contains_key("error") => Expect::None,
        (Some(_), false) if o.contains_key("result") || o.contains_key("error") => Expect::None,
        (Some(id), true) if id.is_string() || id.is_i64() || id.is_u64() => Expect::Id(id.clone()),
        (Some(_), true) => Expect::NoId,
        _ => Expect::Any,
    }
}

/// The revision a line asks for per request, if any.
fn modern(parsed: Option<&Json>) -> bool {
    parsed.is_some_and(|j| {
        j["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] == "2026-07-28"
    })
}

fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}')
}

/// Runs `work` on a thread with [`STACK`], and re-raises its panic so
/// libFuzzer reports the crash.
fn on_stack(work: impl FnOnce() + Send + 'static) {
    let worker = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(work)
        .expect("start worker thread");
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
}

fn run(data: Vec<u8>) {
    let world = world();
    let root = vinex::root::open_root(Some(&world.root())).expect("the fuzz root is served");
    let mut server = Server::new(Config {
        root,
        limits: LIMITS,
        max_output: MAX_OUTPUT,
    });
    server.set_call_budget(CALL_BUDGET);
    let lines: Vec<&[u8]> = data.split(|b| *b == b'\n').collect();
    let mut seen: Vec<(String, Vec<String>)> = Vec::new();
    let mut old_session = false;
    for line in &lines {
        let before = world.snapshot();
        let responses = server.handle_line(line);
        server.take_log();
        seen.push((
            String::from_utf8_lossy(line).into_owned(),
            responses.clone(),
        ));
        let context = || {
            seen.iter()
                .map(|(l, r)| format!("> {l}\n{}", r.join("\n")))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let parsed = parse(line);
        let expect = expect(line, parsed.as_ref());
        // 2. At most one response per line, never `"id":null`.
        assert!(responses.len() <= 1, "several responses\n{}", context());
        if responses.is_empty() {
            // 2a. A line without a response changes no file.
            assert!(
                world.snapshot() == before,
                "a line without a response changed a file\n{}",
                context()
            );
        }
        for r in &responses {
            // 4. One line of UTF-8 JSON, no raw control character.
            assert!(
                !r.chars().any(is_control),
                "a control character\n{}",
                context()
            );
            assert!(!r.contains(SENTINEL), "the sentinel leaked\n{}", context());
            let j: Json = serde_json::from_str(r)
                .unwrap_or_else(|e| panic!("a response isn't JSON ({e})\n{}", context()));
            assert!(j["jsonrpc"] == "2.0", "jsonrpc\n{}", context());
            let result = j.get("result");
            assert!(
                result.is_some() != j.get("error").is_some(),
                "not exactly one of result and error\n{}",
                context()
            );
            assert!(
                j.get("id") != Some(&Json::Null),
                "\"id\":null\n{}",
                context()
            );
            match &expect {
                Expect::Any => {}
                Expect::None => panic!("a response to a line that gets none\n{}", context()),
                Expect::Id(id) => {
                    assert!(j.get("id") == Some(id), "not the line's id\n{}", context())
                }
                Expect::NoId => {
                    assert!(
                        !old_session,
                        "a response without id under 2025-06-18\n{}",
                        context()
                    );
                    assert!(j.get("id").is_none(), "an id it can't have\n{}", context());
                }
            }
            if let Some(result) = result {
                assert!(
                    result.get("resultType").is_some() == modern(parsed.as_ref()),
                    "resultType in the wrong era\n{}",
                    context()
                );
                if let Some(v) = result.get("protocolVersion") {
                    old_session = v == "2025-06-18";
                }
                // 5. Tool results.
                if let Some(s) = result.get("structuredContent") {
                    assert!(
                        result["isError"] == Json::Bool(s["ok"] != true),
                        "isError against ok\n{}",
                        context()
                    );
                    let text: Json = result["content"][0]["text"]
                        .as_str()
                        .and_then(|t| serde_json::from_str(t).ok())
                        .unwrap_or(Json::Null);
                    assert!(
                        text == *s,
                        "content[0].text against structuredContent\n{}",
                        context()
                    );
                    for k in ["schema", "ok", "errors", "warnings"] {
                        assert!(s.get(k).is_some(), "no `{k}`\n{}", context());
                    }
                }
            }
        }
        // 6. Confinement.
        world.check_outside(&context);
    }
    world.restore();
}

fuzz_target!(|data: &[u8]| {
    let data = data.to_vec();
    on_stack(move || run(data));
});
