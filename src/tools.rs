//! The MCP tools `vinex mcp` serves (SPEC §15.3): one table for their names,
//! schemas and annotations, and the agent instructions (SPEC §15.7).

use serde_json::{json, Value as Json};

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
mod tests {
    use super::*;

    #[test]
    fn every_input_schema_is_json() {
        for t in TOOLS {
            let j: Json = serde_json::from_str(t.input_schema).unwrap();
            assert_eq!(j["type"], "object", "{}", t.name);
            assert_eq!(j["additionalProperties"], false, "{}", t.name);
        }
    }
}
