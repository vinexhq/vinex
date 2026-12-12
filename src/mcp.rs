//! `vinex mcp`: the Model Context Protocol server over stdio (SPEC §15,
//! `plans/m5-agents-mcp.md` §2). One JSON-RPC message per line; calls run
//! inline, one at a time, on the thread reading stdin.

use crate::root::Root;
use serde_json::{json, Map, Value as Json};
use std::io::{BufRead, Write};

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
    #[allow(dead_code)] // the root and limits are read by `tools/call` (task 6)
    config: Config,
    /// The revision `initialize` negotiated; `None` before any.
    negotiated: Option<&'static str>,
    log: Vec<String>,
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
    let mut out = crate::commands::Output::buffer(usize::MAX);
    crate::commands::JsonOut::new(&mut out).part(&text);
    String::from_utf8(out.into_json()).unwrap_or_default()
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
    match era {
        Era::Initialized => format!("{{{fields}}}"),
        Era::Modern => {
            let sep = if fields.is_empty() { "" } else { "," };
            let info = json!({"io.modelcontextprotocol/serverInfo": server_info()});
            format!("{{\"resultType\":\"complete\",{fields}{sep}\"_meta\":{info}}}")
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

impl Server {
    pub fn new(config: Config) -> Server {
        Server {
            config,
            negotiated: None,
            log: Vec::new(),
        }
    }

    /// One line (without its `\n`): the response lines to write, in order.
    pub fn handle_line(&mut self, line: &[u8]) -> Vec<String> {
        self.respond(line).into_iter().collect()
    }

    /// The answer to a line over [`MAX_LINE`] the reader discarded.
    pub fn line_too_long(&mut self) -> Vec<String> {
        vec![error_line(
            None,
            fail(-32600, "the line is longer than 1 MiB"),
        )]
    }

    /// Lines for stderr since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    fn respond(&mut self, bytes: &[u8]) -> Option<String> {
        let Ok(text) = std::str::from_utf8(bytes) else {
            return Some(error_line(None, fail(-32700, "the line is not UTF-8")));
        };
        let reading = match read_json(text) {
            Ok(r) => r,
            Err(m) => return Some(error_line(None, fail(-32700, m))),
        };
        let message = match reading.value {
            Json::Object(o) => o,
            Json::Array(_) => {
                let m = "batches are not supported; send one message per line";
                return Some(error_line(None, fail(-32600, m)));
            }
            _ => {
                return Some(error_line(
                    None,
                    fail(-32600, "a message must be a JSON object"),
                ))
            }
        };
        if reading.id_repeated {
            let m = "the key `id` appears twice in one object";
            return Some(error_line(None, fail(-32600, m)));
        }
        // A notification is never answered; none has an effect yet.
        let id = message.get("id")?;
        let valid = match id {
            Json::String(_) => true,
            Json::Number(n) => n.is_i64() || n.is_u64(),
            _ => false,
        };
        if !valid {
            let m = "`id` must be a text or an integer";
            return Some(error_line(None, fail(-32600, m)));
        }
        let result = self.request(&reading.repeated, &message);
        Some(match result {
            Ok(body) => line(Some(id), &format!("\"result\":{body}")),
            Err(f) => error_line(Some(id), f),
        })
    }

    /// A request with a valid `id`: its result's JSON text.
    fn request(
        &mut self,
        repeated: &Option<String>,
        message: &Map<String, Json>,
    ) -> Result<String, Failure> {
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
            "initialize" => return self.initialize(params),
            "ping" => return Ok("{}".into()),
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
            "server/discover" => Ok(framed(
                era,
                &members(
                    json!({"supportedVersions": [MODERN], "capabilities": {"tools": {}},
                                "instructions": crate::tools::INSTRUCTIONS,
                                "ttlMs": 3_600_000, "cacheScope": "public"}),
                ),
            )),
            "tools/list" => {
                let mut list = json!({"tools": crate::tools::tools_list_json()});
                if era == Era::Modern {
                    list["ttlMs"] = json!(3_600_000);
                    list["cacheScope"] = json!("public");
                }
                Ok(framed(era, &members(list)))
            }
            _ => self.tools_call(era, params),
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

    /// `tools/call`: `name` and `arguments` checked; the tool run.
    fn tools_call(&mut self, era: Era, params: &Map<String, Json>) -> Result<String, Failure> {
        let Some(name) = params.get("name").and_then(Json::as_str) else {
            return Err(fail(-32602, "tools/call needs a text `name`"));
        };
        if crate::tools::tool(name).is_none() {
            let names: Vec<&str> = crate::tools::TOOLS.iter().map(|t| t.name).collect();
            let m = format!("unknown tool `{name}`; the tools are {}", names.join(", "));
            return Err(fail(-32602, m));
        }
        match params.get("arguments") {
            None | Some(Json::Object(_)) => {}
            Some(_) => return Err(fail(-32602, "`arguments` must be an object")),
        }
        let _ = era;
        Err(fail(-32603, format!("{name} is not served yet")))
    }
}

/// Serves the lines of `input` (SPEC §15.2): each response is written to
/// `output` as one line and flushed, the log to `log`. `Ok` at the end of
/// the input, and when `output` can't be written (the client closed it).
pub fn serve(
    server: &mut Server,
    input: impl std::io::Read,
    mut output: impl Write,
    mut log: impl Write,
) -> std::io::Result<()> {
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
            return Ok(());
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
        let responses = if too_long || line.len() > MAX_LINE {
            server.line_too_long()
        } else if line.iter().all(u8::is_ascii_whitespace) {
            Vec::new()
        } else {
            server.handle_line(&line)
        };
        line.clear();
        too_long = false;
        for l in server.take_log() {
            let _ = writeln!(log, "{l}");
        }
        for r in responses {
            if writeln!(output, "{r}")
                .and_then(|_| output.flush())
                .is_err()
            {
                return Ok(());
            }
        }
        if eof {
            return Ok(());
        }
    }
}

/// `vinex mcp`: serves stdin and stdout, logs to stderr; the exit code.
pub fn serve_stdio(mut server: Server) -> u8 {
    let stdout = std::io::stdout().lock();
    let _ = serve(
        &mut server,
        std::io::stdin().lock(),
        stdout,
        std::io::stderr(),
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value as Json};

    fn server() -> Server {
        let dir = std::env::temp_dir().join(format!("vinex-mcp-unit-{}", std::process::id()));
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
        Server::new(Config {
            root,
            limits: crate::limits::Limits::default(),
            max_output: usize::MAX,
        })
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
        assert!(t.elapsed().as_millis() < 200, "{:?}", t.elapsed());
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
        for line in [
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
    }
}
