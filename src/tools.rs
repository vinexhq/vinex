//! The MCP tools `vinex mcp` serves (SPEC §15.3): one table for their names,
//! schemas and annotations, and the agent instructions (SPEC §15.7).

use crate::commands::{Output, Surface};
use serde_json::{json, Map, Value as Json};

/// The agent instructions: `instructions` of `initialize` and
/// `server/discover` (SPEC §15.7).
pub const INSTRUCTIONS: &str = "## Calculations
Never do arithmetic in your head. For any calculation, unit or currency
conversion, percentage or date maths, use vinex: the `vinex_*` MCP tools when
you have them, otherwise the `vinex` command.
- One-off: `vinex_eval` with {\"expr\": \"1200 USD * 1.07^3\"}
  (`vinex eval \"1200 USD * 1.07^3\"`).
- Models and data live in `.vx` files: read results with `vinex_get`
  (`vinex get`), try scenarios with `vinex_set` and its `get` list
  (`vinex set --get`), list inputs with `vinex_inputs` (`vinex inputs`), find
  mistakes with `vinex_check` (`vinex check`), and run `vinex_calc`
  (`vinex calc`) after editing a file.
- Write units on every quantity (`29 USD/month`, `4%/month`, `5 km`).
- A month is 1/12 of a year (30.436875 days); for calendar months use
  `EDATE(date, n)`.
- Don't trust `# =>` values you read in a file: they may be stale. Ask vinex.
- Quote results verbatim (the `display` field). When a result has `\"ok\": false`,
  read each error's `message` and `hint`: the hint holds corrected code.
";

/// A tool: what `tools/list` says of it.
pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// Its `inputSchema`, a JSON literal (JSON Schema 2020-12).
    pub input_schema: &'static str,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
}

/// The tools, in SPEC §15.3's order.
pub const TOOLS: &[Tool] = &[Tool {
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
}];

/// Every tool's `outputSchema`: the report envelope (schema 1).
fn output_schema() -> Json {
    json!({"type": "object",
           "description": "A vinex JSON report, schema 1: https://github.com/vinexhq/vinex/blob/main/schema/v1.json",
           "properties": {"schema": {"const": 1}, "ok": {"type": "boolean"},
                          "errors": {"type": "array"}, "warnings": {"type": "array"}},
           "required": ["schema", "ok", "errors", "warnings"]})
}

impl Tool {
    /// The names of its arguments, from its `inputSchema`.
    fn arguments(&self) -> Vec<String> {
        let schema: Json = serde_json::from_str(self.input_schema).unwrap_or(Json::Null);
        match &schema["properties"] {
            Json::Object(p) => p.keys().cloned().collect(),
            _ => Vec::new(),
        }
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
            // The schemas are literals of this file, checked by a test.
            let input: Json = serde_json::from_str(t.input_schema).unwrap_or(Json::Null);
            json!({"name": t.name, "title": t.title, "description": t.description,
                   "inputSchema": input, "outputSchema": output_schema(),
                   "annotations": annotations})
        })
        .collect()
}

#[cfg(test)]
thread_local! {
    /// Makes the next [`call`] panic, for the server's backstop's test.
    pub(crate) static PANIC_NEXT_CALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Checks the arguments of the tool `name` and runs it: the report's bytes
/// (at most `out_limit`), and whether its `ok` is false. `None`: no such
/// tool.
pub fn call(
    name: &str,
    args: &Map<String, Json>,
    surface: Surface,
    out_limit: usize,
) -> Option<(Vec<u8>, bool)> {
    let t = tool(name)?;
    #[cfg(test)]
    if PANIC_NEXT_CALL.take() {
        panic!("a test panic");
    }
    let mut out = Output::buffer(out_limit);
    let names = t.arguments();
    if let Some(other) = args.keys().find(|k| !names.contains(k)) {
        usage(
            &mut out,
            &format!("{name} has no argument `{other}`"),
            Some(&format!("its arguments are {}", names.join(" and "))),
        );
    } else if args.get("expr").is_none() {
        usage(&mut out, &format!("{name} needs `expr`"), Some(TYPES));
    } else if let Some((key, v)) = args.iter().find(|(_, v)| !v.is_string()) {
        let (kind, hint) = match v {
            // Only an integer is shown exactly; another number's value may
            // already be rounded.
            Json::Number(n) if n.is_i64() || n.is_u64() => {
                ("a number", format!("write it as text: \"{n}\""))
            }
            Json::Number(_) => ("a number", "write the number as text, in quotes".into()),
            Json::Bool(true) => ("true", TYPES.to_string()),
            Json::Bool(false) => ("false", TYPES.to_string()),
            Json::Array(_) => ("a list", TYPES.to_string()),
            Json::Object(_) => ("an object", TYPES.to_string()),
            _ => ("null", TYPES.to_string()),
        };
        usage(
            &mut out,
            &format!("`{key}` must be text, not {kind}"),
            Some(&hint),
        );
    } else if args.contains_key("file") {
        // Temporary: phase 3 resolves `file` under the root.
        usage(&mut out, "`file` is not supported yet", None);
    } else if let Some(Json::String(expr)) = args.get("expr") {
        crate::commands::eval(&mut out, surface, expr, None, true);
    }
    Some(report(out))
}

/// The hint of an argument missing or of the wrong type.
const TYPES: &str = "its arguments are expr (text) and file (text)";

/// A `usage` tool result: the CLI's `usage_error` report.
fn usage(out: &mut Output, message: &str, hint: Option<&str>) {
    crate::commands::usage_error(out, message, hint, true);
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

    /// `vinex_eval`'s report for `args`, parsed, and its `isError`.
    fn eval(args: Json) -> (Json, bool) {
        let args = args.as_object().unwrap().clone();
        let (bytes, is_error) = call("vinex_eval", &args, Surface::Mcp, usize::MAX).unwrap();
        (serde_json::from_slice(&bytes).unwrap(), is_error)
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
                Some("its arguments are expr and file")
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
            (json!(true), "true"),
            (json!(false), "false"),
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

    #[test]
    fn file_is_not_supported_yet() {
        let (r, is_error) = eval(json!({"expr": "1", "file": "p.vx"}));
        assert!(is_error);
        assert_eq!(usage(&r), ("`file` is not supported yet", None));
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
