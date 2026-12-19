//! The MCP tools `vinex mcp` serves (SPEC §15.3): one table for their names,
//! schemas and annotations, and the agent instructions (SPEC §15.7).

use crate::commands::{self, Assign, FileArg, Output, SetArgs, Surface};
use crate::files::FileError;
use crate::root::{PathRefusal, RequestPath, Root};
use serde_json::{json, Map, Value as Json};

/// The agent instructions (SPEC §15.7), without a final newline: what
/// `vinex agent-instructions` prints, and `instructions` of `initialize`
/// and `server/discover`.
pub const INSTRUCTIONS: &str = "## Calculations
Never do arithmetic in your head. For any calculation, unit or currency
conversion, percentage or date maths, use vinex: the `vinex_*` MCP tools when
you have them, otherwise the `vinex` command.
- One-off: `vinex_eval` with {\"expr\": \"1200 USD * 1.07^3\"}
  (`vinex eval \"1200 USD * 1.07^3\"`).
- Models and data live in `.vx` files: read results with `vinex_get`
  (`vinex get`), see how one is computed with `vinex_explain`
  (`vinex explain`), filter and sort a table with `vinex_query`
  (`vinex query`), list inputs with `vinex_inputs` (`vinex inputs`), and find
  mistakes with `vinex_check` (`vinex check`).
- Try scenarios with `vinex_set` and its `get` list (`vinex set --get`).
- Change a file with `vinex_set` and `write`, add and remove table rows with
  `vinex_add` and `vinex_delete` (`vinex add`, `vinex delete`), then run
  `vinex_calc` (`vinex calc`) to update its results; `vinex_fmt`
  (`vinex fmt`) lays it out.
- Write units on every quantity (`29 USD/month`, `4%/month`, `5 km`).
- A month is 1/12 of a year (30.436875 days); for calendar months use
  `EDATE(date, n)`.
- Don't trust `# =>` values you read in a file: they may be stale. Ask vinex.
- Quote results verbatim (the `display` field). When a result has `\"ok\": false`,
  read each error's `message` and `hint`: the hint holds corrected code.";

/// A tool: what `tools/list` says of it, the command it runs, and how.
pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// Its `inputSchema`, a JSON literal (JSON Schema 2020-12). It also
    /// drives the argument checks.
    pub input_schema: &'static str,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    /// The command it runs, as SPEC §15.3 writes it.
    pub cli: &'static str,
    /// Runs it on arguments already checked against `input_schema`, with
    /// the order of their keys ([`Order`]).
    run: fn(&mut Output, &Root, &Map<String, Json>, &Order),
}

/// The tools, in SPEC §15.3's order.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "vinex_eval",
        title: "Evaluate an expression",
        description: "Evaluate a vinex expression exactly: arithmetic, units, currencies, percentages and dates. Give `file` to use the names of a .vx or Markdown file under the root. Returns vinex's JSON report (schema 1).",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "expr": {"type": "string", "description": "A vinex expression: \"1250 * 1.07^12\", \"(42 km/h * 3 h) to mi\""},
    "file": {"type": "string", "description": "A .vx or Markdown file under the root whose names the expression may use"}
  },
  "required": ["expr"],
  "additionalProperties": false}"#,
        read_only: true,
        destructive: false,
        idempotent: true,
        cli: "vinex eval <expr> [-f <file>]",
        run: run_eval,
    },
    Tool {
        name: "vinex_get",
        title: "Read values from a file",
        description: "Read values, table cells or expressions from a .vx or Markdown file under the root, computed exactly. Returns vinex's JSON report (schema 1); quote each value's `display`.",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "names": {"type": "array", "items": {"type": "string"}, "minItems": 1,
              "description": "Values, cells or expressions: \"ltv\", \"customers[2].mrr\", \"ltv * 2\""}
  },
  "required": ["file", "names"],
  "additionalProperties": false}"#,
        read_only: true,
        destructive: false,
        idempotent: true,
        cli: "vinex get <file> <name>…",
        run: run_get,
    },
    Tool {
        name: "vinex_set",
        title: "Set inputs (what-if)",
        description: "Change inputs, table cells or currency rates of a .vx or Markdown file under the root and see what follows, computed exactly: each value asked for in `get`, with what it was. With `write`, the change is saved to the file; then run `vinex_calc` to update its `# =>` results. Returns vinex's JSON report (schema 1).",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "assignments": {"type": "object", "additionalProperties": {"type": "string"},
                    "description": "Target → value, both text: {\"churn\": \"3%/month\", \"customers[2].seats\": \"14\"}"},
    "rates": {"type": "object", "additionalProperties": {"type": "string"},
              "description": "Currency → rate: {\"EUR\": \"1.10 USD\"}"},
    "get": {"type": "array", "items": {"type": "string"},
            "description": "Values or expressions to show after the change, with what they were"},
    "write": {"type": "boolean", "default": false, "description": "Save the change to the file"},
    "force": {"type": "boolean", "default": false, "description": "Allow overriding formulas and computed cells"}
  },
  "required": ["file"],
  "additionalProperties": false}"#,
        read_only: false,
        destructive: true,
        idempotent: true,
        cli: "vinex set <file> <target>=<value>… [--rate \"<C>=<rate>\"]… [--get <get>]… [--write] [--force]",
        run: run_set,
    },
    Tool {
        name: "vinex_check",
        title: "Check a file",
        description: "Check a .vx or Markdown file under the root without writing it: its errors, its warnings, and the `# =>` results that are out of date. Returns vinex's JSON report (schema 1).",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "overrides": {"type": "boolean", "default": false, "description": "Also list every per-row override"}
  },
  "required": ["file"],
  "additionalProperties": false}"#,
        read_only: true,
        destructive: false,
        idempotent: true,
        cli: "vinex check <file> [--overrides]",
        run: run_check,
    },
    Tool {
        name: "vinex_calc",
        title: "Recompute results",
        description: "Recompute the `# =>` results and computed cells of a .vx or Markdown file under the root and write them to the file; with `check`, write nothing and list what would change. Returns vinex's JSON report (schema 1).",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "check": {"type": "boolean", "default": false, "description": "Write nothing; list what would change"}
  },
  "required": ["file"],
  "additionalProperties": false}"#,
        read_only: false,
        destructive: true,
        idempotent: true,
        cli: "vinex calc <file> [--check]",
        run: run_calc,
    },
    Tool {
        name: "vinex_inputs",
        title: "List a file's inputs",
        description: "List the inputs of a .vx or Markdown file under the root: the values a model's results depend on, each with its value, section and description. Returns vinex's JSON report (schema 1).",
        input_schema: r#"{
  "type": "object",
  "properties": {"file": {"type": "string", "description": "A .vx or Markdown file under the root"}},
  "required": ["file"],
  "additionalProperties": false}"#,
        read_only: true,
        destructive: false,
        idempotent: true,
        cli: "vinex inputs <file>",
        run: run_inputs,
    },
    Tool {
        name: "vinex_explain",
        title: "Explain a value",
        description: "Show how one value or table cell of a .vx or Markdown file under the root is computed: its formula, the formula with the values it read, and its value, computed exactly. Returns vinex's JSON report (schema 1); explain a name in reads to go further.",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "name": {"type": "string", "description": "A value or table cell: \"ltv\", \"customers[2].mrr\""}
  },
  "required": ["file", "name"],
  "additionalProperties": false}"#,
        read_only: true,
        destructive: false,
        idempotent: true,
        cli: "vinex explain <file> <name>",
        run: run_explain,
    },
    Tool {
        name: "vinex_query",
        title: "Query a table",
        description: "Evaluate a table expression (where, sort by, limit, select) on a .vx or Markdown file under the root, computed exactly. Returns vinex's JSON report (schema 1): the table, and source with the declared rows it came from, to use with vinex_set or vinex_delete.",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "query": {"type": "string", "description": "A table expression: \"customers where seats > 20 sort by mrr desc select plan, mrr\""}
  },
  "required": ["file", "query"],
  "additionalProperties": false}"#,
        read_only: true,
        destructive: false,
        idempotent: true,
        cli: "vinex query <file> <query>",
        run: run_query,
    },
    Tool {
        name: "vinex_add",
        title: "Add a table row",
        description: "Append one row to a table of a .vx or Markdown file under the root and save the file. Refused if it would make a value or cell an error, unless force. Then run vinex_calc to update its # => results. Returns vinex's JSON report (schema 1).",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "table": {"type": "string", "description": "A table of the file: \"customers\""},
    "cells": {"type": "object", "additionalProperties": {"type": "string"}, "minProperties": 1,
              "description": "Column → value, both text: {\"plan\": \"startup\", \"seats\": \"5\"}; a computed column only as an override, \"= 600 USD/month\""},
    "force": {"type": "boolean", "default": false, "description": "Write even if the new row makes a value or cell an error"}
  },
  "required": ["file", "table", "cells"],
  "additionalProperties": false}"#,
        read_only: false,
        destructive: false,
        idempotent: false,
        cli: "vinex add <file> <table> <column>=<value>… [--force]",
        run: run_add,
    },
    Tool {
        name: "vinex_delete",
        title: "Delete table rows",
        description: "Delete a row, named by number or condition, from a table of a .vx or Markdown file under the root and save the file; all deletes every row the condition matches. Refused if it would make a value or cell an error, unless force. Returns vinex's JSON report (schema 1).",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "rows": {"type": "string", "description": "A row by number or condition: \"customers[2]\", \"customers[plan == \\\"team\\\"]\""},
    "all": {"type": "boolean", "default": false, "description": "Delete every row the condition matches (otherwise it must match one)"},
    "force": {"type": "boolean", "default": false, "description": "Write even if deleting makes a value or cell an error"}
  },
  "required": ["file", "rows"],
  "additionalProperties": false}"#,
        read_only: false,
        destructive: true,
        idempotent: false,
        cli: "vinex delete <file> <rows> [--all] [--force]",
        run: run_delete,
    },
    Tool {
        name: "vinex_fmt",
        title: "Format a file",
        description: "Lay a .vx or Markdown file under the root out canonically (aligned = and # =>, padded tables) without changing what it means, and save it; with check, write nothing and list the lines that would change. Returns vinex's JSON report (schema 1).",
        input_schema: r#"{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "check": {"type": "boolean", "default": false, "description": "Write nothing; list the lines that would change"}
  },
  "required": ["file"],
  "additionalProperties": false}"#,
        read_only: false,
        destructive: true,
        idempotent: true,
        cli: "vinex fmt <file> [--check]",
        run: run_fmt,
    },
];

/// Every tool's `outputSchema`: the report envelope (schema 1).
fn output_schema() -> Json {
    json!({"type": "object",
           "description": "A vinex JSON report, schema 1: https://github.com/vinexhq/vinex/blob/main/schema/v1.json",
           "properties": {"schema": {"const": 1}, "ok": {"type": "boolean"},
                          "errors": {"type": "array"}, "warnings": {"type": "array"}},
           "required": ["schema", "ok", "errors", "warnings"]})
}

impl Tool {
    /// Its `inputSchema`, parsed (a literal of this file, checked by a
    /// test).
    fn schema(&self) -> Json {
        serde_json::from_str(self.input_schema).unwrap_or(Json::Null)
    }
}

/// The tool named `name`.
pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// The tools as `tools/list` lists them.
pub fn tools_list_json() -> Json {
    TOOLS
        .iter()
        .map(|t| {
            let mut annotations = json!({"readOnlyHint": t.read_only, "openWorldHint": false});
            if !t.read_only {
                annotations["destructiveHint"] = json!(t.destructive);
                annotations["idempotentHint"] = json!(t.idempotent);
            }
            json!({"name": t.name, "title": t.title, "description": t.description,
                   "inputSchema": t.schema(), "outputSchema": output_schema(),
                   "annotations": annotations})
        })
        .collect()
}

/// An expression `vinex_eval` panics on, in unit tests: the worker
/// thread's backstop's test.
#[cfg(test)]
pub(crate) const PANIC_EXPR: &str = "1 + 1 # panic";

/// An expression `vinex_eval` blocks on forever, in unit tests: a call
/// stuck reading a file that never comes.
#[cfg(test)]
pub(crate) const BLOCK_EXPR: &str = "1 + 1 # block";

#[cfg(test)]
thread_local! {
    /// Makes the next [`call`] panic, for the server's backstop's test.
    pub(crate) static PANIC_NEXT_CALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How many times [`call`] was entered, a tool found or not.
    pub(crate) static CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Each argument's name and, when its value is an object, that object's
/// keys, in the order the request wrote them ([`crate::mcp::ordered_keys`]).
/// Empty when unknown: then keys are taken in sorted order.
pub type Order = Vec<(String, Vec<String>)>;

/// Checks the arguments of the tool `name` and runs it on `root`: the
/// report's bytes (at most `out_limit`), and whether its `ok` is false.
/// `None`: no such tool.
pub fn call(
    name: &str,
    args: &Map<String, Json>,
    order: &Order,
    root: &Root,
    out_limit: usize,
) -> Option<(Vec<u8>, bool)> {
    #[cfg(test)]
    CALLS.set(CALLS.get() + 1);
    let t = tool(name)?;
    #[cfg(test)]
    if PANIC_NEXT_CALL.take() || args.get("expr").and_then(Json::as_str) == Some(PANIC_EXPR) {
        panic!("a test panic");
    }
    #[cfg(test)]
    if args.get("expr").and_then(Json::as_str) == Some(BLOCK_EXPR) {
        loop {
            std::thread::park();
        }
    }
    let mut out = Output::buffer(out_limit);
    match check_arguments(t, args) {
        Err((message, hint)) => {
            commands::usage_error(&mut out, &message, Some(&hint), true);
        }
        Ok(()) => (t.run)(&mut out, root, args, order),
    }
    if out.overflowed() {
        // The partial report is dropped; this one is short, so unbounded.
        let msg = format!(
            "the result is larger than {}; ask for less (one value, a filtered table) or \
             restart vinex mcp with a higher --max-output",
            crate::limits::show_size(out_limit)
        );
        let file = args.get("file").and_then(Json::as_str);
        let mut e = commands::resource_json(&msg, file);
        // A query's table is never cut: the way out is a smaller query.
        if t.name == "vinex_query" {
            e["hint"] = json!("the table is never cut; narrow the query with `select` and `limit`");
        }
        out = Output::buffer(usize::MAX);
        commands::print_envelope(&mut out, &[e], &[], &[]);
    }
    Some(report(out))
}

/// Checks `args` against the tool's `inputSchema` (SPEC §15.4), in this
/// order: an unknown argument, a missing one, a wrong type, an empty list
/// or object.
/// `Err`: the `usage` error's message and hint.
fn check_arguments(t: &Tool, args: &Map<String, Json>) -> Result<(), (String, String)> {
    let schema = t.schema();
    let empty = Map::new();
    let props = schema["properties"].as_object().unwrap_or(&empty);
    // In the schema's order.
    let listed: Vec<String> = crate::mcp::ordered_keys(t.input_schema, &["properties"])
        .iter()
        .map(|(k, _)| format!("{k} ({})", kind_wanted(&props[k])))
        .collect();
    let types = format!("its arguments are {}", and_list(&listed));
    if let Some(k) = args.keys().find(|k| !props.contains_key(*k)) {
        return Err((format!("{} has no argument `{k}`", t.name), types));
    }
    let required = schema["required"].as_array().map_or(&[][..], Vec::as_slice);
    if let Some(k) = required
        .iter()
        .filter_map(Json::as_str)
        .find(|k| !args.contains_key(*k))
    {
        return Err((format!("{} needs `{k}`", t.name), types));
    }
    for (k, v) in args {
        check_type(k, &props[k], v, &types)?;
    }
    for (k, v) in args {
        let min = props[k]["minItems"].as_u64().unwrap_or(0);
        if v.as_array().is_some_and(|a| (a.len() as u64) < min) {
            return Err((
                format!("`{k}` is empty"),
                "give at least one name or expression".into(),
            ));
        }
        let min = props[k]["minProperties"].as_u64().unwrap_or(0);
        if v.as_object().is_some_and(|o| (o.len() as u64) < min) {
            return Err((format!("`{k}` is empty"), "give at least one column".into()));
        }
    }
    Ok(())
}

/// Whether `v` is the type `p` wants; `Err`: the message and hint.
fn check_type(k: &str, p: &Json, v: &Json, types: &str) -> Result<(), (String, String)> {
    let wanted = p["type"].as_str().unwrap_or_default();
    let fits = |v: &Json, wanted: &str| match wanted {
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        _ => true,
    };
    // A text given as a number: how to write it.
    let hint = |v: &Json| match v {
        Json::Number(n) if wanted != "boolean" && (n.is_i64() || n.is_u64()) => {
            format!("write it as text: \"{n}\"")
        }
        Json::Number(_) if wanted != "boolean" => "write the number as text, in quotes".into(),
        _ => types.to_string(),
    };
    if !fits(v, wanted) {
        let message = format!("`{k}` must be {}, not {}", kind_wanted(p), kind(v));
        let hint = if wanted == "string" {
            hint(v)
        } else {
            types.to_string()
        };
        return Err((message, hint));
    }
    // An object's values: `assignments.seats`.
    let values = &p["additionalProperties"];
    if let (Some(o), Some(wanted)) = (v.as_object(), values["type"].as_str()) {
        if let Some((key, bad)) = o.iter().find(|(_, x)| !fits(x, wanted)) {
            let message = format!(
                "`{k}.{key}` must be {}, not {}",
                kind_wanted(values),
                kind(bad)
            );
            return Err((message, hint(bad)));
        }
    }
    let items = p["items"]["type"].as_str().unwrap_or_default();
    if let Some(bad) = v
        .as_array()
        .and_then(|a| a.iter().find(|i| !fits(i, items)))
    {
        let message = format!(
            "`{k}` must be {}, not a list holding {}",
            kind_wanted(p),
            kind(bad)
        );
        return Err((message, hint(bad)));
    }
    Ok(())
}

/// The type a property wants, as messages say it.
fn kind_wanted(p: &Json) -> String {
    match p["type"].as_str() {
        Some("string") => "text".into(),
        Some("boolean") => "true or false".into(),
        Some("object") => "an object".into(),
        Some("array") => format!("a list of {}", kind_wanted(&p["items"])),
        _ => "a value".into(),
    }
}

/// The type of a JSON value given, as messages say it.
fn kind(v: &Json) -> &'static str {
    match v {
        Json::Number(_) => "a number",
        Json::String(_) => "a text",
        // As code: "must be text, not true" would read as a negation.
        Json::Bool(true) => "`true`",
        Json::Bool(false) => "`false`",
        Json::Array(_) => "a list",
        Json::Object(_) => "an object",
        Json::Null => "null",
    }
}

/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// The text argument `k` (checked already).
fn text<'a>(args: &'a Map<String, Json>, k: &str) -> Option<&'a str> {
    args.get(k).and_then(Json::as_str)
}

/// A test's `file` that panics when it is resolved: it proves a refused
/// call read nothing.
#[cfg(test)]
const PANIC_IF_READ: &str = "panic-if-read.vx";

/// The hint of a `path` refusal (SPEC §15.5).
const PATH_HINT: &str = "give a path under the root, relative to it or absolute";

/// A request's `file`, resolved under the root; `None` when refused, the
/// `path` error written.
fn resolve(out: &mut Output, root: &Root, given: &str) -> Option<RequestPath> {
    #[cfg(test)]
    assert_ne!(given, PANIC_IF_READ, "read");
    match crate::root::request_path(root, given) {
        Ok(r) => Some(r),
        Err(PathRefusal::Refused(message)) => {
            out.unbounded();
            let e =
                commands::diagnostic("path", &message, Some(PATH_HINT), Some(given), None, None);
            commands::print_envelope(out, &[e], &[], &[]);
            None
        }
        Err(PathRefusal::Unreadable(e)) => {
            commands::load_failed(out, given, walk_error(given, e), true);
            None
        }
    }
}

/// Why the walk to `given` failed, worded as when opening the file fails.
fn walk_error(given: &str, e: std::io::Error) -> FileError {
    crate::files::read_error(given, e)
}

fn run_eval(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let expr = text(args, "expr").unwrap_or_default();
    let file = match text(args, "file") {
        None => None,
        Some(f) => match resolve(out, root, f) {
            Some(r) => Some(r),
            None => return,
        },
    };
    let file = file.as_ref().map(FileArg::Request);
    commands::eval(out, Surface::Mcp, expr, file, true);
}

fn run_get(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let names = texts(args, "names");
    commands::get(out, Surface::Mcp, FileArg::Request(&file), &names, true);
}

/// The list of texts `k` (checked already); empty when absent.
fn texts(args: &Map<String, Json>, k: &str) -> Vec<String> {
    args.get(k)
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_str().map(str::to_string))
        .collect()
}

/// The object of texts `k` (checked already) as target and value pairs,
/// in the order the request wrote them.
fn pairs(args: &Map<String, Json>, order: &Order, k: &str) -> Vec<Assign> {
    let Some(o) = args.get(k).and_then(Json::as_object) else {
        return Vec::new();
    };
    let keys: Vec<&String> = match order.iter().find(|(name, _)| name == k) {
        Some((_, keys)) if keys.len() == o.len() => keys.iter().collect(),
        _ => o.keys().collect(),
    };
    keys.into_iter()
        .filter_map(|key| {
            let value = o.get(key)?.as_str()?;
            Some(Assign::Pair(key.clone(), value.to_string()))
        })
        .collect()
}

fn run_set(out: &mut Output, root: &Root, args: &Map<String, Json>, order: &Order) {
    let assignments = pairs(args, order, "assignments");
    let rates = pairs(args, order, "rates");
    // Before anything is read, as the other argument errors are.
    if assignments.is_empty() && rates.is_empty() {
        let msg = "nothing to set: give assignments or rates";
        commands::usage_error(out, msg, None, true);
        return;
    }
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let get = texts(args, "get");
    let flag = |k: &str| args.get(k).and_then(Json::as_bool).unwrap_or(false);
    let set = SetArgs {
        assignments: &assignments,
        get: &get,
        rates: &rates,
        write: flag("write"),
        force: flag("force"),
    };
    commands::set(out, Surface::Mcp, FileArg::Request(&file), &set, true);
}

fn run_check(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let overrides = args
        .get("overrides")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let files = [FileArg::Request(&file)];
    commands::check(out, Surface::Mcp, &files, true, None, overrides);
}

fn run_calc(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let check = args.get("check").and_then(Json::as_bool).unwrap_or(false);
    let files = [FileArg::Request(&file)];
    commands::check(out, Surface::Mcp, &files, true, Some(check), false);
}

fn run_inputs(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    commands::inputs(out, Surface::Mcp, FileArg::Request(&file), true);
}

fn run_explain(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let name = text(args, "name").unwrap_or_default();
    commands::explain(out, Surface::Mcp, FileArg::Request(&file), name, true);
}

fn run_query(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let query = text(args, "query").unwrap_or_default();
    commands::query(out, Surface::Mcp, FileArg::Request(&file), query, true);
}

fn run_add(out: &mut Output, root: &Root, args: &Map<String, Json>, order: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let table = text(args, "table").unwrap_or_default();
    let cells = pairs(args, order, "cells");
    let force = args.get("force").and_then(Json::as_bool).unwrap_or(false);
    let file = FileArg::Request(&file);
    commands::add(out, Surface::Mcp, file, table, &cells, force, true);
}

fn run_delete(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let rows = text(args, "rows").unwrap_or_default();
    let flag = |k: &str| args.get(k).and_then(Json::as_bool).unwrap_or(false);
    let file = FileArg::Request(&file);
    commands::delete(
        out,
        Surface::Mcp,
        file,
        rows,
        flag("all"),
        flag("force"),
        true,
    );
}

fn run_fmt(out: &mut Output, root: &Root, args: &Map<String, Json>, _: &Order) {
    let Some(file) = resolve(out, root, text(args, "file").unwrap_or_default()) else {
        return;
    };
    let check = args.get("check").and_then(Json::as_bool).unwrap_or(false);
    let files = [FileArg::Request(&file)];
    commands::fmt(out, Surface::Mcp, &files, check, true);
}

/// A report's bytes and whether its `ok` is false.
fn report(out: Output) -> (Vec<u8>, bool) {
    let bytes = out.into_json();
    let is_error = !bytes.starts_with(br#"{"schema":1,"ok":true"#);
    (bytes, is_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch root holding `pricing.vx`, removed when dropped.
    struct Scratch(std::path::PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch() -> Scratch {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vinex-tools-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pricing = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/pricing.vx");
        std::fs::copy(pricing, dir.join("pricing.vx")).unwrap();
        Scratch(std::fs::canonicalize(&dir).unwrap())
    }

    /// `name`'s report for `args`, parsed, and its `isError`.
    fn run(name: &str, args: Json) -> (Json, bool) {
        let s = scratch();
        let args = args.as_object().unwrap().clone();
        let root = Root::scratch(&s.0);
        let (bytes, is_error) = call(name, &args, &Order::new(), &root, usize::MAX).unwrap();
        (serde_json::from_slice(&bytes).unwrap(), is_error)
    }

    fn eval(args: Json) -> (Json, bool) {
        run("vinex_eval", args)
    }

    /// The one `usage` error of a report: its message and hint.
    fn usage(report: &Json) -> (&str, Option<&str>) {
        let errors = report["errors"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{report}");
        let e = &errors[0];
        assert_eq!(
            (&e["code"], &e["file"], report["ok"].as_bool()),
            (&json!("usage"), &Json::Null, Some(false)),
            "{report}"
        );
        (e["message"].as_str().unwrap(), e["hint"].as_str())
    }

    #[test]
    fn vinex_eval_needs_expr() {
        let (r, is_error) = eval(json!({}));
        assert!(is_error);
        assert_eq!(
            usage(&r),
            (
                "vinex_eval needs `expr`",
                Some("its arguments are expr (text) and file (text)")
            )
        );
    }

    #[test]
    fn explaining_an_expression_hints_the_mcp_call_for_it() {
        let (r, is_error) = run(
            "vinex_explain",
            json!({"file": "pricing.vx", "name": "ltv * \"x\""}),
        );
        assert!(is_error);
        assert_eq!(
            usage(&r),
            (
                "explain takes a value or a table cell, not an expression",
                Some(r#"call vinex_eval with {"expr": "ltv * \"x\"", "file": "pricing.vx"}"#)
            )
        );
    }

    #[test]
    fn querying_what_is_not_a_table_hints_the_mcp_call_to_read_it() {
        let (r, is_error) = run(
            "vinex_query",
            json!({"file": "pricing.vx", "query": "ltv * 2"}),
        );
        assert!(is_error);
        assert_eq!(
            usage(&r),
            (
                "`ltv * 2` is a number, not a table",
                Some(r#"call vinex_get with {"file": "pricing.vx", "names": ["ltv * 2"]}"#)
            )
        );
    }

    #[test]
    fn explain_keeps_the_first_1000_reads_and_counts_the_rest() {
        let s = scratch();
        let mut text = String::from("# vinex 0.1\n");
        for i in 0..1005 {
            text.push_str(&format!("a{i} = {i}\n"));
        }
        let sum: Vec<String> = (0..1005).map(|i| format!("a{i}")).collect();
        text.push_str(&format!("x = {}\n", sum.join(" + ")));
        std::fs::write(s.0.join("many.vx"), text).unwrap();
        let args = json!({"file": "many.vx", "name": "x"});
        let root = Root::scratch(&s.0);
        let (bytes, is_error) = call(
            "vinex_explain",
            args.as_object().unwrap(),
            &Order::new(),
            &root,
            usize::MAX,
        )
        .unwrap();
        assert!(!is_error);
        let raw = String::from_utf8(bytes).unwrap();
        let r: Json = serde_json::from_str(&raw).unwrap();
        let x = &r["explain"];
        assert_eq!(x["reads"].as_array().unwrap().len(), 1000);
        assert_eq!(x["reads"][999]["name"], "a999");
        assert_eq!(x["reads_omitted"], 5);
        assert!(raw.contains(r#"}],"reads_omitted":5,"section":"#), "{raw}");
        // What was asked for is never cut.
        assert!(x["substituted"]
            .as_str()
            .unwrap()
            .ends_with("1,003 + 1,004"));
    }

    #[test]
    fn fmt_keeps_the_first_1000_changes_and_counts_the_rest() {
        let s = scratch();
        let mut text = String::from("# vinex 0.1\n");
        for i in 0..1005 {
            text.push_str(&format!("a{i}=1\n\n"));
        }
        std::fs::write(s.0.join("many.vx"), text).unwrap();
        let args = json!({"file": "many.vx", "check": true});
        let root = Root::scratch(&s.0);
        let (bytes, is_error) = call(
            "vinex_fmt",
            args.as_object().unwrap(),
            &Order::new(),
            &root,
            usize::MAX,
        )
        .unwrap();
        assert!(!is_error);
        let raw = String::from_utf8(bytes).unwrap();
        let r: Json = serde_json::from_str(&raw).unwrap();
        let f = &r["files"][0];
        assert_eq!(f["changes"].as_array().unwrap().len(), 1000);
        assert_eq!(f["changes"][999]["new"], "a999 = 1");
        assert_eq!(f["changes_omitted"], 5);
        assert!(raw.contains(r#"}],"changes_omitted":5,"file":"#), "{raw}");
    }

    #[test]
    fn every_input_schema_is_json() {
        for t in TOOLS {
            let j: Json = serde_json::from_str(t.input_schema).unwrap();
            assert_eq!(j["type"], "object", "{}", t.name);
            assert_eq!(j["additionalProperties"], false, "{}", t.name);
        }
    }

    #[test]
    fn vinex_eval_has_no_other_argument() {
        let (r, is_error) = eval(json!({"expr": "1", "wrte": true}));
        assert!(is_error);
        assert_eq!(
            usage(&r),
            (
                "vinex_eval has no argument `wrte`",
                Some("its arguments are expr (text) and file (text)")
            )
        );
    }

    #[test]
    fn a_number_is_not_text() {
        let (r, is_error) = eval(json!({"expr": 12}));
        assert!(is_error);
        assert_eq!(
            usage(&r),
            (
                "`expr` must be text, not a number",
                Some(r#"write it as text: "12""#)
            )
        );
    }

    #[test]
    fn other_values_are_not_text() {
        let hint = Some("its arguments are expr (text) and file (text)");
        for (v, kind) in [
            (json!(true), "`true`"),
            (json!(false), "`false`"),
            (json!([]), "a list"),
            (json!({}), "an object"),
            (Json::Null, "null"),
        ] {
            let (r, is_error) = eval(json!({"expr": v}));
            assert!(is_error);
            let message = format!("`expr` must be text, not {kind}");
            assert_eq!(usage(&r), (message.as_str(), hint));
        }
    }

    /// A request's own error is short apart from what it echoes: never
    /// turned into "the result is larger than 1K".
    #[test]
    fn request_errors_are_never_capped() {
        let s = scratch();
        let root = Root::scratch(&s.0);
        let code = |name: &str, args: Json| {
            let args = args.as_object().unwrap().clone();
            let (bytes, _) = call(name, &args, &Order::new(), &root, 1024).unwrap();
            let r: Json = serde_json::from_slice(&bytes).unwrap();
            r["errors"][0]["code"].as_str().unwrap().to_string()
        };
        let long = format!("{}.vx", "x".repeat(2000));
        assert_eq!(
            code("vinex_get", json!({"file": long, "names": ["x"]})),
            "path"
        );
        let dotdot = format!("../{long}");
        assert_eq!(
            code("vinex_get", json!({"file": dotdot, "names": ["x"]})),
            "path"
        );
        let mut unknown = serde_json::Map::new();
        unknown.insert("zz".repeat(1000), json!(1));
        assert_eq!(code("vinex_get", Json::Object(unknown)), "usage");
    }

    /// A swap during the walk can make the OS say "invalid argument" (seen
    /// on macOS): the file changing, worded as when the open sees it.
    #[cfg(unix)]
    #[test]
    fn walk_errors_read_as_the_open_does() {
        let einval = std::io::Error::from_raw_os_error(libc::EINVAL);
        let changed = "`sub/a.vx` changed while vinex was reading it";
        assert!(matches!(walk_error("sub/a.vx", einval), FileError::Path(m) if m == changed));
        let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert!(matches!(walk_error("sub/a.vx", missing), FileError::Io(_)));
    }

    #[test]
    fn an_object_of_texts_holds_only_texts() {
        let (r, is_error) = run(
            "vinex_set",
            json!({"file": PANIC_IF_READ, "assignments": {"churn": "3%", "seats": 14}}),
        );
        assert!(is_error);
        let expected = (
            "`assignments.seats` must be text, not a number",
            Some(r#"write it as text: "14""#),
        );
        assert_eq!(usage(&r), expected);
    }

    #[test]
    fn the_hint_lists_the_arguments_in_the_schemas_order() {
        let (r, _) = run("vinex_set", json!({"file": PANIC_IF_READ, "wrte": true}));
        let hint = "its arguments are file (text), assignments (an object), rates (an object), \
                    get (a list of text), write (true or false) and force (true or false)";
        assert_eq!(usage(&r), ("vinex_set has no argument `wrte`", Some(hint)));
    }

    #[test]
    fn nothing_to_set_is_refused_before_the_file_is_read() {
        for args in [
            json!({"file": PANIC_IF_READ}),
            json!({"file": PANIC_IF_READ, "assignments": {}, "rates": {}, "get": ["ltv"]}),
        ] {
            let (r, _) = run("vinex_set", args);
            assert_eq!(
                usage(&r),
                ("nothing to set: give assignments or rates", None)
            );
        }
    }

    #[test]
    fn empty_cells_are_refused_before_the_file_is_read() {
        let args = json!({"file": PANIC_IF_READ, "table": "customers", "cells": {}});
        let (r, _) = run("vinex_add", args);
        assert_eq!(
            usage(&r),
            ("`cells` is empty", Some("give at least one column"))
        );
    }

    #[test]
    fn a_list_holding_a_boolean_names_it_as_code() {
        let (r, _) = run("vinex_get", json!({"file": "x.vx", "names": [false]}));
        let message = "`names` must be a list of text, not a list holding `false`";
        assert_eq!(usage(&r).0, message);
    }

    #[test]
    fn arguments_are_checked_before_any_file_is_read() {
        for args in [
            json!({"file": PANIC_IF_READ, "names": []}),
            json!({"file": PANIC_IF_READ, "names": "ltv"}),
            json!({"file": PANIC_IF_READ, "names": ["ltv"], "nmes": ["x"]}),
            json!({"file": PANIC_IF_READ}),
            json!({"file": PANIC_IF_READ, "names": ["ltv", 7]}),
        ] {
            let (r, is_error) = run("vinex_get", args.clone());
            assert!(is_error, "{args}");
            usage(&r);
        }
        let (r, _) = run("vinex_eval", json!({"expr": 1, "file": PANIC_IF_READ}));
        usage(&r);
    }

    #[test]
    #[should_panic(expected = "read")]
    fn the_panic_path_panics_when_resolved() {
        run("vinex_get", json!({"file": PANIC_IF_READ, "names": ["x"]}));
    }

    #[test]
    fn vinex_eval_runs_eval() {
        let (r, is_error) = eval(json!({"expr": "1 + 1"}));
        assert!(!is_error, "{r}");
        assert_eq!(r["value"]["display"], "2", "{r}");
        let (r, is_error) = eval(json!({"expr": "29 USD + 7%"}));
        assert!(is_error, "{r}");
        assert_eq!(r["errors"][0]["code"], "unit-mismatch", "{r}");
    }

    #[test]
    fn a_number_that_isnt_an_exact_integer_is_not_quoted_in_the_hint() {
        for n in [
            "0.30000000000000000001",
            "12345678901234567890123",
            "1.5",
            "1e3",
        ] {
            let args = format!(r#"{{"expr":{n}}}"#);
            let (r, _) = eval(serde_json::from_str(&args).unwrap());
            assert_eq!(
                usage(&r),
                (
                    "`expr` must be text, not a number",
                    Some("write the number as text, in quotes")
                ),
                "{n}"
            );
        }
        let (r, _) = eval(json!({"expr": -7}));
        assert_eq!(usage(&r).1, Some(r#"write it as text: "-7""#));
    }
}
