//! `vinex mcp`: the Model Context Protocol server over stdio (SPEC §15,
//! `plans/m5-agents-mcp.md` §2). One JSON-RPC message per line. The thread
//! reading stdin answers everything but `tools/call` at once; the calls
//! wait in a queue for one worker thread, which runs them in order.

use crate::commands::Output;
use crate::root::Root;
use serde_json::{json, Map, Value as Json};
use std::io::{BufRead, Write};
use std::sync::atomic::AtomicBool;

/// A line is read up to this many bytes (without its `\n`); a longer one is
/// discarded as it streams in.
pub const MAX_LINE: usize = 1 << 20;

/// Arrays and objects nest at most this deep in a message.
pub const MAX_DEPTH: usize = 128;

/// The revision served per request, with `_meta`.
pub const MODERN: &str = "2026-07-28";

/// The 2025 revisions `initialize` negotiates; the first is the default.
const INITIALIZE_REVISIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];

const PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";

/// A call's time limit when `--timeout` isn't given (SPEC §14.6).
pub const DEFAULT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The limits of each call, from `--max-steps`, `--max-memory` and
/// `--timeout` (each `None` when not given).
pub fn call_limits(
    steps: Option<u64>,
    memory: Option<usize>,
    timeout: Option<std::time::Duration>,
) -> crate::limits::Limits {
    crate::limits::Limits {
        steps: steps.unwrap_or(crate::limits::DEFAULT_STEPS),
        memory: memory.unwrap_or(crate::limits::DEFAULT_MEMORY),
        timeout: Some(timeout.unwrap_or(DEFAULT_TIMEOUT)),
    }
}

/// `--max-output`'s default: the most bytes of a tool result's report.
pub const DEFAULT_MAX_OUTPUT: usize = 4 << 20;

/// What the server was started with.
pub struct Config {
    pub root: Root,
    /// The limits of each call (`--max-steps`, `--max-memory`, `--timeout`).
    pub limits: crate::limits::Limits,
    /// The most bytes a result's JSON may take.
    pub max_output: usize,
}

/// The protocol state of one connection.
pub struct Server {
    config: std::sync::Arc<Config>,
    /// The revision `initialize` negotiated; `None` before any.
    negotiated: Option<&'static str>,
    log: Vec<String>,
    /// How many more `tools/call` requests it runs; `None`: no bound.
    budget: Option<usize>,
}

/// A line read as JSON: its value, and the first key repeated in an
/// object (compared after unescaping), if any.
pub(crate) struct Reading {
    pub value: Json,
    pub repeated: Option<String>,
    /// The message's own `id` key appears twice.
    pub id_repeated: bool,
}

/// Reads one line as JSON, refusing nothing but what isn't JSON: a key
/// repeated in an object is noted, the line read to its end. Nesting is
/// counted here, not by serde_json, up to [`MAX_DEPTH`]. `Err`: the
/// `-32700` message.
pub(crate) fn read_json(text: &str) -> Result<Reading, String> {
    use serde_core::de::DeserializeSeed;
    let state = ReadState::default();
    let mut de = serde_json::Deserializer::from_str(text);
    de.disable_recursion_limit();
    let read = Seed(&state)
        .deserialize(&mut de)
        .and_then(|v| de.end().map(|()| v));
    match read {
        _ if state.too_deep.get() => Err(format!("the line nests deeper than {MAX_DEPTH}")),
        Err(e) => Err(format!("the line is not JSON: {e}")),
        Ok(value) => Ok(Reading {
            value,
            repeated: state.repeated.into_inner(),
            id_repeated: state.id_repeated.get(),
        }),
    }
}

#[derive(Default)]
struct ReadState {
    depth: std::cell::Cell<usize>,
    too_deep: std::cell::Cell<bool>,
    repeated: std::cell::RefCell<Option<String>>,
    id_repeated: std::cell::Cell<bool>,
}

impl ReadState {
    /// Enters an array or object; `Err` beyond [`MAX_DEPTH`].
    fn enter<E: serde_core::de::Error>(&self) -> Result<usize, E> {
        let depth = self.depth.get() + 1;
        if depth > MAX_DEPTH {
            self.too_deep.set(true);
            return Err(E::custom("too deep"));
        }
        self.depth.set(depth);
        Ok(depth)
    }

    fn leave(&self) {
        self.depth.set(self.depth.get() - 1);
    }
}

/// Reads a JSON value into a [`Json`], noting repeated keys and depth.
struct Seed<'r>(&'r ReadState);

impl<'de> serde_core::de::DeserializeSeed<'de> for Seed<'_> {
    type Value = Json;

    fn deserialize<D: serde_core::Deserializer<'de>>(self, d: D) -> Result<Json, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> serde_core::de::Visitor<'de> for Seed<'_> {
    type Value = Json;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Json, E> {
        Ok(Json::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Json, E> {
        Ok(Json::from(v))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Json, E> {
        Ok(Json::from(v))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Json, E> {
        Ok(serde_json::Number::from_f64(v).map_or(Json::Null, Json::Number))
    }

    fn visit_str<E>(self, v: &str) -> Result<Json, E> {
        Ok(Json::String(v.to_string()))
    }

    fn visit_string<E>(self, v: String) -> Result<Json, E> {
        Ok(Json::String(v))
    }

    fn visit_unit<E>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_seq<A: serde_core::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        self.0.enter()?;
        let mut items = Vec::new();
        while let Some(v) = seq.next_element_seed(Seed(self.0))? {
            items.push(v);
        }
        self.0.leave();
        Ok(Json::Array(items))
    }

    fn visit_map<A: serde_core::de::MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let depth = self.0.enter()?;
        let mut object = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value_seed(Seed(self.0))?;
            if object.contains_key(&key) {
                if depth == 1 && key == "id" {
                    self.0.id_repeated.set(true);
                }
                self.0.repeated.borrow_mut().get_or_insert(key);
            } else {
                object.insert(key, value);
            }
        }
        self.0.leave();
        Ok(Json::Object(object))
    }
}

/// The keys of the object at `path` in the JSON `text`, in the order they
/// are written, each with the keys of its value, if that is an object (a
/// `Map` keeps keys sorted). Empty when there is no such object. For
/// `tools/call`'s arguments (`assignments` applied in the order written)
/// and the tools' schemas (their properties listed in order).
pub(crate) fn ordered_keys(text: &str, path: &[&str]) -> Vec<(String, Vec<String>)> {
    use serde_core::de::DeserializeSeed;
    let mut de = serde_json::Deserializer::from_str(text);
    // Nesting was bounded when the line was first read.
    de.disable_recursion_limit();
    Find(path)
        .deserialize(&mut de)
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// Finds the object at a path of keys: its keys and theirs.
struct Find<'p>(&'p [&'p str]);

type Keys = Vec<(String, Vec<String>)>;

impl<'de> serde_core::de::DeserializeSeed<'de> for Find<'_> {
    type Value = Option<Keys>;

    fn deserialize<D: serde_core::Deserializer<'de>>(self, d: D) -> Result<Option<Keys>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> serde_core::de::Visitor<'de> for Find<'_> {
    type Value = Option<Keys>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Option<Keys>, E> {
        Ok(None)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Option<Keys>, E> {
        Ok(None)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Option<Keys>, E> {
        Ok(None)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Option<Keys>, E> {
        Ok(None)
    }

    fn visit_str<E>(self, _: &str) -> Result<Option<Keys>, E> {
        Ok(None)
    }

    fn visit_unit<E>(self) -> Result<Option<Keys>, E> {
        Ok(None)
    }

    fn visit_seq<A: serde_core::de::SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Option<Keys>, A::Error> {
        while seq.next_element::<serde_core::de::IgnoredAny>()?.is_some() {}
        Ok(None)
    }

    fn visit_map<A: serde_core::de::MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Option<Keys>, A::Error> {
        let mut found = None;
        let mut keys = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            match self.0.split_first() {
                // The object asked for: its keys, and each value's.
                None => {
                    let inner = map.next_value_seed(Find(&[]))?.unwrap_or_default();
                    keys.push((key, inner.into_iter().map(|(k, _)| k).collect()));
                }
                Some((first, rest)) if found.is_none() && key == *first => {
                    found = map.next_value_seed(Find(rest))?;
                }
                Some(_) => {
                    map.next_value::<serde_core::de::IgnoredAny>()?;
                }
            }
        }
        Ok(if self.0.is_empty() { Some(keys) } else { found })
    }
}

/// Which framing a result gets.
#[derive(Clone, Copy, PartialEq)]
enum Era {
    /// 2026-07-28: `resultType` first, `_meta.serverInfo` last.
    Modern,
    /// A 2025 revision negotiated by `initialize`.
    Initialized,
}

/// A JSON-RPC error response.
struct Failure {
    code: i64,
    message: String,
    data: Option<Json>,
}

fn fail(code: i64, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
        data: None,
    }
}

/// A response line, every character `JsonOut` escapes escaped.
fn line(id: Option<&Json>, body: &str) -> String {
    let mut text = String::from("{\"jsonrpc\":\"2.0\",");
    if let Some(id) = id {
        text.push_str(&format!("\"id\":{id},"));
    }
    text.push_str(body);
    text.push('}');
    let mut out = Output::buffer(usize::MAX);
    crate::commands::JsonOut::new(&mut out).part(&text);
    String::from_utf8(out.into_json()).unwrap_or_default()
}

/// A result line whose body is already escaped (a tool's report): only
/// the id is.
fn escaped_line(id: &Json, result: &str) -> String {
    let mut text = line(Some(id), "\"result\":");
    // `line` closed the object; the result goes before the brace.
    text.pop();
    text.reserve(result.len() + 1);
    text.push_str(result);
    text.push('}');
    text
}

/// What a request answers: a result's JSON text, to be escaped, or a tool
/// call to run.
enum Reply {
    Text(String),
    Call(Call),
}

/// A `tools/call` whose `name` and `arguments` were read.
struct Call {
    era: Era,
    name: String,
    args: Map<String, Json>,
    /// The order of the arguments' keys, as written.
    order: crate::tools::Order,
}

/// The key of the call a `notifications/cancelled` names, if it is one.
fn cancellation(message: &Map<String, Json>) -> Option<String> {
    if message.get("method").and_then(Json::as_str) != Some("notifications/cancelled") {
        return None;
    }
    match message.get("params")?.get("requestId")? {
        id @ Json::String(_) => Some(id.to_string()),
        id @ Json::Number(n) if n.is_i64() || n.is_u64() => Some(id.to_string()),
        _ => None,
    }
}

/// A `tools/call` to run, with its `id`.
pub struct Job {
    id: Json,
    call: Call,
}

/// What a line asks of the server.
pub enum Step {
    /// A response to write now.
    Answer(String),
    /// A tool call to run; its response comes when it is done.
    Run(Job),
    /// `notifications/cancelled` for the call with this key ([`Job::key`]).
    Cancel(String),
    /// An error for a `tools/call` with this key: written now, unless a
    /// call with the same `id` is waiting or running, which the line then
    /// only duplicates (SPEC §15.2).
    Refused { key: String, line: String },
}

impl Job {
    /// Its `id` as the key of the calls in progress: typed, so `"1"` is
    /// not `1`.
    fn key(&self) -> String {
        self.id.to_string()
    }

    /// Runs the tool: its response line. The result is escaped already:
    /// the report is, by `JsonOut`, and so is its encoding as a JSON
    /// string. Setting `cancel` stops it at its next evaluation step.
    pub fn run(&self, config: &Config, cancel: Option<std::sync::Arc<AtomicBool>>) -> String {
        let Call {
            era,
            name,
            args,
            order,
        } = &self.call;
        crate::limits::set(config.limits);
        crate::limits::set_cancel(cancel);
        let max = config.max_output;
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::tools::call(name, args, order, &config.root, max)
        }));
        let (report, is_error) = match ran {
            Ok(Some(r)) => r,
            Ok(None) => {
                return error_line(
                    Some(&self.id),
                    fail(-32603, format!("no tool `{name}` to run")),
                )
            }
            Err(panic) => internal(panic.as_ref()),
        };
        let report = String::from_utf8(report)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        let text = string_body(&report);
        // `framed`, written in place: the report can be megabytes.
        let (open, close) = frame(*era);
        let mut result = String::with_capacity(report.len() + text.len() + 300);
        result.push_str(open);
        result.push_str("\"content\":[{\"type\":\"text\",\"text\":\"");
        result.push_str(&text);
        drop(text);
        result.push_str("\"}],\"structuredContent\":");
        result.push_str(&report);
        drop(report);
        result.push_str(&format!(",\"isError\":{is_error}{close}"));
        escaped_line(&self.id, &result)
    }
}

fn error_line(id: Option<&Json>, f: Failure) -> String {
    let mut error = json!({"code": f.code, "message": f.message});
    if let Some(d) = f.data {
        error["data"] = d;
    }
    line(id, &format!("\"error\":{error}"))
}

/// `fields` (an object's members as JSON text, without braces) as a result
/// of `era`.
fn framed(era: Era, fields: &str) -> String {
    let (open, close) = frame(era);
    if fields.is_empty() {
        format!("{open}{}", close.trim_start_matches(','))
    } else {
        format!("{open}{fields}{close}")
    }
}

/// What goes before and after a result's members (at least one) in `era`.
fn frame(era: Era) -> (&'static str, String) {
    match era {
        Era::Initialized => ("{", "}".into()),
        Era::Modern => {
            let info = json!({"io.modelcontextprotocol/serverInfo": server_info()});
            (
                "{\"resultType\":\"complete\",",
                format!(",\"_meta\":{info}}}"),
            )
        }
    }
}

/// An object's members as JSON text, without its braces.
fn members(object: Json) -> String {
    let text = object.to_string();
    text[1..text.len() - 1].to_string()
}

fn server_info() -> Json {
    json!({"name": "vinex", "version": env!("CARGO_PKG_VERSION")})
}

/// The `-32603` message for a call refused because the queue is full
/// (SPEC §15.6), or past a server's call budget.
pub fn queue_full_message() -> String {
    format!("{MAX_WAITING} calls are already waiting; send the next one when one is answered")
}

impl Server {
    /// Runs at most `n` more `tools/call` requests; past them, a call is
    /// refused as by a full queue (the fuzz target bounds each input's
    /// work so). `serve_stdio` sets no budget.
    pub fn set_call_budget(&mut self, n: usize) {
        self.budget = Some(n);
    }

    pub fn new(config: Config) -> Server {
        Server {
            config: std::sync::Arc::new(config),
            negotiated: None,
            log: Vec::new(),
            budget: None,
        }
    }

    /// One line (without its `\n`): the response lines to write, in order;
    /// a tool call runs before this returns.
    pub fn handle_line(&mut self, line: &[u8]) -> Vec<String> {
        match self.step(line) {
            None => Vec::new(),
            Some(Step::Answer(l) | Step::Refused { line: l, .. }) => vec![l],
            Some(Step::Run(job)) => vec![job.run(&self.config, None)],
            Some(Step::Cancel(_)) => Vec::new(),
        }
    }

    /// One line (without its `\n`): what to do about it.
    pub fn step(&mut self, line: &[u8]) -> Option<Step> {
        match (self.respond(line), &mut self.budget) {
            (Some(Step::Run(job)), Some(0)) => Some(Step::Answer(error_line(
                Some(&job.id),
                fail(-32603, queue_full_message()),
            ))),
            (Some(Step::Run(job)), Some(n)) => {
                *n -= 1;
                Some(Step::Run(job))
            }
            (step, _) => step,
        }
    }

    /// The answer to a line over [`MAX_LINE`] the reader discarded.
    pub fn line_too_long(&mut self) -> Vec<String> {
        self.without_id(fail(-32600, "the line is longer than 1 MiB"))
            .and_then(|s| match s {
                Step::Answer(l) => Some(l),
                Step::Run(_) | Step::Cancel(_) | Step::Refused { .. } => None,
            })
            .into_iter()
            .collect()
    }

    /// The error for a line whose `id` can't be read: sent without an `id`,
    /// except in a 2025-06-18 session, whose errors must have one: there,
    /// no response, and a line for stderr.
    fn without_id(&mut self, f: Failure) -> Option<Step> {
        if self.negotiated == Some("2025-06-18") {
            let m = "vinex mcp: ignored an unreadable line (2025-06-18 errors need an id)";
            self.log.push(m.into());
            return None;
        }
        Some(Step::Answer(error_line(None, f)))
    }

    /// Lines for stderr since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    fn respond(&mut self, bytes: &[u8]) -> Option<Step> {
        let Ok(text) = std::str::from_utf8(bytes) else {
            return self.without_id(fail(-32700, "the line is not UTF-8"));
        };
        let reading = match read_json(text) {
            Ok(r) => r,
            Err(m) => return self.without_id(fail(-32700, m)),
        };
        let message = match reading.value {
            Json::Object(o) => o,
            Json::Array(_) => {
                let m = "batches are not supported; send one message per line";
                return self.without_id(fail(-32600, m));
            }
            _ => return self.without_id(fail(-32600, "a message must be a JSON object")),
        };
        // A response from the client: JSON-RPC never answers one.
        if !message.contains_key("method")
            && (message.contains_key("result") || message.contains_key("error"))
        {
            let id = message.get("id").map_or("none".into(), Json::to_string);
            self.log.push(format!(
                "vinex mcp: ignored a response from the client (id {})",
                crate::commands::esc(&id)
            ));
            return None;
        }
        if reading.id_repeated {
            let m = "the key `id` appears twice in one object";
            return self.without_id(fail(-32600, m));
        }
        // A notification is never answered; only a cancellation has an
        // effect (SPEC §15.6).
        let Some(id) = message.get("id") else {
            return cancellation(&message).map(Step::Cancel);
        };
        let valid = match id {
            Json::String(_) => true,
            Json::Number(n) => n.is_i64() || n.is_u64(),
            _ => false,
        };
        if !valid {
            let m = "`id` must be a text or an integer";
            return self.without_id(fail(-32600, m));
        }
        let result = self.request(&reading.repeated, &message, text);
        Some(match result {
            Ok(Reply::Text(body)) => Step::Answer(line(Some(id), &format!("\"result\":{body}"))),
            Ok(Reply::Call(call)) => Step::Run(Job {
                id: id.clone(),
                call,
            }),
            Err(f) if message.get("method") == Some(&json!("tools/call")) => Step::Refused {
                key: id.to_string(),
                line: error_line(Some(id), f),
            },
            Err(f) => Step::Answer(error_line(Some(id), f)),
        })
    }

    /// A request with a valid `id`: its result's JSON text.
    fn request(
        &mut self,
        repeated: &Option<String>,
        message: &Map<String, Json>,
        line: &str,
    ) -> Result<Reply, Failure> {
        if let Some(k) = repeated {
            return Err(fail(
                -32600,
                format!("the key `{k}` appears twice in one object"),
            ));
        }
        if message.get("jsonrpc") != Some(&json!("2.0")) {
            return Err(fail(-32600, "`jsonrpc` must be \"2.0\""));
        }
        let Some(method) = message.get("method").and_then(Json::as_str) else {
            return Err(fail(-32600, "`method` must be a text"));
        };
        let empty = Map::new();
        let params = match message.get("params") {
            None => &empty,
            Some(Json::Object(p)) => p,
            Some(_) => return Err(fail(-32602, "`params` must be an object")),
        };
        let modern = match params.get("_meta") {
            None => false,
            Some(Json::Object(meta)) => match meta.get(PROTOCOL_VERSION) {
                None => false,
                Some(Json::String(v)) => {
                    if !matches!(meta.get(CLIENT_CAPABILITIES), Some(Json::Object(_))) {
                        let m = format!("_meta needs {CLIENT_CAPABILITIES}, an object");
                        return Err(fail(-32602, m));
                    }
                    if v != MODERN {
                        return Err(Failure {
                            code: -32022,
                            message: format!(
                                "unsupported protocol version `{v}`; this server serves {MODERN} per request, and 2025-11-25 and 2025-06-18 through initialize"
                            ),
                            data: Some(json!({"supported": [MODERN], "requested": v})),
                        });
                    }
                    true
                }
                Some(_) => {
                    return Err(fail(-32602, format!("{PROTOCOL_VERSION} must be a text")));
                }
            },
            Some(_) => return Err(fail(-32602, "`_meta` must be an object")),
        };
        const KNOWN: [&str; 5] = [
            "initialize",
            "ping",
            "server/discover",
            "tools/list",
            "tools/call",
        ];
        if !KNOWN.contains(&method) {
            return Err(fail(-32601, format!("unknown method `{method}`")));
        }
        let era = match method {
            "initialize" | "ping" if modern => {
                return Err(fail(
                    -32601,
                    format!("`{method}` is not a method of {MODERN}"),
                ));
            }
            _ if modern => Era::Modern,
            "initialize" => return self.initialize(params).map(Reply::Text),
            "ping" => return Ok(Reply::Text("{}".into())),
            "server/discover" => {
                let m = format!("server/discover needs {PROTOCOL_VERSION} in _meta");
                return Err(fail(-32602, m));
            }
            _ if self.negotiated.is_some() => Era::Initialized,
            _ => {
                let m = format!("send initialize first, or give {PROTOCOL_VERSION} in _meta");
                return Err(fail(-32602, m));
            }
        };
        match method {
            "server/discover" => Ok(Reply::Text(framed(
                era,
                &members(
                    json!({"supportedVersions": [MODERN], "capabilities": {"tools": {}},
                                "instructions": crate::tools::INSTRUCTIONS,
                                "ttlMs": 3_600_000, "cacheScope": "public"}),
                ),
            ))),
            "tools/list" => {
                let mut list = json!({"tools": crate::tools::tools_list_json()});
                if era == Era::Modern {
                    list["ttlMs"] = json!(3_600_000);
                    list["cacheScope"] = json!("public");
                }
                Ok(Reply::Text(framed(era, &members(list))))
            }
            _ => self.tools_call(era, params, line).map(Reply::Call),
        }
    }

    /// `initialize` (2025): the revision asked for if served, else the
    /// default.
    fn initialize(&mut self, params: &Map<String, Json>) -> Result<String, Failure> {
        let Some(asked) = params.get("protocolVersion").and_then(Json::as_str) else {
            return Err(fail(-32602, "initialize needs a text `protocolVersion`"));
        };
        let version = INITIALIZE_REVISIONS
            .into_iter()
            .find(|v| *v == asked)
            .unwrap_or(INITIALIZE_REVISIONS[0]);
        self.negotiated = Some(version);
        Ok(json!({"protocolVersion": version,
                  "capabilities": {"tools": {"listChanged": false}},
                  "serverInfo": server_info(),
                  "instructions": crate::tools::INSTRUCTIONS})
        .to_string())
    }

    /// `tools/call`: `name` and `arguments` checked, to be run.
    /// `line` is the request's text: the order of the arguments' keys.
    fn tools_call(
        &mut self,
        era: Era,
        params: &Map<String, Json>,
        line: &str,
    ) -> Result<Call, Failure> {
        let Some(name) = params.get("name").and_then(Json::as_str) else {
            return Err(fail(-32602, "tools/call needs a text `name`"));
        };
        if crate::tools::tool(name).is_none() {
            let names: Vec<&str> = crate::tools::TOOLS.iter().map(|t| t.name).collect();
            let m = format!("unknown tool `{name}`; the tools are {}", names.join(", "));
            return Err(fail(-32602, m));
        }
        let args = match params.get("arguments") {
            None => Map::new(),
            Some(Json::Object(a)) => a.clone(),
            Some(_) => return Err(fail(-32602, "`arguments` must be an object")),
        };
        Ok(Call {
            era,
            name: name.to_string(),
            args,
            order: ordered_keys(line, &["params", "arguments"]),
        })
    }
}

/// `json` (compact JSON, so without a control character) as the inside of
/// a JSON string: only `\` and `"` change. A plain loop: reports run to
/// megabytes, and this is several times faster than `str::replace` in a
/// debug build.
fn string_body(json: &str) -> String {
    let bytes = json.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 8);
    let mut start = 0;
    // An index loop: a debug build runs it several times faster than an
    // iterator's.
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || b == b'\\' {
            out.extend_from_slice(&bytes[start..i]);
            out.push(b'\\');
            start = i;
        }
        i += 1;
    }
    out.extend_from_slice(&bytes[start..]);
    // Only ASCII was inserted, before ASCII characters.
    String::from_utf8(out).unwrap_or_default()
}

/// The `internal` report of a tool that panicked (none on user input is
/// the rule): nothing was written, and the server goes on.
fn internal(panic: &(dyn std::any::Any + Send)) -> (Vec<u8>, bool) {
    let what = panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".to_string());
    let message = format!("internal error: {what}; nothing was written (please report this)");
    let mut out = Output::buffer(usize::MAX);
    let error = crate::commands::diagnostic("internal", &message, None, None, None, None);
    crate::commands::print_envelope(&mut out, &[error], &[], &[]);
    (out.into_json(), true)
}

/// At most this many calls wait while one runs (SPEC §15.6).
pub const MAX_WAITING: usize = 16;

/// The calls received and not answered yet.
#[derive(Default)]
struct Calls {
    /// In arrival order.
    waiting: std::collections::VecDeque<Job>,
    /// The keys of the calls waiting or running ([`Job::key`]).
    in_flight: std::collections::HashSet<String>,
    /// The worker has a call: running it, or writing its response.
    busy: bool,
    /// The call running, by key, and the flag that cancels it.
    running: Option<(String, std::sync::Arc<AtomicBool>)>,
    /// No more calls will come.
    input_done: bool,
}

/// What the reader and the worker share.
struct Shared {
    calls: std::sync::Mutex<Calls>,
    /// Signalled when a call is queued, when the worker finishes one, and
    /// at the end of the input.
    changed: std::sync::Condvar,
    out: std::sync::Mutex<Box<dyn Write + Send>>,
    /// A write to `out` failed: the client is gone.
    out_closed: std::sync::atomic::AtomicBool,
    /// Called once, by the thread whose write failed.
    on_closed: Box<dyn Fn() + Send + Sync>,
    config: std::sync::Arc<Config>,
}

impl Shared {
    fn calls(&self) -> std::sync::MutexGuard<'_, Calls> {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn closed(&self) -> bool {
        self.out_closed.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Writes `line` and a line break in one write, then flushes; `false`
    /// once `out` can't be written.
    fn write(&self, mut line: String) -> bool {
        let mut out = self
            .out
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.closed() {
            return false;
        }
        line.push('\n');
        if out
            .write_all(line.as_bytes())
            .and_then(|()| out.flush())
            .is_ok()
        {
            return true;
        }
        self.out_closed
            .store(true, std::sync::atomic::Ordering::SeqCst);
        drop(out);
        self.changed.notify_all();
        (self.on_closed)();
        false
    }
}

/// The worker: runs the calls one at a time, in arrival order, and writes
/// each response.
fn work(shared: std::sync::Arc<Shared>) {
    loop {
        let (job, cancel) = {
            let mut calls = shared.calls();
            loop {
                if shared.closed() {
                    return;
                }
                if let Some(job) = calls.waiting.pop_front() {
                    let cancel = std::sync::Arc::new(AtomicBool::new(false));
                    calls.busy = true;
                    calls.running = Some((job.key(), cancel.clone()));
                    break (job, cancel);
                }
                if calls.input_done {
                    return;
                }
                calls = shared
                    .changed
                    .wait(calls)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };
        let line = job.run(&shared.config, Some(cancel.clone()));
        // Out of progress before its response is out: a call the client
        // sends once it has the response may reuse the id. A cancellation
        // read before this is honoured: no response, even if the call
        // completed.
        let cancelled = {
            let mut calls = shared.calls();
            calls.running = None;
            calls.in_flight.remove(&job.key());
            cancel.load(std::sync::atomic::Ordering::SeqCst)
        };
        if !cancelled {
            shared.write(line);
        }
        shared.calls().busy = false;
        shared.changed.notify_all();
    }
}

/// Reads `input` line by line, a line up to [`MAX_LINE`] bytes: `each` gets
/// each line without its line break, or `None` for one too long; reading
/// stops at the end of the input or when `each` returns `false`.
fn read_lines(input: impl std::io::Read, mut each: impl FnMut(Option<&[u8]>) -> bool) {
    let mut input = std::io::BufReader::new(input);
    let mut line = Vec::new();
    // Whether the line being read is over the limit (and being discarded).
    let mut too_long = false;
    loop {
        // A read error ends the input, as its end does.
        let buf = loop {
            match input.fill_buf() {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break &[][..],
                Ok(b) => break b,
            }
        };
        let eof = buf.is_empty();
        if eof && line.is_empty() && !too_long {
            return;
        }
        if !eof {
            let (part, used, end) = match buf.iter().position(|&b| b == b'\n') {
                Some(k) => (&buf[..k], k + 1, true),
                None => (buf, buf.len(), false),
            };
            // One byte over: a `\r` before the `\n` isn't part of the line.
            if !too_long && line.len() + part.len() <= MAX_LINE + 1 {
                line.extend_from_slice(part);
            } else {
                too_long = true;
                line = Vec::new();
            }
            input.consume(used);
            if !end {
                continue;
            }
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        let go_on = if too_long || line.len() > MAX_LINE {
            each(None)
        } else {
            each(Some(&line))
        };
        line.clear();
        too_long = false;
        if eof || !go_on {
            return;
        }
    }
}

/// Serves the lines of `input` (SPEC §15.2): each response is written to
/// `output` as one line and flushed, the log to `log`. A tool call is
/// queued for a worker thread; everything else is answered at once. At the
/// end of the input, the calls received are answered, then this returns.
/// When `output` can't be written (the client closed it), `on_closed` is
/// called and this returns. `Err`: the worker couldn't be started.
pub fn serve(
    mut server: Server,
    input: impl std::io::Read,
    output: Box<dyn Write + Send>,
    mut log: impl Write,
    on_closed: Box<dyn Fn() + Send + Sync>,
) -> std::io::Result<()> {
    let shared = std::sync::Arc::new(Shared {
        calls: std::sync::Mutex::new(Calls::default()),
        changed: std::sync::Condvar::new(),
        out: std::sync::Mutex::new(output),
        out_closed: std::sync::atomic::AtomicBool::new(false),
        on_closed,
        config: server.config.clone(),
    });
    {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("vinex-mcp-call".into())
            .stack_size(crate::STACK_SIZE)
            .spawn(move || work(shared))?;
    }
    read_lines(input, |line| {
        let step = match line {
            None => server.line_too_long().pop().map(Step::Answer),
            Some(l) if l.iter().all(u8::is_ascii_whitespace) => None,
            Some(l) => server.step(l),
        };
        for l in server.take_log() {
            let _ = writeln!(log, "{l}");
        }
        match step {
            None => {}
            Some(Step::Answer(l)) => {
                shared.write(l);
            }
            Some(Step::Refused { key, line }) => {
                if shared.calls().in_flight.contains(&key) {
                    ignored_duplicate(&mut log, &key);
                } else {
                    shared.write(line);
                }
            }
            Some(Step::Cancel(key)) => {
                let mut calls = shared.calls();
                match &calls.running {
                    Some((k, cancel)) if *k == key => {
                        cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    _ => {
                        if let Some(i) = calls.waiting.iter().position(|j| j.key() == key) {
                            calls.waiting.remove(i);
                            calls.in_flight.remove(&key);
                            drop(calls);
                            shared.changed.notify_all();
                        }
                    }
                }
            }
            Some(Step::Run(job)) => {
                let key = job.key();
                let mut calls = shared.calls();
                if calls.in_flight.contains(&key) {
                    drop(calls);
                    ignored_duplicate(&mut log, &key);
                } else if calls.waiting.len() >= MAX_WAITING {
                    drop(calls);
                    shared.write(error_line(
                        Some(&job.id),
                        fail(-32603, queue_full_message()),
                    ));
                } else {
                    calls.in_flight.insert(key);
                    calls.waiting.push_back(job);
                    drop(calls);
                    shared.changed.notify_all();
                }
            }
        }
        !shared.closed()
    });
    // The calls received are answered, for at most one `--timeout` in
    // total; then the one running is cancelled and the rest dropped. A
    // worker blocked reading a file isn't waited for.
    let deadline =
        (shared.config.limits.timeout).and_then(|t| std::time::Instant::now().checked_add(t));
    let mut calls = shared.calls();
    calls.input_done = true;
    shared.changed.notify_all();
    while !shared.closed() && (calls.busy || !calls.waiting.is_empty()) {
        let Some(deadline) = deadline else {
            calls = shared
                .changed
                .wait(calls)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            continue;
        };
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            if let Some((_, cancel)) = &calls.running {
                cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            let dropped: Vec<Job> = calls.waiting.drain(..).collect();
            for job in dropped {
                calls.in_flight.remove(&job.key());
            }
            break;
        }
        calls = shared
            .changed
            .wait_timeout(calls, left)
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0;
    }
    Ok(())
}

/// The log line for a `tools/call` reusing the `id` of a call in progress.
fn ignored_duplicate(log: &mut impl Write, key: &str) {
    let _ = writeln!(
        log,
        "vinex mcp: ignored a tools/call reusing the id {} of a call in progress",
        crate::commands::esc(key)
    );
}

/// Ends the process once no file is being written, and none will be: the
/// lock on writes is taken (a write in progress completes) and kept.
fn exit_between_writes() -> ! {
    let saving = crate::commands::SAVING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::forget(saving);
    std::process::exit(0)
}

/// `vinex mcp`: serves stdin and stdout, logs to stderr; the exit code.
pub fn serve_stdio(server: Server) -> u8 {
    // stdout closed: the client is gone, nothing more runs.
    let served = serve(
        server,
        std::io::stdin().lock(),
        Box::new(std::io::stdout()),
        std::io::stderr(),
        Box::new(|| exit_between_writes()),
    );
    match served {
        Ok(()) => exit_between_writes(),
        Err(e) => {
            eprintln!("vinex mcp: cannot start the thread that runs calls: {e}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value as Json};

    /// A server on a scratch root, removed when it is dropped.
    struct TestServer {
        server: Server,
        dir: Scratch,
    }

    /// A scratch directory, removed when it is dropped.
    struct Scratch(std::path::PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl std::ops::Deref for TestServer {
        type Target = Server;
        fn deref(&self) -> &Server {
            &self.server
        }
    }

    impl std::ops::DerefMut for TestServer {
        fn deref_mut(&mut self) -> &mut Server {
            &mut self.server
        }
    }

    fn server() -> TestServer {
        server_with(crate::limits::Limits::default())
    }

    fn server_with(limits: crate::limits::Limits) -> TestServer {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let name = format!("vinex-mcp-unit-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let root = crate::root::open_root_on(
            Some(&dir),
            &crate::root::Host {
                home: None,
                mount_of: &|_| Err("unused".into()),
                drives: Vec::new(),
                fs: &crate::root::RealFs,
            },
        )
        .unwrap();
        let server = Server::new(Config {
            root,
            limits,
            max_output: usize::MAX,
        });
        TestServer {
            server,
            dir: Scratch(dir),
        }
    }

    /// The one response to `line`, parsed.
    fn one(s: &mut Server, line: &str) -> Json {
        let out = s.handle_line(line.as_bytes());
        assert_eq!(out.len(), 1, "{line}: {out:?}");
        serde_json::from_str(&out[0]).unwrap()
    }

    fn code(r: &Json) -> i64 {
        r["error"]["code"]
            .as_i64()
            .unwrap_or_else(|| panic!("not an error: {r}"))
    }

    #[test]
    fn past_its_call_budget_a_call_is_refused_as_by_a_full_queue() {
        let mut s = server();
        s.server.set_call_budget(2);
        let init = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
        one(&mut s, init);
        let call = |id: u32| {
            format!(
                r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"vinex_eval","arguments":{{"expr":"1 + 1"}}}}}}"#
            )
        };
        for id in [1, 2] {
            let r = one(&mut s, &call(id));
            assert_eq!(
                r["result"]["structuredContent"]["value"]["display"], "2",
                "{r}"
            );
        }
        let r = one(&mut s, &call(3));
        assert_eq!((code(&r), &r["id"]), (-32603, &json!(3)), "{r}");
        assert_eq!(r["error"]["message"], queue_full_message(), "{r}");
        let r = one(&mut s, r#"{"jsonrpc":"2.0","id":4,"method":"ping"}"#);
        assert_eq!(r["result"], json!({}), "{r}");
    }

    #[test]
    fn a_key_repeated_after_unescaping_is_an_invalid_request_with_the_id() {
        let mut s = server();
        // `\` `u0061` is `a`, escaped.
        let a = format!("{}u0061", '\\');
        let line = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","a":1,"{a}":2}}"#);
        let r = one(&mut s, &line);
        assert_eq!((code(&r), &r["id"]), (-32600, &json!(1)), "{r}");
        let reading = read_json(&format!(r#"{{"a":1,"{a}":2}}"#)).unwrap();
        assert_eq!(reading.repeated.as_deref(), Some("a"));
    }

    #[test]
    fn nesting_is_read_to_128_and_refused_beyond() {
        let nest = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(read_json(&nest(128)).is_ok());
        let deep = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{{"x":{}}}}}"#,
            nest(127)
        );
        assert_eq!(
            read_json(&deep).err().as_deref(),
            Some("the line nests deeper than 128")
        );
        let mut s = server();
        let r = one(&mut s, &nest(129));
        assert_eq!(code(&r), -32700, "{r}");
        assert!(r.get("id").is_none(), "{r}");
    }

    #[test]
    fn a_line_of_50000_keys_is_read_quickly() {
        let keys: Vec<String> = (0..50_000).map(|i| format!(r#""k{i:014}":0"#)).collect();
        let line = format!("{{{}}}", keys.join(","));
        assert!(line.len() <= MAX_LINE, "{}", line.len());
        let t = std::time::Instant::now();
        let reading = read_json(&line).unwrap();
        // The target is 200 ms (about 100 ms on the author's machine, debug);
        // the test allows 1 s, as a shared Windows runner took 209 ms once. A
        // quadratic reader would take seconds.
        assert!(t.elapsed().as_millis() < 1000, "{:?}", t.elapsed());
        assert_eq!(reading.value.as_object().map(|o| o.len()), Some(50_000));
        assert!(reading.repeated.is_none());
    }

    #[test]
    fn a_line_of_4000_arrays_128_deep_is_read_quickly() {
        let nest = format!("{}{}", "[".repeat(127), "]".repeat(127));
        let line = format!("[{}]", vec![nest; 4000].join(","));
        assert!(line.len() <= MAX_LINE, "{}", line.len());
        let t = std::time::Instant::now();
        assert!(read_json(&line).is_ok());
        assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
    }

    #[test]
    fn a_lone_surrogate_is_a_parse_error_without_id() {
        let mut s = server();
        let r = one(
            &mut s,
            r#"{"jsonrpc":"2.0","id":9,"method":"ping","params":{"x":"\ud800"}}"#,
        );
        assert_eq!(code(&r), -32700, "{r}");
        assert!(r.get("id").is_none(), "{r}");
    }

    #[test]
    fn ids_are_echoed_with_their_types() {
        let mut s = server();
        let r = one(&mut s, r#"{"jsonrpc":"2.0","id":"1","method":"ping"}"#);
        assert_eq!(r, json!({"jsonrpc": "2.0", "id": "1", "result": {}}));
        let r = one(&mut s, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert_eq!(r, json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
        let big = u64::MAX;
        let r = one(
            &mut s,
            &format!(r#"{{"jsonrpc":"2.0","id":{big},"method":"ping"}}"#),
        );
        assert_eq!(r["id"], json!(big));
    }

    #[test]
    fn a_repeated_id_key_gives_an_error_without_id() {
        let mut s = server();
        let r = one(&mut s, r#"{"jsonrpc":"2.0","id":1,"id":2,"method":"ping"}"#);
        assert_eq!(code(&r), -32600, "{r}");
        assert!(r.get("id").is_none(), "{r}");
    }

    fn meta(version: Json) -> Json {
        json!({"io.modelcontextprotocol/protocolVersion": version,
               "io.modelcontextprotocol/clientCapabilities": {}})
    }

    fn request(id: u64, method: &str, params: Option<Json>) -> String {
        let mut r = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(p) = params {
            r["params"] = p;
        }
        r.to_string()
    }

    #[test]
    fn discover_and_list_answer_in_the_2026_framing() {
        let mut s = server();
        let info = json!({"io.modelcontextprotocol/serverInfo":
                          {"name": "vinex", "version": env!("CARGO_PKG_VERSION")}});
        let line = request(
            1,
            "server/discover",
            Some(json!({"_meta": meta(json!(MODERN))})),
        );
        let raw = s.handle_line(line.as_bytes()).remove(0);
        let r: Json = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            r,
            json!({"jsonrpc": "2.0", "id": 1, "result": {
                "resultType": "complete", "supportedVersions": [MODERN],
                "capabilities": {"tools": {}}, "instructions": crate::tools::INSTRUCTIONS,
                "ttlMs": 3600000, "cacheScope": "public", "_meta": info}})
        );
        assert!(
            raw.contains(r#""result":{"resultType":"complete","#),
            "{raw}"
        );
        assert!(raw.ends_with(&format!(r#""_meta":{info}}}}}"#)), "{raw}");
        let line = request(2, "tools/list", Some(json!({"_meta": meta(json!(MODERN))})));
        let r = one(&mut s, &line);
        let list = &r["result"];
        assert_eq!(list["resultType"], "complete");
        assert_eq!(
            (&list["ttlMs"], &list["cacheScope"]),
            (&json!(3600000), &json!("public"))
        );
        assert_eq!(list["_meta"], info);
        assert_eq!(list["tools"][0]["name"], "vinex_eval");
    }

    #[test]
    fn the_era_table_decides_each_request() {
        let mut s = server();
        // Before any initialize: tools need one, or 2026 _meta; ping doesn't.
        let r = one(&mut s, &request(1, "tools/list", None));
        assert_eq!(code(&r), -32602, "{r}");
        let r = one(&mut s, &request(2, "ping", None));
        assert_eq!(r["result"], json!({}));
        let init = json!({"protocolVersion": "2025-11-25", "capabilities": {},
                          "clientInfo": {"name": "t", "version": "1"}});
        let r = one(&mut s, &request(3, "initialize", Some(init.clone())));
        assert_eq!(r["result"]["protocolVersion"], "2025-11-25", "{r}");
        let r = one(&mut s, &request(4, "tools/list", None));
        assert!(r["result"].get("resultType").is_none(), "{r}");
        assert!(r["result"].get("ttlMs").is_none(), "{r}");
        assert_eq!(r["result"]["tools"][0]["name"], "vinex_eval");
        let with_meta = |m: Json| Some(json!({"_meta": m}));
        let r = one(&mut s, &request(5, "ping", with_meta(meta(json!(MODERN)))));
        assert_eq!(code(&r), -32601, "{r}");
        let r = one(
            &mut s,
            &request(6, "tools/list", with_meta(meta(json!(20260728)))),
        );
        assert_eq!(code(&r), -32602, "{r}");
        let r = one(&mut s, &request(7, "server/discover", None));
        assert_eq!(code(&r), -32602, "{r}");
        let mut init_modern = init;
        init_modern["_meta"] = meta(json!(MODERN));
        let r = one(&mut s, &request(8, "initialize", Some(init_modern)));
        assert_eq!(code(&r), -32601, "{r}");
        let r = one(&mut s, &request(9, "resources/list", None));
        assert_eq!(code(&r), -32601, "{r}");
        let partial = json!({"io.modelcontextprotocol/protocolVersion": MODERN});
        let r = one(&mut s, &request(10, "tools/list", with_meta(partial)));
        assert_eq!(code(&r), -32602, "{r}");
        let r = one(
            &mut s,
            &request(11, "tools/list", with_meta(meta(json!("2099-01-01")))),
        );
        assert_eq!(code(&r), -32022, "{r}");
        assert_eq!(
            r["error"]["data"],
            json!({"supported": [MODERN], "requested": "2099-01-01"})
        );
        let r = one(&mut s, &request(12, "tools/list", with_meta(json!(5))));
        assert_eq!(code(&r), -32602, "{r}");
        let r = one(&mut s, &request(13, "ping", Some(json!([]))));
        assert_eq!(code(&r), -32602, "{r}");
    }

    #[test]
    fn initialize_answers_the_revision_asked_for_or_the_default() {
        for (asked, got) in [
            ("2024-11-05", "2025-11-25"),
            ("2025-03-26", "2025-11-25"),
            ("2025-06-18", "2025-06-18"),
            ("2025-11-25", "2025-11-25"),
        ] {
            let mut s = server();
            let r = one(
                &mut s,
                &request(1, "initialize", Some(json!({"protocolVersion": asked}))),
            );
            assert_eq!(r["result"]["protocolVersion"], got, "{asked}");
        }
        let r = one(&mut server(), &request(1, "initialize", Some(json!({}))));
        assert_eq!(code(&r), -32602, "{r}");
    }

    #[test]
    fn notifications_are_never_answered_or_run() {
        let mut s = server();
        // A call that ran would take this, and panic.
        crate::tools::PANIC_NEXT_CALL.set(true);
        let modern = json!({"jsonrpc": "2.0", "method": "tools/call",
                            "params": {"_meta": meta(json!(MODERN)), "name": "vinex_eval",
                                       "arguments": {"expr": "1"}}})
        .to_string();
        for line in [
            &modern,
            r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"1"}}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#,
            r#"{"jsonrpc":"1.0","method":"nosuch","a":1,"a":2}"#,
        ] {
            assert_eq!(
                s.handle_line(line.as_bytes()),
                Vec::<String>::new(),
                "{line}"
            );
        }
        assert!(crate::tools::PANIC_NEXT_CALL.take(), "a notification ran");
    }

    #[test]
    fn a_tools_call_without_an_id_never_reaches_a_tool() {
        let mut s = server();
        let init = json!({"protocolVersion": "2025-11-25"});
        one(&mut s, &request(1, "initialize", Some(init)));
        crate::tools::CALLS.set(0);
        let names = crate::tools::TOOLS.iter().map(|t| t.name).chain(["nosuch"]);
        for name in names {
            for with_meta in [None, Some(meta(json!(MODERN)))] {
                let mut params = json!({"name": name, "arguments": {}});
                if let Some(m) = with_meta {
                    params["_meta"] = m;
                }
                let line = json!({"jsonrpc": "2.0", "method": "tools/call", "params": params});
                let out = s.handle_line(line.to_string().as_bytes());
                assert_eq!(out, Vec::<String>::new(), "{line}");
            }
        }
        assert_eq!(crate::tools::CALLS.get(), 0, "a tool was looked up");
    }

    #[test]
    fn a_call_answers_the_report_in_both_eras() {
        let mut s = server();
        let init = json!({"protocolVersion": "2025-11-25"});
        one(&mut s, &request(1, "initialize", Some(init)));
        let call = json!({"name": "vinex_eval", "arguments": {"expr": "1 + 1"}});
        let raw = s
            .handle_line(request(2, "tools/call", Some(call.clone())).as_bytes())
            .remove(0);
        let r: Json = serde_json::from_str(&raw).unwrap();
        let result = &r["result"];
        assert_eq!(result["isError"], false, "{r}");
        assert_eq!(result["structuredContent"]["value"]["display"], "2", "{r}");
        assert_eq!(result["content"][0]["type"], "text", "{r}");
        let text = result["content"][0]["text"].as_str().unwrap();
        // The report is spliced in as the CLI wrote it.
        assert!(
            raw.contains(&format!(r#""structuredContent":{text}"#)),
            "{raw}"
        );
        let mut call = call;
        call["_meta"] = meta(json!(MODERN));
        call["arguments"]["expr"] = json!("29 USD + 7%");
        let raw = s
            .handle_line(request(3, "tools/call", Some(call)).as_bytes())
            .remove(0);
        assert!(
            raw.contains(r#""result":{"resultType":"complete","#),
            "{raw}"
        );
        let r: Json = serde_json::from_str(&raw).unwrap();
        assert_eq!(r["result"]["isError"], true, "{r}");
        let code = &r["result"]["structuredContent"]["errors"][0]["code"];
        assert_eq!(code, "unit-mismatch", "{r}");
        assert!(r["result"]["_meta"].is_object(), "{r}");
    }

    #[test]
    fn a_panic_in_a_tool_is_an_internal_result_and_the_server_goes_on() {
        let mut s = server();
        let call = json!({"_meta": meta(json!(MODERN)), "name": "vinex_eval",
                          "arguments": {"expr": "1 + 1"}});
        crate::tools::PANIC_NEXT_CALL.set(true);
        let r = one(&mut s, &request(1, "tools/call", Some(call.clone())));
        assert_eq!(r["result"]["isError"], true, "{r}");
        let e = &r["result"]["structuredContent"]["errors"][0];
        assert_eq!(e["code"], "internal", "{r}");
        assert_eq!(
            e["message"],
            "internal error: a test panic; nothing was written (please report this)"
        );
        let r = one(&mut s, &request(2, "tools/call", Some(call)));
        assert_eq!(r["result"]["isError"], false, "{r}");
    }

    /// Output the server writes to, readable once it has written.
    #[derive(Clone, Default)]
    struct Shared(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Serves `lines` with the worker: the response lines, parsed.
    fn serve_lines(lines: &[String]) -> Vec<Json> {
        let TestServer { server, dir: _dir } = server();
        let input = lines.iter().map(|l| format!("{l}\n")).collect::<String>();
        let out = Shared::default();
        let mut log = Vec::new();
        serve(
            server,
            input.as_bytes(),
            Box::new(out.clone()),
            &mut log,
            Box::new(|| {}),
        )
        .unwrap();
        let text = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn a_panic_on_the_worker_is_an_internal_result_and_the_next_call_runs() {
        let call = |expr: &str| {
            json!({"_meta": meta(json!(MODERN)), "name": "vinex_eval",
                   "arguments": {"expr": expr}})
        };
        let r = serve_lines(&[
            request(1, "tools/call", Some(call(crate::tools::PANIC_EXPR))),
            request(2, "tools/call", Some(call("1 + 1"))),
        ]);
        assert_eq!(r.len(), 2, "{r:?}");
        let e = &r[0]["result"]["structuredContent"]["errors"][0];
        assert_eq!(r[0]["id"], 1);
        assert_eq!(e["code"], "internal", "{}", r[0]);
        assert_eq!(r[1]["id"], 2);
        assert_eq!(
            r[1]["result"]["structuredContent"]["value"]["display"], "2",
            "{}",
            r[1]
        );
    }

    #[test]
    fn at_the_end_of_the_input_a_blocked_call_is_waited_for_one_timeout_at_most() {
        let limits = crate::limits::Limits {
            timeout: Some(std::time::Duration::from_millis(500)),
            ..Default::default()
        };
        let TestServer { server, dir } = server_with(limits);
        let call = |id, expr: &str| {
            let args = json!({"_meta": meta(json!(MODERN)), "name": "vinex_eval",
                              "arguments": {"expr": expr}});
            format!("{}\n", request(id, "tools/call", Some(args)))
        };
        // Blocked, then one waiting behind it.
        let input = call(1, crate::tools::BLOCK_EXPR) + &call(2, "1 + 1");
        let out = Shared::default();
        let (done, served) = std::sync::mpsc::channel();
        let output = out.clone();
        let started = std::time::Instant::now();
        std::thread::spawn(move || {
            let _dir = dir;
            let r = serve(
                server,
                input.as_bytes(),
                Box::new(output),
                Vec::new(),
                Box::new(|| {}),
            );
            let _ = done.send(r.is_ok());
        });
        let returned = served.recv_timeout(std::time::Duration::from_secs(5));
        assert_eq!(returned, Ok(true), "still serving after 5 s");
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        // Neither call is answered.
        assert!(out.0.lock().unwrap().is_empty());
    }

    #[test]
    fn ordered_keys_reads_an_objects_keys_in_the_order_written() {
        let line = r#"{"id":1,"params":{"x":[{"arguments":{}}],"arguments":{"b":1,"a":{"z":1,"y":[2],"x":{"w":0}},"c":"t"}}}"#;
        let keys = ordered_keys(line, &["params", "arguments"]);
        let expected: Vec<(String, Vec<String>)> = vec![
            ("b".into(), vec![]),
            ("a".into(), vec!["z".into(), "y".into(), "x".into()]),
            ("c".into(), vec![]),
        ];
        assert_eq!(keys, expected);
        assert!(ordered_keys(line, &["params", "nothing"]).is_empty());
        assert!(ordered_keys(r#"{"params":7}"#, &["params", "arguments"]).is_empty());
        assert!(ordered_keys("not json", &["params"]).is_empty());
    }

    #[test]
    fn a_report_is_encoded_as_a_json_string() {
        let report = r#"{"a":"x\\y \"q\" é"}"#;
        let text = format!("\"{}\"", string_body(report));
        assert_eq!(serde_json::from_str::<String>(&text).unwrap(), report);
    }

    /// `vinex_eval`'s result for `expr`, in the 2026 framing.
    fn eval_call(s: &mut Server, id: u64, expr: &str) -> Json {
        let call = json!({"_meta": meta(json!(MODERN)), "name": "vinex_eval",
                          "arguments": {"expr": expr}});
        one(s, &request(id, "tools/call", Some(call)))["result"].clone()
    }

    #[test]
    fn each_call_runs_under_the_servers_step_limit() {
        let limits = crate::limits::Limits {
            steps: 100,
            ..Default::default()
        };
        let mut s = server_with(limits);
        let items: Vec<String> = (1..=300).map(|i| i.to_string()).collect();
        let r = eval_call(&mut s, 1, &format!("SUM([{}])", items.join(", ")));
        assert_eq!(r["isError"], true, "{r}");
        let e = &r["structuredContent"]["errors"][0];
        assert_eq!(e["code"], "resource", "{r}");
        assert!(
            e["message"]
                .as_str()
                .unwrap()
                .ends_with("restart vinex mcp with a higher --max-steps"),
            "{r}"
        );
        // The next call has its own steps.
        let r = eval_call(&mut s, 2, "1 + 1");
        assert_eq!(r["structuredContent"]["value"]["display"], "2", "{r}");
    }

    #[test]
    fn each_call_has_its_own_timeout() {
        let limits = crate::limits::Limits {
            timeout: Some(std::time::Duration::from_millis(200)),
            ..Default::default()
        };
        let mut s = server_with(limits);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let r = eval_call(&mut s, 1, "1 + 1");
        assert_eq!(r["structuredContent"]["value"]["display"], "2", "{r}");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let r = eval_call(&mut s, 2, "2 + 2");
        assert_eq!(r["structuredContent"]["value"]["display"], "4", "{r}");
    }

    #[test]
    fn a_call_has_30_seconds_unless_timeout_says_otherwise() {
        use std::time::Duration;
        let l = call_limits(None, None, None);
        assert_eq!(l.timeout, Some(Duration::from_secs(30)));
        assert_eq!(
            (l.steps, l.memory),
            (crate::limits::DEFAULT_STEPS, crate::limits::DEFAULT_MEMORY)
        );
        let l = call_limits(Some(7), Some(1024), Some(Duration::from_millis(5)));
        assert_eq!(
            (l.steps, l.memory, l.timeout),
            (7, 1024, Some(Duration::from_millis(5)))
        );
    }
}
