//! File structure: declarations, tables, grids, comments and annotations.

use crate::ast::{Expr, Node, NodeId};
use crate::lexer::{lex, lex_head, Tok, Token};
use crate::num::{check_range, mul_reduced, R};
use crate::parser::{parse_expression, parse_from, parse_known, parse_unit_text, ParseError};
use crate::text::{class, ident, refused, Place};
use crate::units::{Registry, Unit};
use crate::util::{bracket_depth, split_comment};
use crate::value::{Hint, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct SrcLine {
    /// 0-based line number in the file.
    pub no: usize,
    /// Byte column in the file line where `text` starts (a Markdown block's
    /// content may be indented, SPEC §14.5).
    pub col: usize,
    /// The Markdown block the line is in; a declaration never continues
    /// into another block.
    pub block: usize,
    pub text: String,
}

impl SrcLine {
    /// A whole line of a `.vx` file.
    pub fn new(no: usize, text: impl Into<String>) -> SrcLine {
        SrcLine {
            no,
            col: 0,
            block: 0,
            text: text.into(),
        }
    }
}

/// Text of one expression with a map back to file positions.
#[derive(Clone, Debug)]
pub struct Source {
    pub text: String,
    /// (byte offset in `text`, file line, byte column in that line)
    pub map: Vec<(usize, usize, usize)>,
}

impl Source {
    fn single(text: &str, line: usize, col: usize) -> Source {
        Source {
            text: text.to_string(),
            map: vec![(0, line, col)],
        }
    }
    pub fn loc(&self, off: usize) -> (usize, usize) {
        // The map is in offset order: the last entry at or before `off`.
        let k = self.map.partition_point(|m| m.0 <= off);
        let best = self.map[k.saturating_sub(1)];
        (best.1, best.2 + off.saturating_sub(best.0))
    }
    pub fn slice(&self, span: (usize, usize)) -> &str {
        let e = span.1.min(self.text.len());
        let s = span.0.min(e);
        &self.text[s..e]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sev {
    Error,
    Warning,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub sev: Sev,
    pub code: String,
    pub msg: String,
    pub hint: Option<String>,
    /// 0-based file line and byte column.
    pub line: usize,
    pub col: usize,
    pub len: usize,
    pub name: Option<String>,
}

/// Where `calc` writes a `# =>` annotation.
#[derive(Clone, Debug)]
pub struct Annot {
    pub line: usize,
    /// Byte index of an existing `# =>`.
    pub at: Option<usize>,
    /// Existing annotation text after `# =>`, trimmed.
    pub existing: Option<String>,
    /// End of the code on that line (trailing spaces excluded).
    pub code_end: usize,
}

#[derive(Clone, Debug)]
pub struct ValueDecl {
    pub name: String,
    pub expr: Result<Expr, ParseError>,
    pub src: usize,
    pub line: usize,
    pub annot: Annot,
    /// Annotations on its other lines: stale, `calc` removes them (§11.1).
    pub stray: Vec<Annot>,
    pub desc: Vec<String>,
    pub section: Option<String>,
    /// Single-line declarations: byte range of the expression, for `set --write`.
    pub rhs: Option<(usize, usize, usize)>,
}

impl ValueDecl {
    pub fn is_input(&self) -> bool {
        matches!(&self.expr, Ok(e) if e.is_constant())
    }
    pub fn is_literal(&self) -> bool {
        matches!(&self.expr, Ok(e) if e.is_literal_input())
    }
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub name: String,
    pub params: Vec<String>,
    pub body: Result<Expr, ParseError>,
    pub src: usize,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub enum ColSpec {
    Type(String),
    Unit(Unit, Hint),
}

#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    pub spec: Option<ColSpec>,
    pub formula: Option<(Result<Expr, ParseError>, usize)>,
    pub right: bool,
    /// Bytes `at.0..at.0 + at.1` of the header line write the name.
    pub at: (usize, usize),
}

#[derive(Clone, Debug)]
pub enum CellContent {
    Blank,
    Lit(Value),
    Formula(Result<Expr, ParseError>, usize),
    /// Last computed value in a computed column (ignored on read).
    Output(String),
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub content: CellContent,
    pub line: usize,
    /// Byte range between the cell's pipes.
    pub start: usize,
    pub end: usize,
}

/// How a data row is written: how many of its cells are in the text, and
/// where cells missing from it would go (§9.1).
#[derive(Clone, Debug)]
pub struct RowShape {
    /// Cells written in the row; the rest of `rows[r]` are blank padding.
    pub present: usize,
    /// Whether the last present cell has its closing pipe.
    pub closed: bool,
    /// Bytes `at..end` of the line are replaced to complete the row: after
    /// the last pipe (`at == end`), or for a row with no closing pipe, the
    /// spaces after its last cell.
    pub at: usize,
    pub end: usize,
}

#[derive(Clone, Debug)]
pub struct TableDecl {
    pub name: String,
    pub excel: bool,
    /// More rows than [`MAX_ROWS`]: the table is a `limit` error and holds
    /// none of them.
    pub too_many_rows: bool,
    pub cols: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
    pub shapes: Vec<RowShape>,
    pub line: usize,
    /// The header row's line.
    pub header: usize,
    /// The separator row's line (`| --- |`), if it has one (§9.1).
    pub sep: Option<usize>,
    pub desc: Vec<String>,
    pub section: Option<String>,
}

impl TableDecl {
    pub fn col(&self, name: &str) -> Option<usize> {
        self.cols.iter().position(|c| c.name == name)
    }
}

#[derive(Clone, Debug)]
pub struct GridCell {
    pub content: CellContent,
    pub annot: Option<Annot>,
    /// Where its value is written: line, and byte column in it.
    pub line: usize,
    pub col: usize,
}

#[derive(Clone, Debug)]
pub struct GridDecl {
    pub name: String,
    pub cells: BTreeMap<(usize, usize), (String, GridCell)>,
    pub line: usize,
    /// The last declared row and column (0 when none): where `A:A` and
    /// `1:1` end (§10.1).
    pub last: (usize, usize),
}

/// A `rate FROM = n TO` declaration: its line and the end of its code.
#[derive(Clone, Debug)]
pub struct RateDecl {
    pub from: String,
    pub to: String,
    pub line: usize,
    pub end: usize,
    /// Where `from` is written on the line.
    pub at: usize,
    /// It declares a rate (it isn't a differing duplicate).
    pub accepted: bool,
}

#[derive(Debug)]
pub struct Doc {
    pub reg: Registry,
    pub sources: Vec<Source>,
    pub values: Vec<ValueDecl>,
    pub value_idx: HashMap<String, usize>,
    pub fns: HashMap<String, FnDecl>,
    pub tables: Vec<TableDecl>,
    pub table_idx: HashMap<String, usize>,
    pub grids: Vec<GridDecl>,
    pub grid_idx: HashMap<String, usize>,
    pub diags: Vec<Diag>,
    /// The version line `# vinex 0.1` is there (§4.1).
    pub pragma: bool,
    /// The file (or Markdown namespace) is written for another vinex
    /// version, or its version line is malformed: nothing in it is read, and
    /// every request is this `parse` error (§4.1).
    pub refused: Option<Value>,
    /// Functions whose declaration was rejected, by name as declared
    /// (case-sensitive, §4.3): a call to one is its declaration's error (§6.2).
    pub rejected_fns: HashMap<String, Value>,
    /// Lines that are version lines: not descriptions.
    pub version_lines: std::collections::HashSet<usize>,
    pub line_text: HashMap<usize, String>,
    /// Byte column in the file where a line's text starts, when not 0 (an
    /// indented Markdown fence): messages give file columns.
    pub line_col: HashMap<usize, usize>,
    /// Every rate declaration whose currencies are valid, even if its
    /// amount is not (so `set --rate` can fix it).
    pub rates: Vec<RateDecl>,
    /// Every name declared, where it is written (look-alike names, §4.3).
    pub names: Vec<NameSite>,
    /// The literal cells whose unit converts between calendar and fixed
    /// time (`1 month` in a `days` column, `20 days/month`): the pair (an
    /// index into `convention_pairs`) and the cell's text as a source.
    /// Reading one warns `convention` (§8.3).
    pub lit_conventions: HashMap<LitAt, (u32, usize)>,
    pub convention_pairs: Vec<(String, String)>,
    /// For long lines, `(byte, characters before it)` every
    /// [`MARK_BYTES`] bytes, built when a column is first asked for: many
    /// errors on one long line each cost a bounded count.
    char_marks: RefCell<HashMap<usize, Vec<(usize, usize)>>>,
    /// What `vinex fmt` lays out.
    pub layout: Layout,
}

/// What `vinex fmt` lays out (SPEC §14.7), recorded while the unit is read:
/// every value declaration, table and grid written, whether the document
/// accepts it or not (a duplicate name is still laid out). Lines are file
/// lines; byte columns are in the unit's text of the line.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub decls: Vec<DeclLayout>,
    pub tables: Vec<TableLayout>,
    pub grids: Vec<GridLayout>,
}

/// A value declaration's lines.
#[derive(Clone, Debug, PartialEq)]
pub struct DeclLayout {
    pub first: usize,
    /// Its last line: where its annotation goes (§11.1).
    pub last: usize,
    /// Bytes `0..name` of the first line write the name; `eq` is just past
    /// its `=`.
    pub name: usize,
    pub eq: usize,
    /// Where its annotation (`# =>`) starts on its last line, if it has one.
    pub annot: Option<usize>,
}

/// How a separator cell aligns its column (§9.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// `---`
    Plain,
    /// `:--`
    Left,
    /// `--:`
    Right,
    /// `:-:`
    Center,
}

/// A table's lines: its `table name` line, header row, separator row (with
/// each cell's alignment and how many dashes and colons it has) and rows.
#[derive(Clone, Debug, PartialEq)]
pub struct TableLayout {
    pub head: usize,
    pub header: usize,
    pub sep: Option<(usize, Vec<(Align, usize)>)>,
    pub rows: Vec<usize>,
}

/// A grid's cell lines, in runs: a blank line ends a run (comment lines
/// don't). Each cell line with where its annotation starts, if it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct GridLayout {
    pub head: usize,
    pub runs: Vec<Vec<(usize, Option<usize>)>>,
}

/// A literal cell: table, row and column, or grid, row and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LitAt {
    Cell(usize, usize, usize),
    GCell(usize, usize, usize),
}

/// Lines longer than this get [`Doc::char_marks`], at this spacing.
const MARK_BYTES: usize = 256;

/// A declared name and the bytes `col..col + len` of line `line` that
/// write it (as written, before NFKC).
#[derive(Debug, Clone, PartialEq)]
pub struct NameSite {
    pub name: String,
    pub kind: NameKind,
    pub line: usize,
    pub col: usize,
    pub len: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NameKind {
    Value,
    Function,
    Table,
    Grid,
    Unit,
    /// A parameter of the function declared on this line.
    Param(usize),
    /// A column of this table (its index in [`Doc::tables`]).
    Column(usize),
}

impl Doc {
    /// The document as parsing its text without rows `rows` (0-based,
    /// ascending) of table `t` would make it, its other lines keeping
    /// their numbers as read: what `delete` evaluates (SPEC §14.1), so the
    /// file needn't be parsed twice. A row's cells, its shape, its literal
    /// conventions and the diagnostics on its line go with it; the rows
    /// after it move up.
    pub fn remove_rows(&mut self, t: usize, rows: &[usize]) {
        let table = &mut self.tables[t];
        let lines: std::collections::HashSet<usize> =
            rows.iter().map(|&r| table.rows[r][0].line).collect();
        let mut k = 0;
        table.rows.retain(|_| {
            k += 1;
            rows.binary_search(&(k - 1)).is_err()
        });
        let mut k = 0;
        table.shapes.retain(|_| {
            k += 1;
            rows.binary_search(&(k - 1)).is_err()
        });
        if self
            .lit_conventions
            .keys()
            .any(|at| matches!(at, LitAt::Cell(lt, ..) if *lt == t))
        {
            self.lit_conventions = std::mem::take(&mut self.lit_conventions)
                .into_iter()
                .filter_map(|(at, v)| match at {
                    LitAt::Cell(lt, r, c) if lt == t => {
                        let gone = rows.partition_point(|&d| d < r);
                        (rows.get(gone) != Some(&r)).then_some((LitAt::Cell(lt, r - gone, c), v))
                    }
                    _ => Some((at, v)),
                })
                .collect();
        }
        self.diags.retain(|d| !lines.contains(&d.line));
    }

    /// The declared table node `id` of `e` names (`u` or `$u`), if any.
    pub fn table_named(&self, e: &crate::ast::Expr, id: crate::ast::NodeId) -> Option<usize> {
        match &e[id] {
            crate::ast::Node::Name(n, _) | crate::ast::Node::Top(n, _) => {
                self.table_idx.get(&**n).copied()
            }
            _ => None,
        }
    }

    /// The 1-based file column, in characters, of byte `col` of line
    /// `line`'s text. The indentation before the text is spaces.
    pub fn file_col(&self, line: usize, col: usize) -> usize {
        let text = self.line_text.get(&line).map_or("", String::as_str);
        let indent = self.line_col.get(&line).copied().unwrap_or(0);
        if text.len() <= MARK_BYTES || col <= MARK_BYTES {
            return indent + crate::report::char_col(text, col);
        }
        let mut marks = self.char_marks.borrow_mut();
        let marks = marks.entry(line).or_insert_with(|| {
            let mut m = vec![(0, 0)];
            for (n, (i, _)) in text.char_indices().enumerate() {
                if i >= m[m.len() - 1].0 + MARK_BYTES {
                    m.push((i, n));
                }
            }
            m
        });
        let col = col.min(text.len());
        if !text.is_char_boundary(col) {
            return indent + 1; // as `char_col` counts it
        }
        let (byte, before) = marks[marks.partition_point(|m| m.0 <= col) - 1];
        indent + before + text[byte..col].chars().count() + 1
    }
}

const NAME_HINT: &str = "a name is letters, digits and `_`, and doesn't start with a digit";

/// Reserved words, never usable as names (§4.3).
fn is_reserved(name: &str) -> bool {
    matches!(name, "and" | "or" | "not" | "true" | "false" | "blank")
}

/// Contextual keywords that start declarations (§4.3).
const DECL_KEYWORDS: &[&str] = &["table", "grid", "fn", "import", "unit", "rate"];

fn first_line_len(text: &str) -> usize {
    text.lines().next().map_or(0, str::len)
}

/// What a column-0 code line (comment removed, not blank, not a comment or
/// heading) starts, as `Builder::declarations` reads it.
#[derive(PartialEq)]
enum TopLevel {
    Table,
    Grid,
    UnitOrRate,
    /// A value or `fn` declaration (or a line read as one).
    Expression,
    /// An `import`, or nothing that continues.
    Other,
}

/// What a column-0 code line starts ([`top_level_of`]), and for a value
/// declaration the name it declares.
fn top_level_named(code: &str) -> (TopLevel, Option<String>) {
    if code.starts_with('#') {
        return (TopLevel::Other, None);
    }
    let toks = lex_head(code).unwrap_or_default();
    let named = match (toks.first().map(|t| &t.tok), toks.get(1).map(|t| &t.tok)) {
        (Some(Tok::Ident(n)), Some(Tok::Sym("="))) => Some(n.clone()),
        _ => None,
    };
    (top_level_of(&toks), named)
}

fn top_level_of(toks: &[Token]) -> TopLevel {
    let kw = match toks.first().map(|t| &t.tok) {
        Some(Tok::Ident(s)) => s.as_str(),
        _ => "",
    };
    let second = toks.get(1).map(|t| &t.tok);
    let block_head = toks.get(1).is_some_and(|t| t.sp) && second != Some(&Tok::Sym("="));
    match kw {
        "table" if block_head => TopLevel::Table,
        "grid" if block_head => TopLevel::Grid,
        "unit" | "rate" if matches!(second, Some(Tok::Ident(_))) => TopLevel::UnitOrRate,
        "import" if matches!(second, Some(Tok::Str(_))) => TopLevel::Other,
        _ => TopLevel::Expression,
    }
}

/// An indented line starting with `=` (not `==`): never a continuation.
fn stray_equals(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with('=') && !t.starts_with("==")
}

/// A column-0 line that starts a declaration or a section (§4.5): `name =`
/// (not `==`), `table`/`grid`/`fn`/`unit`/`rate` followed by a name,
/// `import` followed by a path, or a `##` heading.
fn starts_declaration(line: &str) -> bool {
    if line.starts_with("##") {
        return true;
    }
    let mut lx = crate::lexer::Lexer::new(line);
    let (Some(Ok(first)), Some(Ok(second))) = (lx.next(), lx.next()) else {
        return false;
    };
    match (&first.tok, &second.tok) {
        (Tok::Ident(_), Tok::Sym("=")) => true,
        (Tok::Ident(kw), Tok::Ident(_)) => {
            matches!(
                kw.as_str(),
                "table" | "grid" | "fn" | "unit" | "rate" | "import"
            )
        }
        (Tok::Ident(kw), Tok::Str(_)) => kw == "import",
        _ => false,
    }
}

/// A version line (§4.1): `Some(Ok(version))` for `# vinex N.N` (trailing
/// spaces allowed), `Some(Err(()))` for `# vinex` followed by other text
/// starting with a digit, `None` for anything else. `exact`: only `# vinex `
/// with one space counts (a later line of the leading comment block).
fn version_line(line: &str, exact: bool) -> Option<Result<&str, ()>> {
    let rest = if exact {
        line.strip_prefix("# vinex ")?
    } else {
        let rest = line.strip_prefix('#')?.trim_start().strip_prefix("vinex")?;
        rest.strip_prefix(char::is_whitespace)?.trim_start()
    };
    let v = rest.trim_end();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if v.split_once('.')
        .is_some_and(|(a, b)| digits(a) && digits(b))
    {
        Some(Ok(v))
    } else if !exact && v.starts_with(|c: char| c.is_ascii_digit()) {
        Some(Err(()))
    } else {
        None
    }
}

/// Why a `unit` or `rate` declaration failed; `retry` when it may succeed
/// once other declarations are known.
struct DeclError {
    code: &'static str,
    msg: String,
    hint: Option<String>,
    retry: bool,
    /// Byte span in the declaration's first line, when not the whole line.
    at: Option<(usize, usize)>,
}

impl DeclError {
    fn new(code: &'static str, msg: String) -> DeclError {
        DeclError {
            code,
            msg,
            hint: None,
            retry: false,
            at: None,
        }
    }

    fn at(self, span: (usize, usize)) -> DeclError {
        DeclError {
            at: Some(span),
            ..self
        }
    }

    fn parse(msg: String, hint: Option<String>) -> DeclError {
        DeclError {
            hint,
            ..DeclError::new("parse", msg)
        }
    }
}

fn diag_from(e: &ParseError, src: &Source, name: Option<&str>) -> Diag {
    let (line, col) = src.loc(e.span.0);
    Diag {
        sev: Sev::Error,
        code: e.code.into(),
        msg: e.msg.clone(),
        hint: e.hint.clone(),
        line,
        col,
        len: (e.span.1.saturating_sub(e.span.0)).max(1),
        name: name.map(|s| s.to_string()),
    }
}

/// The name a `table` or `grid` line declares: the word as written, or its
/// NFKC form when it is a name (§4.3). The line has lexed, so the word holds
/// no character refused in code.
fn normalised(word: &str) -> String {
    ident(word).map_or_else(|_| word.to_string(), |n| n.into_owned())
}

/// Where the annotation starts in a line's comment `c` (§11.1): at its
/// start when the comment starts with `# =>`, otherwise at the last `# =>`
/// preceded by two spaces or a tab.
fn annot_marker(c: &str) -> Option<usize> {
    if c.starts_with("# =>") {
        return Some(0);
    }
    marker_candidates(c).last()
}

/// Every `# =>` in comment `c` that the marker rule could pick (SPEC §11.1).
fn marker_candidates(c: &str) -> impl Iterator<Item = usize> + '_ {
    c.match_indices("# =>")
        .map(|(k, _)| k)
        .filter(|&k| k == 0 || c[..k].ends_with("  ") || c[..k].ends_with('\t'))
}

/// Where removing an annotation from `text` starts: the first `# =>` that
/// could be an annotation, so nothing left behind becomes one.
pub fn annot_cut(text: &str) -> Option<usize> {
    let (code, comment) = split_comment(text);
    marker_candidates(comment?).next().map(|k| code.len() + k)
}

fn annot_for(text: &str, line: usize) -> Annot {
    let (code, comment) = split_comment(text);
    let code_end = code.trim_end().len();
    match comment {
        Some(c) => {
            let base = code.len();
            match annot_marker(c) {
                Some(k) => Annot {
                    line,
                    at: Some(base + k),
                    existing: Some(c[k + 4..].trim().to_string()),
                    code_end,
                },
                None => Annot {
                    line,
                    at: None,
                    existing: None,
                    code_end: text.trim_end().len(),
                },
            }
        }
        None => Annot {
            line,
            at: None,
            existing: None,
            code_end,
        },
    }
}

/// Removes `,` thousands grouping from a leading number (`4,276 USD`).
pub fn strip_grouping(s: &str) -> String {
    let neg = s.starts_with('-');
    let body = if neg { &s[1..] } else { s };
    let num_end = body
        .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
        .unwrap_or(body.len());
    let num = &body[..num_end];
    if !num.contains(',') {
        return s.to_string();
    }
    let (int_part, frac) = num.split_once('.').unwrap_or((num, ""));
    let groups: Vec<&str> = int_part.split(',').collect();
    let ok = !frac.contains(',')
        && !groups[0].is_empty()
        && groups[0].len() <= 3
        && !groups[0].starts_with('0')
        && groups[1..]
            .iter()
            .all(|g| g.len() == 3 && g.chars().all(|c| c.is_ascii_digit()));
    if !ok {
        return s.to_string();
    }
    format!(
        "{}{}{}",
        if neg { "-" } else { "" },
        num.replace(',', ""),
        &body[num_end..]
    )
}

/// Parses a data cell or CLI value: number, quantity, percent, date, bool,
/// quoted text. `None` means the text is bare text. A number beyond the
/// literal limits (§4.4) is a `limit` error.
pub fn parse_data_literal(s: &str, reg: &Registry) -> Option<Value> {
    data_literal(s, reg).0
}

/// [`parse_data_literal`], with the calendar and fixed units the literal's
/// unit converts between (`20 days/month`), if it does (§8.3).
pub fn data_literal(s: &str, reg: &Registry) -> (Option<Value>, Option<(String, String)>) {
    let s = strip_grouping(s.trim());
    // A literal, never an expression: `(500)` is text (§9.3).
    if !s.starts_with('"') && s.contains('(') {
        return (None, None);
    }
    // Plain digits, the commonest cell, read without the expression parser.
    let plain = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let simple = match s.split_once('.') {
        Some((a, b)) => plain(a) && plain(b),
        None => plain(&s),
    };
    if simple {
        if let Ok(v) = crate::num::parse_decimal(&s) {
            return (Some(Value::num(v)), None);
        }
    }
    match parse_expression(&s, reg) {
        Ok(e) if e.is_literal() => (Some(literal_value(&e)), e.literal_convention().cloned()),
        Ok(_) => (None, None),
        Err(e) if e.code == "limit" => {
            // Only a literal but for the number's size is an error; other
            // text that happens to contain a huge number stays text.
            let probe = format!("{}1{}", &s[..e.span.0], &s[e.span.1..]);
            let literal = parse_expression(&probe, reg).is_ok_and(|p| p.is_literal());
            (literal.then(|| Value::err("limit", e.msg)), None)
        }
        Err(_) => (None, None),
    }
}

/// [`data_literal`] of a cell, where in Excel mode `TRUE` and `FALSE`, in
/// any case, are booleans (§9.3).
fn excel_literal(
    t: &str,
    reg: &Registry,
    excel: bool,
) -> (Option<Value>, Option<(String, String)>) {
    match crate::eval::excel_bool(t).filter(|_| excel) {
        Some(b) => (Some(Value::Bool(b)), None),
        None => data_literal(t, reg),
    }
}

pub fn literal_value(e: &Expr) -> Value {
    literal_at(e, e.root())
}

fn literal_at(e: &Expr, id: NodeId) -> Value {
    match &e[id] {
        Node::Num(k, _) => Value::Num(e.num(*k).clone()),
        Node::Neg(inner, _) => match &e[*inner] {
            Node::Num(..) => match literal_at(e, *inner) {
                Value::Num(n) => {
                    let mut n = std::rc::Rc::unwrap_or_clone(n);
                    n.v = -n.v;
                    Value::from(n)
                }
                v => v,
            },
            _ => Value::Blank,
        },
        Node::Str(s, _) => Value::Text((**s).clone()),
        Node::Bool(b, _) => Value::Bool(*b),
        Node::Date(d, _) => Value::Date(*d),
        _ => Value::Blank,
    }
}

/// A data cell that isn't a formula, as the file reader reads its trimmed
/// text `t` in column `col` (§9.3) of a table, `excel` or not.
pub fn literal_cell(t: &str, col: &Column, reg: &Registry, excel: bool) -> CellContent {
    if t.is_empty() {
        return CellContent::Blank;
    }
    // A text column holds its cells as written; a quoted one as text is
    // quoted (§9.3).
    let text_col = matches!(&col.spec, Some(ColSpec::Type(k)) if k == "text");
    let (literal, pair) = excel_literal(t, reg, excel);
    let v = match literal {
        Some(v) if !text_col || matches!(v, Value::Text(_)) => {
            // Its unit converts between calendar and fixed time: noted
            // for the `convention` warning (§8.3).
            if let Some(pair) = pair {
                reg.note(pair);
            }
            v
        }
        _ => {
            let quoted = t.len() >= 2 && t.starts_with('"') && t.ends_with('"');
            // A quoted cell uses the escapes of §4.4: a bad one is an error.
            if quoted {
                if let Some(Err(e)) = crate::lexer::Lexer::new(t).next() {
                    if e.msg.starts_with("unknown escape") || e.msg.starts_with("invalid escape") {
                        let v = match e.hint {
                            Some(h) => Value::err_hint("parse", e.msg, h),
                            None => Value::err("parse", e.msg),
                        };
                        return CellContent::Lit(v);
                    }
                }
            }
            let text = if quoted {
                t[1..t.len() - 1].to_string()
            } else {
                t.replace("\\|", "|")
            };
            bare_text(text)
        }
    };
    let v = apply_spec(v, &col.spec, reg, &col.name, written_bare(t));
    CellContent::Lit(match v {
        // An accounting negative, `(500)`, where a number would do: a
        // column with a unit, or `number`.
        Value::Error(mut e) if e.code == "type" && e.hint.is_none() && takes_numbers(&col.spec) => {
            let inner = t.strip_prefix('(').and_then(|x| x.strip_suffix(')'));
            if let Some(n) = inner.filter(|x| written_bare(x) && !x.trim().starts_with('-')) {
                std::rc::Rc::make_mut(&mut e).hint =
                    Some(format!("for a negative number write -{}", n.trim()));
            }
            Value::Error(e)
        }
        v => v,
    })
}

/// Whether a column with `spec` holds numbers: it has a unit, or is
/// `number`.
fn takes_numbers(spec: &Option<ColSpec>) -> bool {
    match spec {
        Some(ColSpec::Unit(..)) => true,
        Some(ColSpec::Type(k)) => k == "number",
        None => false,
    }
}

/// Whether a data cell's text is a number with no unit or `%` (`5`,
/// `-1,000.5`): only such a number takes its column's unit (§9.2).
fn written_bare(t: &str) -> bool {
    let s = strip_grouping(t.trim());
    match lex(&s).as_deref() {
        Ok([n]) => matches!(n.tok, Tok::Num(_)),
        Ok([m, n]) => m.tok == Tok::Sym("-") && matches!(n.tok, Tok::Num(_)),
        _ => false,
    }
}

/// A data cell's text, or a `limit` error when it is longer than
/// [`crate::value::MAX_TEXT`] characters.
fn bare_text(text: String) -> Value {
    if crate::value::too_long(&[&text]) {
        crate::value::text_limit_error()
    } else {
        Value::Text(text)
    }
}

/// Positions of unescaped `|` in a table row.
fn pipes(text: &str) -> Vec<usize> {
    let b = text.as_bytes();
    (0..b.len())
        .filter(|&i| b[i] == b'|' && (i == 0 || b[i - 1] != b'\\'))
        .collect()
}

/// A data row's unescaped pipes before its row comment, and where the
/// comment starts (§9.1): an unquoted `#` that is the first non-space
/// character after a pipe starts it when a space, a tab or the end of the
/// line follows, or when no `|` follows it on the line.
pub(crate) fn row_pipes(text: &str) -> (Vec<usize>, Option<usize>) {
    let all = pipes(text);
    let b = text.as_bytes();
    for (k, &p) in all.iter().enumerate() {
        let lead = text[p + 1..].len() - text[p + 1..].trim_start_matches([' ', '\t']).len();
        let h = p + 1 + lead;
        if b.get(h) != Some(&b'#') {
            continue;
        }
        let spaced = matches!(b.get(h + 1), None | Some(b' ' | b'\t'));
        if spaced || k + 1 == all.len() {
            return (all[..=k].to_vec(), Some(h));
        }
    }
    (all, None)
}

/// A header or separator row's cells (byte ranges), before its row
/// comment: between pipes, and after the last one when the row omits its
/// closing pipe (§9.1).
pub(crate) fn row_cells(text: &str) -> Vec<(usize, usize)> {
    let (p, comment) = row_pipes(text);
    let end = comment.unwrap_or(text.len());
    let mut cells: Vec<(usize, usize)> = p.windows(2).map(|w| (w[0] + 1, w[1])).collect();
    if let Some(&last) = p.last() {
        if last < end && !text[last + 1..end].trim().is_empty() {
            cells.push((last + 1, end));
        }
    }
    cells
}

fn is_sep_cell(s: &str) -> bool {
    let t = s.trim();
    let core = t.trim_start_matches(':').trim_end_matches(':');
    !core.is_empty() && core.chars().all(|c| c == '-')
}

/// A separator row's cells (§9.1), each with how it aligns its column and
/// how many dashes and colons it has; `None` if the row isn't one.
fn separator(text: &str) -> Option<Vec<(Align, usize)>> {
    let segs: Vec<&str> = row_cells(text)
        .into_iter()
        .map(|(a, b)| text[a..b].trim())
        .collect();
    if segs.is_empty() || !segs.iter().all(|c| is_sep_cell(c)) {
        return None;
    }
    let kind = |s: &str| match (s.starts_with(':'), s.ends_with(':')) {
        (true, true) => Align::Center,
        (false, true) => Align::Right,
        (true, false) => Align::Left,
        (false, false) => Align::Plain,
    };
    Some(segs.iter().map(|s| (kind(s), s.len())).collect())
}

/// Applies a column's type or unit to a literal data cell (§9.2). A `bare`
/// number (written with no unit or `%`) takes the column's unit; one written
/// with a unit is converted into it later, never scaled again.
pub fn apply_spec(
    v: Value,
    spec: &Option<ColSpec>,
    reg: &Registry,
    col: &str,
    bare: bool,
) -> Value {
    let Some(spec) = spec else { return v };
    match (spec, v) {
        (_, Value::Blank) => Value::Blank,
        (_, e @ Value::Error(_)) => e,
        (ColSpec::Unit(u, hint), Value::Num(n)) => {
            if bare && n.unit.is_none() && !n.hint.is_some() {
                let mut n = std::rc::Rc::unwrap_or_clone(n);
                if hint.is_some() {
                    n.v = mul_reduced(&n.v, &R::new(1.into(), hint.scale().into()));
                    n.hint = *hint;
                }
                n.unit = u.clone();
                // The column's `%` or unit scales the number: check it again (§4.4).
                let (v, unit) = match reg
                    .normalize(n.v.clone(), n.unit.clone())
                    .and_then(|(v, unit, _)| check_range(&v).map(|()| (v, unit)))
                {
                    Ok(x) => x,
                    Err(e) => return Value::err("limit", e.message()),
                };
                n.v = v;
                n.unit = unit;
                Value::from(n)
            } else {
                // Into the column's unit as a bare number would be held:
                // its scale units (`dozen`, `bp`) folded into the value.
                let target = reg
                    .normalize(R::from_integer(1.into()), u.clone())
                    .map_or_else(|_| u.clone(), |(_, t, _)| t);
                // A `%/month` column takes `4%` as `4%/month`.
                let per_period = hint.is_some() && n.hint.is_some() && n.unit.is_none();
                if per_period || reg.dims(&n.unit) == reg.dims(&target) {
                    let mut n = std::rc::Rc::unwrap_or_clone(n);
                    if per_period {
                        n.unit = target.clone();
                    }
                    match crate::ops::convert(&n, &target, *hint, reg) {
                        Ok(n) => Value::from(n),
                        Err(e) => e,
                    }
                } else {
                    let found = match (n.unit.is_none(), n.hint) {
                        (true, Hint::None) => "a plain number".to_string(),
                        (true, _) => "a percent".to_string(),
                        (false, h) => unit_shown(&n.unit, h, reg),
                    };
                    let holds = unit_shown(u, *hint, reg);
                    Value::err(
                        "type",
                        format!("column `{col}` holds {holds} values, found {found}"),
                    )
                }
            }
        }
        (ColSpec::Unit(u, hint), v) => Value::err(
            "type",
            format!(
                "column `{col}` holds {} values, found {}",
                unit_shown(u, *hint, reg),
                v.type_name()
            ),
        ),
        (ColSpec::Type(t), v) => {
            let ok = match t.as_str() {
                "number" => matches!(v, Value::Num(_)),
                "text" => matches!(v, Value::Text(_)),
                "date" => matches!(v, Value::Date(_)),
                "bool" => matches!(v, Value::Bool(_)),
                _ => true,
            };
            if ok {
                v
            } else if let Some(why) = bad_date(t, &v) {
                Value::err("type", why)
            } else {
                Value::err(
                    "type",
                    format!("column `{col}` holds {t} values, found {}", v.type_name()),
                )
            }
        }
    }
}

/// A column's or a number's unit as written: `USD`, `%`, `%/month`.
fn unit_shown(u: &Unit, hint: Hint, reg: &Registry) -> String {
    if !hint.is_some() {
        return reg.display(u);
    }
    let s = hint.symbol();
    match reg.display_per(u) {
        Some(per) => format!("{s}{per}"),
        None if u.is_none() => s.into(),
        None => format!("{s} {}", reg.display(u)),
    }
}

/// Why a `date` column's text cell, written as a date token, isn't a date
/// (the lexer's message, §4.4).
fn bad_date(column_type: &str, v: &Value) -> Option<String> {
    let Value::Text(s) = v else { return None };
    if column_type != "date" {
        return None;
    }
    let s = s.trim();
    match lex(s) {
        Err(e) if e.pos == 0 && e.end == s.len() && e.hint.is_some() => Some(e.msg),
        _ => None,
    }
}

struct Builder<'a> {
    lines: &'a [SrcLine],
    doc: Doc,
    /// The first line declaring each unit, and each rate's pair.
    /// and the value as written.
    decl_lines: HashMap<(String, String), (usize, String)>,
    /// The names of the file's value declarations, for hints.
    value_names: HashSet<String>,
    /// Each rate declaration's index in `doc.rates`, by line.
    rate_at: HashMap<usize, usize>,
    /// Most rows a table may have ([`MAX_ROWS`]).
    max_rows: usize,
}

/// Most rows a declared table may have (§14.6).
pub const MAX_ROWS: usize = 10_000_000;

pub fn parse_doc(lines: &[SrcLine]) -> Doc {
    parse_doc_with_max_rows(lines, MAX_ROWS)
}

/// [`parse_doc`] allowing tables of at most `max_rows` rows (for tests).
pub(crate) fn parse_doc_with_max_rows(lines: &[SrcLine], max_rows: usize) -> Doc {
    let doc = Doc {
        reg: Registry::new(),
        sources: Vec::new(),
        values: Vec::new(),
        value_idx: HashMap::new(),
        fns: HashMap::new(),
        tables: Vec::new(),
        table_idx: HashMap::new(),
        grids: Vec::new(),
        grid_idx: HashMap::new(),
        diags: Vec::new(),
        pragma: false,
        refused: None,
        rejected_fns: HashMap::new(),
        version_lines: Default::default(),
        line_text: lines.iter().map(|l| (l.no, l.text.clone())).collect(),
        line_col: lines
            .iter()
            .filter(|l| l.col > 0)
            .map(|l| (l.no, l.col))
            .collect(),
        rates: Vec::new(),
        names: Vec::new(),
        lit_conventions: HashMap::new(),
        convention_pairs: Vec::new(),
        char_marks: RefCell::new(HashMap::new()),
        layout: Layout::default(),
    };
    let mut b = Builder {
        lines,
        doc,
        decl_lines: HashMap::new(),
        rate_at: HashMap::new(),
        value_names: HashSet::new(),
        max_rows,
    };
    if b.version() {
        return b.doc;
    }
    let refused = b.refused_characters();
    b.units_and_rates();
    b.declarations();
    b.drop_repeated(refused);
    b.doc
}

impl<'a> Builder<'a> {
    fn error(
        &mut self,
        line: usize,
        col: usize,
        len: usize,
        code: &str,
        msg: impl Into<String>,
        hint: Option<String>,
    ) {
        self.doc.diags.push(Diag {
            sev: Sev::Error,
            code: code.into(),
            msg: msg.into(),
            hint,
            line,
            col,
            len,
            name: None,
        });
    }

    fn warn(&mut self, line: usize, code: &str, msg: impl Into<String>) {
        self.doc.diags.push(Diag {
            sev: Sev::Warning,
            code: code.into(),
            msg: msg.into(),
            hint: None,
            line,
            col: 0,
            len: 1,
            name: None,
        });
    }

    fn add_source(&mut self, s: Source) -> usize {
        self.doc.sources.push(s);
        self.doc.sources.len() - 1
    }

    /// Characters that reorder, break or hide text are errors wherever they
    /// are (§4.2–§4.4): the first on each line is reported here, once, even
    /// in comments and lines nothing else reads. Returns where each was
    /// reported, by (line, column).
    fn refused_characters(&mut self) -> HashMap<(usize, usize), usize> {
        let mut at = HashMap::new();
        for (k, l) in self.lines.iter().enumerate() {
            // Reading stops once a resource limit is exceeded (§14.6).
            if k % 1024 == 0 && !crate::limits::check() {
                break;
            }
            if let Some((col, c)) = crate::text::refused_anywhere(&l.text) {
                if let Some((msg, hint)) = crate::text::refused(c, crate::text::Place::Text) {
                    at.insert((l.no, col), self.doc.diags.len());
                    self.error(l.no, col, c.len_utf8(), "parse", msg, Some(hint));
                }
            }
        }
        at
    }

    /// Drops a parse error reported again at a character
    /// [`Builder::refused_characters`] reported (the lexer refuses it too),
    /// keeping the name of the declaration it is in.
    fn drop_repeated(&mut self, refused: HashMap<(usize, usize), usize>) {
        if refused.is_empty() {
            return;
        }
        let diags = std::mem::take(&mut self.doc.diags);
        let mut kept: Vec<Diag> = Vec::with_capacity(diags.len());
        // Where each diagnostic went in `kept`, if it was kept. Only one
        // reported before is dropped: two lines given the same place must
        // not index past what is kept.
        let mut at: Vec<Option<usize>> = Vec::with_capacity(diags.len());
        for (k, d) in diags.into_iter().enumerate() {
            let first = refused
                .get(&(d.line, d.col))
                .filter(|&&f| f < k && d.code == "parse")
                .and_then(|&f| at[f]);
            match first {
                Some(i) => {
                    if kept[i].name.is_none() {
                        kept[i].name = d.name;
                    }
                    at.push(None);
                }
                None => {
                    at.push(Some(kept.len()));
                    kept.push(d);
                }
            }
        }
        self.doc.diags = kept;
    }

    /// `warning[invisible-text]` at byte `col` of line `line`, for `c`.
    fn warn_invisible(&mut self, line: usize, col: usize, c: char, name: Option<&str>) {
        let (msg, hint) = crate::text::invisible_warning(c);
        self.doc.diags.push(Diag {
            sev: Sev::Warning,
            code: "invisible-text".into(),
            msg,
            hint: Some(hint),
            line,
            col,
            len: c.len_utf8(),
            name: name.map(str::to_string),
        });
    }

    /// Warns about the first invisible character in the strings of `src`
    /// (§4.4); returns whether there was one.
    fn warn_invisible_in(&mut self, src: &Source, name: Option<&str>) -> bool {
        let Some((off, c)) = crate::text::invisible_in_strings(&src.text) else {
            return false;
        };
        let (line, col) = src.loc(off);
        self.warn_invisible(line, col, c, name);
        true
    }

    /// The version line of each block (§4.1): the first non-blank line, or
    /// another line of the leading comment block written exactly
    /// `# vinex N.N`. Returns whether the file is refused: another version,
    /// or a malformed version line.
    fn version(&mut self) -> bool {
        let mut k = 0;
        while k < self.lines.len() {
            let block = self.lines[k].block;
            let mut first = true;
            let mut leading = true;
            let mut has_version = false;
            while k < self.lines.len() && self.lines[k].block == block {
                let l = &self.lines[k];
                k += 1;
                let t = l.text.trim_end();
                if !leading || t.trim().is_empty() {
                    continue;
                }
                if !t.starts_with('#') || t.starts_with("##") {
                    leading = false;
                    continue;
                }
                let is_first = std::mem::replace(&mut first, false);
                let (msg, hint) = match version_line(t, !is_first) {
                    None => continue,
                    Some(Ok("0.1")) => {
                        self.doc.version_lines.insert(l.no);
                        let again = std::mem::replace(&mut has_version, true);
                        if block == self.lines[0].block && is_first {
                            self.doc.pragma = true;
                        } else if !is_first {
                            self.doc.pragma = true;
                            let (msg, hint) = if again {
                                ("a second version line", "delete it")
                            } else {
                                (
                                    "the version line must come first",
                                    "move `# vinex 0.1` to the first line",
                                )
                            };
                            self.doc.diags.push(Diag {
                                sev: Sev::Warning,
                                code: "pragma".into(),
                                msg: msg.into(),
                                hint: Some(hint.into()),
                                line: l.no,
                                col: 0,
                                len: t.len(),
                                name: None,
                            });
                        }
                        continue;
                    }
                    Some(Ok(v)) => {
                        // A Markdown block's lines are offset by its fence.
                        let markdown =
                            (self.lines.iter().enumerate()).any(|(k, l)| l.no != k || l.block != 0);
                        let what = if markdown { "block" } else { "file" };
                        (
                            format!("this {what} is written for vinex {v}; this vinex reads 0.1"),
                            None,
                        )
                    }
                    Some(Err(())) => (
                        "malformed version line: write `# vinex 0.1`".to_string(),
                        Some("put other text on a comment line of its own".to_string()),
                    ),
                };
                let src = self.add_source(Source::single(t, l.no, 0));
                let span = (0, t.len());
                let e = ParseError {
                    code: "parse",
                    msg,
                    hint,
                    span,
                };
                self.doc.diags = vec![diag_from(&e, &self.doc.sources[src], None)];
                self.doc.refused = Some(crate::eval::parse_error_value(&e, src));
                return true;
            }
        }
        false
    }

    /// `unit` and `rate` lines are read first so that every expression in the
    /// file can use them, whatever their position.
    fn units_and_rates(&mut self) {
        let mut pending: Vec<(usize, String)> = Vec::new();
        // One forward pass over the top-level declarations, skipping the
        // lines each one takes, as `declarations` reads them.
        let mut i = 0;
        while i < self.lines.len() {
            let l = &self.lines[i];
            let t = split_comment(&l.text).0.trim_end();
            if t.trim().is_empty() || t.starts_with(char::is_whitespace) || t.starts_with('|') {
                i += 1;
                continue;
            }
            let (kind, named) = top_level_named(t);
            i = match kind {
                TopLevel::UnitOrRate => {
                    let idx = self.continuation(i);
                    let text = self.source_of(&idx).text;
                    pending.push((l.no, text.trim_end().to_string()));
                    idx.last().unwrap() + 1
                }
                TopLevel::Expression => {
                    if let Some(name) = named {
                        self.value_names.insert(name);
                    }
                    self.continuation(i).last().unwrap() + 1
                }
                TopLevel::Table => self.block_end(i, |x| x.trim_start().starts_with('|')),
                TopLevel::Grid => self.block_end(i, |x| {
                    x.trim().is_empty() || x.starts_with(char::is_whitespace)
                }),
                TopLevel::Other => i + 1,
            };
        }
        // A unit declared again is compared with the first declaration in
        // file order, once every first one is known (§6.3).
        let mut seen = std::collections::HashSet::new();
        let (mut pending, again): (Vec<_>, Vec<_>) = pending.into_iter().partition(|(_, text)| {
            let toks = lex_head(text).unwrap_or_default();
            match (toks.first().map(|t| &t.tok), toks.get(1).map(|t| &t.tok)) {
                (Some(Tok::Ident(kw)), Some(Tok::Ident(name))) if kw == "unit" => {
                    seen.insert(name.clone())
                }
                _ => true,
            }
        });
        // Bare units first, then derived units and rates, retrying until
        // nothing changes so declarations may reference each other.
        let mut progress = true;
        let mut errors: HashMap<usize, DeclError> = HashMap::new();
        while progress && !pending.is_empty() {
            progress = false;
            let mut rest = Vec::new();
            for (no, text) in pending {
                match self.unit_or_rate(no, &text) {
                    Ok(()) => progress = true,
                    Err(e) if e.retry => {
                        errors.insert(no, e);
                        rest.push((no, text));
                    }
                    Err(e) => self.decl_error(no, &text, e),
                }
            }
            pending = rest;
        }
        for (no, text) in pending {
            let e = errors
                .remove(&no)
                .unwrap_or_else(|| DeclError::parse("invalid declaration".into(), None));
            self.decl_error(no, &text, e);
        }
        for (no, text) in again {
            if let Err(e) = self.unit_or_rate(no, &text) {
                self.decl_error(no, &text, e);
            }
        }
        self.rate_conflicts();
    }

    /// One `rate-conflict` per component whose rates disagree around a
    /// loop (§8.5), at the last rate on a loop in file order; conversions
    /// in the component are errors located there.
    fn rate_conflicts(&mut self) {
        for c in self.doc.reg.rate_conflicts() {
            let on_loop: HashSet<(&str, &str)> = c
                .rates
                .iter()
                .map(|(f, t)| (f.as_str(), t.as_str()))
                .collect();
            let mut decls: Vec<&RateDecl> = self
                .doc
                .rates
                .iter()
                .filter(|r| r.accepted && on_loop.contains(&(r.from.as_str(), r.to.as_str())))
                .collect();
            decls.sort_by_key(|r| r.line);
            // An identical duplicate is the same rate: each pair once, at
            // its first declaration.
            let mut seen = HashSet::new();
            decls.retain(|r| seen.insert((r.from.as_str(), r.to.as_str())));
            let Some(last) = decls.last() else { continue };
            const SHOWN: usize = 20;
            let mut listed: Vec<String> = decls
                .iter()
                .take(SHOWN)
                .map(|r| format!("{} → {} (line {})", r.from, r.to, r.line + 1))
                .collect();
            if decls.len() > SHOWN {
                let more = crate::num::group_thousands(&(decls.len() - SHOWN).to_string());
                listed.push(format!("and {more} more"));
            }
            let msg = format!("rates disagree around a loop: {}", listed.join(", "));
            let (line, at, len) = (last.line, last.at, last.from.len());
            let src = self.add_source(Source::single(&last.from.clone(), line, at));
            self.doc.reg.locate_conflict(&c.currencies, (src, (0, len)));
            self.error(
                line,
                at,
                len,
                "rate-conflict",
                msg,
                Some(crate::units::CONFLICT_HINT.into()),
            );
        }
    }

    /// The line after the block starting at line `i`: the lines after it
    /// that `inside` accepts, in the same Markdown block.
    fn block_end(&self, i: usize, inside: impl Fn(&str) -> bool) -> usize {
        let block = self.lines[i].block;
        let mut j = i + 1;
        while j < self.lines.len() && self.lines[j].block == block && inside(&self.lines[j].text) {
            j += 1;
        }
        j
    }

    fn decl_error(&mut self, no: usize, text: &str, e: DeclError) {
        let (col, len) = e.at.map_or((0, first_line_len(text)), |(a, b)| (a, b - a));
        self.error(no, col, len, e.code, e.msg, e.hint);
    }

    fn unit_or_rate(&mut self, no: usize, text: &str) -> Result<(), DeclError> {
        let toks = lex_head(text).map_err(|e| DeclError::parse(e.msg, e.hint))?;
        let kw = match &toks[0].tok {
            Tok::Ident(s) => s.clone(),
            _ => unreachable!(),
        };
        let name = match &toks[1].tok {
            Tok::Ident(s) => s.clone(),
            _ => {
                return Err(DeclError::parse(
                    format!("expected a name after `{kw}`"),
                    None,
                ))
            }
        };
        // `unit person (people)`: the plural, then the `=` if any.
        let mut eq = 2;
        let mut plural = None;
        if kw == "unit" && toks.get(2).map(|t| &t.tok) == Some(&Tok::Sym("(")) {
            match (toks.get(3).map(|t| &t.tok), toks.get(4).map(|t| &t.tok)) {
                (Some(Tok::Ident(p)), Some(Tok::Sym(")"))) => plural = Some(p.clone()),
                _ => {
                    let at = toks
                        .get(3)
                        .map_or((toks[2].start, toks[2].end), |t| (t.start, t.end));
                    return Err(DeclError::parse(
                        format!("expected the plural of `{name}` in parentheses, e.g. `unit {name} ({name}s)`"),
                        None,
                    )
                    .at(at));
                }
            }
            eq = 5;
        }
        let value = if toks.len() > eq {
            if toks[eq].tok != Tok::Sym("=") {
                return Err(DeclError::parse(
                    format!("expected `=` after `{kw} {name}`"),
                    None,
                ));
            }
            let e = parse_from(text, toks[eq].end, &self.doc.reg).map_err(|e| DeclError {
                code: e.code,
                msg: e.msg,
                hint: e.hint,
                retry: true,
                at: None,
            })?;
            let num = |id: NodeId| match &e[id] {
                Node::Num(k, _) => Some((e.num(*k).v.clone(), e.num(*k).unit.clone())),
                _ => None,
            };
            match e.root_node() {
                Node::Num(..) => num(e.root()),
                // `-2 m`: parsed so that the sign can be refused (§6.3).
                Node::Neg(inner, _) if num(*inner).is_some() => num(*inner).map(|(v, u)| (-v, u)),
                _ => {
                    return Err(DeclError::parse(
                        "expected a number with an optional unit".into(),
                        None,
                    ))
                }
            }
        } else {
            None
        };
        // A differing duplicate is reported at its name, naming the first.
        let key = match (&value, kw.as_str()) {
            (Some((_, u)), "rate") => format!("{name} {u:?}"),
            _ => name.clone(),
        };
        let first = self.decl_lines.get(&(kw.clone(), key.clone())).cloned();
        // The value as written (`1.0800001 USD`), for the next one's message.
        let written = toks.get(2).map_or("", |t| text[t.end..].trim()).to_string();
        let duplicate = |(code, msg): (&'static str, String)| {
            let mut e = DeclError::new(code, msg);
            if code == "duplicate-name" {
                if let Some((line, was)) = &first {
                    e.hint = Some(format!("first declared on line {}", line + 1));
                    if kw == "rate" {
                        e.msg = format!("rate {name} is already declared as {was}");
                    }
                }
                e.at = Some((toks[1].start, toks[1].end));
            }
            e
        };
        if kw == "unit" {
            // Unit names and plurals may not be keywords (§4.3).
            let keyword =
                |n: &str| crate::units::KEYWORDS.contains(&n) || DECL_KEYWORDS.contains(&n);
            for (n, k) in std::iter::once((&name, 1)).chain(plural.iter().map(|p| (p, 3))) {
                if keyword(n) {
                    return Err(DeclError::parse(
                        format!("`{n}` is a keyword and cannot be a unit name"),
                        None,
                    )
                    .at((toks[k].start, toks[k].end)));
                }
            }
            self.doc
                .reg
                .define(&name, value, plural.as_deref())
                .map_err(duplicate)?;
            self.decl_lines.entry((kw, key)).or_insert((no, written));
            self.site(&name, NameKind::Unit, no, toks[1].start, toks[1].end);
            Ok(())
        } else {
            if !self.doc.reg.is_currency(&name) {
                return Err(DeclError::parse(
                    format!("`{name}` is not an ISO 4217 currency code"),
                    self.doc.reg.withdrawn(&name).or_else(|| {
                        // A code in the wrong case (`eur`).
                        let upper = name.to_uppercase();
                        (upper != name && self.doc.reg.is_currency(&upper))
                            .then(|| format!("did you mean `{upper}`?"))
                    }),
                ));
            }
            let Some((v, unit)) = value else {
                return Err(DeclError::parse("expected `rate XXX = n YYY`".into(), None));
            };
            let target = match unit.0.as_slice() {
                [(c, 1)] if self.doc.reg.is_currency(c) => c.clone(),
                _ => {
                    return Err(DeclError::parse(
                        "a rate must be an amount in another currency, e.g. `1.08 USD`".into(),
                        None,
                    ))
                }
            };
            if let std::collections::hash_map::Entry::Vacant(e) = self.rate_at.entry(no) {
                e.insert(self.doc.rates.len());
                self.doc.rates.push(RateDecl {
                    from: name.clone(),
                    to: target.clone(),
                    line: no,
                    end: first_line_len(text),
                    at: toks[1].start,
                    accepted: false,
                });
            }
            if target == name {
                let other = if name == "USD" { "EUR" } else { "USD" };
                return Err(DeclError::parse(
                    format!("a rate converts one currency to another, e.g. `rate {name} = 1.27 {other}`"),
                    None,
                ));
            }
            // The rate declared the other way, if it is.
            let reverse = format!("{target} {:?}", Unit::single(&name));
            let reverse = self.decl_lines.get(&("rate".to_string(), reverse)).cloned();
            self.doc
                .reg
                .add_rate(&name, v, &target)
                .map_err(|e| match &reverse {
                    // Quoted as written (`150.4 JPY`, not rounded to yen).
                    Some((line, was)) if e.0 == "duplicate-name" => DeclError {
                        hint: Some(format!(
                            "first declared on line {}; one rate converts both ways",
                            line + 1
                        )),
                        at: Some((toks[1].start, toks[1].end)),
                        ..DeclError::new(
                            e.0,
                            format!(
                                "the rate between {name} and {target} is already declared as rate {target} = {was}"
                            ),
                        )
                    },
                    _ => duplicate(e),
                })?;
            self.doc.rates[self.rate_at[&no]].accepted = true;
            self.decl_lines.entry((kw, key)).or_insert((no, written));
            Ok(())
        }
    }

    /// Records that `name` is declared at bytes `start..end` of line `line`.
    fn site(&mut self, name: &str, kind: NameKind, line: usize, start: usize, end: usize) {
        self.doc.names.push(NameSite {
            name: name.to_string(),
            kind,
            line,
            col: start,
            len: end - start,
        });
    }

    fn claim_name(&mut self, name: &str, line: usize) -> bool {
        let taken = self.doc.value_idx.contains_key(name)
            || self.doc.table_idx.contains_key(name)
            || self.doc.grid_idx.contains_key(name)
            || self.doc.fns.contains_key(name);
        if taken {
            self.error(
                line,
                0,
                name.len(),
                "duplicate-name",
                format!("`{}` is already defined", crate::text::brief(name)),
                None,
            );
            return false;
        }
        if is_reserved(name) {
            self.error(
                line,
                0,
                name.len(),
                "parse",
                format!("`{name}` is a reserved word"),
                None,
            );
            return false;
        }
        true
    }

    fn declarations(&mut self) {
        let n = self.lines.len();
        let mut i = 0;
        let mut desc: Vec<String> = Vec::new();
        let mut section: Option<String> = None;
        while i < n {
            // Reading stops once a resource limit is exceeded (§14.6).
            if !crate::limits::check() {
                return;
            }
            let text = self.lines[i].text.clone();
            let no = self.lines[i].no;
            let trimmed = text.trim();
            if trimmed.is_empty() {
                desc.clear();
                i += 1;
                continue;
            }
            // An indented comment line is a comment, like one at column 0
            // (not a description).
            if text.starts_with(char::is_whitespace) && trimmed.starts_with('#') {
                desc.clear();
                i += 1;
                continue;
            }
            if text.starts_with(char::is_whitespace) {
                self.error(
                    no,
                    0,
                    1,
                    "parse",
                    "unexpected indentation",
                    Some("declarations start at column 0; indent only continuation lines".into()),
                );
                i += 1;
                continue;
            }
            if trimmed.starts_with("##") {
                section = Some(trimmed.trim_start_matches('#').trim().to_string());
                desc.clear();
                i += 1;
                continue;
            }
            if trimmed.starts_with('#') {
                if !trimmed.starts_with("# =>") && !self.doc.version_lines.contains(&no) {
                    desc.push(trimmed.trim_start_matches('#').trim().to_string());
                }
                i += 1;
                continue;
            }
            if trimmed.starts_with('|') {
                self.error(
                    no,
                    0,
                    1,
                    "parse",
                    "table row without a `table name` line",
                    None,
                );
                i += 1;
                continue;
            }
            let (code, _) = split_comment(&text);
            let toks = lex_head(code).unwrap_or_default();
            let kw = match toks.first().map(|t| &t.tok) {
                Some(Tok::Ident(s)) => s.as_str(),
                _ => "",
            };
            let second = toks.get(1).map(|t| t.tok.clone());
            let second_is_ident = matches!(second, Some(Tok::Ident(_)));
            let d = std::mem::take(&mut desc);
            // `table name`, `grid name`: a word after a space, whatever it is
            // (a name that isn't one is an error at it), but not `=`. The
            // same reading as `units_and_rates`.
            let what = top_level_of(&toks);
            i = match kw {
                "table" if what == TopLevel::Table => self.table(i, d, section.clone()),
                "grid" if what == TopLevel::Grid => self.grid(i),
                "fn" if second_is_ident => {
                    let before = self.doc.diags.len();
                    let next = self.function(i);
                    if let Some(Tok::Ident(name)) = &second {
                        self.reject_fn(name, before);
                    }
                    next
                }
                _ if what == TopLevel::UnitOrRate => self.continuation(i).last().unwrap() + 1,
                "import" if matches!(second, Some(Tok::Str(_))) => {
                    self.error(
                        no,
                        0,
                        code.trim_end().len(),
                        "import",
                        "imports are not supported by this prototype yet",
                        None,
                    );
                    i + 1
                }
                _ => self.value(i, d, section.clone()),
            };
        }
    }

    /// Lines of a value, `fn`, `unit` or `rate` declaration (§4.5): the
    /// first line, then each line that is blank, indented, or at column 0
    /// while a `(` or `[` is open — up to a line that starts a declaration
    /// or a `##` heading. Trailing blank and comment lines aren't part of it.
    fn continuation(&self, i: usize) -> Vec<usize> {
        let mut idx = vec![i];
        let mut depth = bracket_depth(split_comment(&self.lines[i].text).0);
        let mut j = i + 1;
        // A Markdown block is a syntactic unit: nothing continues past it.
        while j < self.lines.len() && self.lines[j].block == self.lines[i].block {
            let t = &self.lines[j].text;
            let blank = t.trim().is_empty();
            let indented = !blank && t.starts_with(char::is_whitespace);
            // An indented declaration (or `= …`) is one indented by mistake:
            // it ends this one, and is "unexpected indentation" itself.
            if !(blank || indented || depth > 0)
                || (!blank && !indented && starts_declaration(t))
                || (indented && (starts_declaration(t.trim_start()) || stray_equals(t)))
            {
                break;
            }
            idx.push(j);
            depth += bracket_depth(split_comment(t).0);
            j += 1;
        }
        while idx.len() > 1 {
            let last = &self.lines[*idx.last().unwrap()].text;
            if !split_comment(last).0.trim().is_empty() {
                break;
            }
            idx.pop();
        }
        idx
    }

    fn source_of(&self, idx: &[usize]) -> Source {
        let mut text = String::new();
        let mut map = Vec::new();
        for (k, &i) in idx.iter().enumerate() {
            if k > 0 {
                text.push('\n');
            }
            map.push((text.len(), self.lines[i].no, 0));
            text.push_str(split_comment(&self.lines[i].text).0);
        }
        Source { text, map }
    }

    fn value(&mut self, i: usize, desc: Vec<String>, section: Option<String>) -> usize {
        let idx = self.continuation(i);
        let next = idx.last().unwrap() + 1;
        let src = self.source_of(&idx);
        let last = &self.lines[*idx.last().unwrap()];
        let annot = annot_for(&last.text, last.no);
        let stray = idx[..idx.len() - 1]
            .iter()
            .map(|&k| annot_for(&self.lines[k].text, self.lines[k].no))
            // A line holding only a comment has no annotation (§11.1).
            .filter(|a| a.at.is_some() && a.code_end > 0)
            .collect();
        let no = self.lines[i].no;
        let toks = match lex_head(&src.text) {
            Ok(t) => t,
            Err(e) => {
                self.doc
                    .diags
                    .push(diag_from(&ParseError::from(e), &src, None));
                return next;
            }
        };
        let name = match (toks.first().map(|t| &t.tok), toks.get(1).map(|t| &t.tok)) {
            (Some(Tok::Ident(n)), Some(Tok::Sym("="))) => n.clone(),
            (Some(Tok::Ident(kw)), Some(_))
                if (kw == "unit" || kw == "rate")
                    && toks[1].end <= src.text.find('\n').unwrap_or(src.text.len()) =>
            {
                let msg = format!("expected a name after `{kw}`");
                let at = &toks[1];
                self.error(no, at.start, at.end - at.start, "parse", msg, None);
                return next;
            }
            _ => {
                let hint = if toks
                    .first()
                    .map(|t| matches!(t.tok, Tok::Ident(_)))
                    .unwrap_or(false)
                {
                    Some("declarations look like `name = expression`".into())
                } else {
                    None
                };
                self.error(
                    no,
                    0,
                    src.text
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim_end()
                        .len()
                        .max(1),
                    "parse",
                    "expected `name = expression`",
                    hint,
                );
                return next;
            }
        };
        self.doc.layout.decls.push(DeclLayout {
            first: no,
            last: annot.line,
            name: toks[0].end,
            eq: toks[1].end,
            annot: annot.at,
        });
        if !self.claim_name(&name, no) {
            return next;
        }
        let known = |n: &str| self.value_names.contains(n).then_some("value");
        let expr = parse_known(&src.text, toks[1].end, &self.doc.reg, false, &known);
        if let Err(e) = &expr {
            self.doc.diags.push(diag_from(e, &src, Some(&name)));
        }
        let rhs = if idx.len() == 1 {
            Some((
                no,
                toks[1].end,
                split_comment(&self.lines[i].text).0.trim_end().len(),
            ))
        } else {
            None
        };
        self.site(&name, NameKind::Value, no, toks[0].start, toks[0].end);
        self.warn_invisible_in(&src, Some(&name));
        let src_id = self.add_source(src);
        self.doc
            .value_idx
            .insert(name.clone(), self.doc.values.len());
        self.doc.values.push(ValueDecl {
            name,
            expr,
            src: src_id,
            line: no,
            annot,
            stray,
            desc,
            section,
            rhs,
        });
        next
    }

    fn function(&mut self, i: usize) -> usize {
        let idx = self.continuation(i);
        let next = idx.last().unwrap() + 1;
        let src = self.source_of(&idx);
        let no = self.lines[i].no;
        let toks = match lex_head(&src.text) {
            Ok(t) => t,
            Err(e) => {
                self.doc
                    .diags
                    .push(diag_from(&ParseError::from(e), &src, None));
                return next;
            }
        };
        let name = match &toks[1].tok {
            Tok::Ident(n) => n.clone(),
            _ => unreachable!(),
        };
        let mut k = 2;
        let mut params = Vec::new();
        let mut spans = Vec::new();
        let bad = |b: &mut Builder, k: usize| {
            let col = toks.get(k).map(|t| t.start).unwrap_or(src.text.len());
            b.error(
                no,
                col,
                1,
                "parse",
                "expected `fn name(param, …) = expression`",
                None,
            );
        };
        if toks.get(k).map(|t| &t.tok) != Some(&Tok::Sym("(")) {
            bad(self, k);
            return next;
        }
        k += 1;
        loop {
            match toks.get(k).map(|t| &t.tok) {
                Some(Tok::Sym(")")) => {
                    k += 1;
                    break;
                }
                Some(Tok::Ident(p)) => {
                    if is_reserved(p) {
                        let col = toks[k].start;
                        self.error(
                            no,
                            col,
                            toks[k].end - col,
                            "parse",
                            format!("`{p}` is a reserved word and cannot name a parameter"),
                            None,
                        );
                        return next;
                    }
                    // `ｘ` and `x` are one name (§4.3).
                    if params.contains(p) {
                        let col = toks[k].start;
                        self.error(
                            no,
                            col,
                            toks[k].end - col,
                            "duplicate-name",
                            format!("parameter `{p}` appears twice in `{name}`"),
                            None,
                        );
                        return next;
                    }
                    params.push(p.clone());
                    spans.push((toks[k].start, toks[k].end));
                    k += 1;
                    match toks.get(k).map(|t| &t.tok) {
                        Some(Tok::Sym(",")) => k += 1,
                        Some(Tok::Sym(")")) => {}
                        _ => {
                            let col = toks.get(k).map_or(src.text.len(), |t| t.start);
                            let len = toks.get(k).map_or(1, |t| t.end - t.start);
                            self.error(
                                no,
                                col,
                                len,
                                "parse",
                                format!("expected `,` or `)` after the parameter `{p}`"),
                                None,
                            );
                            return next;
                        }
                    }
                }
                _ => {
                    bad(self, k);
                    return next;
                }
            }
        }
        if toks.get(k).map(|t| &t.tok) != Some(&Tok::Sym("=")) {
            bad(self, k);
            return next;
        }
        // Built-in functions are case-insensitive (§4.3): `fn abs` would
        // be called by `abs(…)` and the built-in by `ABS(…)`.
        let upper = name.to_uppercase();
        if crate::functions::BUILTINS.contains(&upper.as_str()) {
            let (start, end) = (toks[1].start, toks[1].end);
            self.error(
                no,
                start,
                end - start,
                "duplicate-name",
                format!(
                    "`{}` conflicts with the built-in function `{upper}`",
                    crate::text::brief(&name)
                ),
                Some("built-in functions are case-insensitive: choose another name".into()),
            );
            return next;
        }
        if !self.claim_name(&name, no) {
            return next;
        }
        let known = |n: &str| {
            if params.iter().any(|p| p == n) {
                Some("parameter")
            } else {
                self.value_names.contains(n).then_some("value")
            }
        };
        let body = parse_known(&src.text, toks[k].end, &self.doc.reg, false, &known);
        if let Err(e) = &body {
            self.doc.diags.push(diag_from(e, &src, Some(&name)));
        }
        self.site(&name, NameKind::Function, no, toks[1].start, toks[1].end);
        for (p, &(start, end)) in params.iter().zip(&spans) {
            let (line, col) = src.loc(start);
            self.site(p, NameKind::Param(no), line, col, col + end - start);
        }
        self.warn_invisible_in(&src, Some(&name));
        let src_id = self.add_source(src);
        self.doc.fns.insert(
            name.clone(),
            FnDecl {
                name,
                params,
                body,
                src: src_id,
                line: no,
            },
        );
        next
    }

    fn table(&mut self, i: usize, desc: Vec<String>, section: Option<String>) -> usize {
        let no = self.lines[i].no;
        let head = split_comment(&self.lines[i].text).0.trim_end().to_string();
        let words: Vec<&str> = head.split_whitespace().collect();
        let name = normalised(words[1]);
        let at = words[1].as_ptr() as usize - head.as_ptr() as usize;
        let valid = self.valid_block_name(words[1], "table", no, at);
        let excel = match words.get(2) {
            None => false,
            Some(&"excel") if words.len() == 3 => true,
            _ if !valid => false,
            _ => {
                self.error(
                    no,
                    0,
                    head.len(),
                    "parse",
                    "expected `table name` or `table name excel`",
                    None,
                );
                false
            }
        };
        let mut j = i + 1;
        let mut rows: Vec<usize> = Vec::new();
        while j < self.lines.len()
            && self.lines[j].block == self.lines[i].block
            && self.lines[j].text.trim_start().starts_with('|')
        {
            // Rows start at column 0: an indented one is reported and
            // isn't a row (§9.1).
            if self.lines[j].text.starts_with('|') {
                rows.push(j);
            } else {
                self.error(
                    self.lines[j].no,
                    0,
                    1,
                    "parse",
                    "unexpected indentation",
                    Some("table rows start at column 0".into()),
                );
            }
            j += 1;
        }
        // The separator row, if the row after the header is one.
        let sep_cells = rows
            .get(1)
            .and_then(|&s| separator(&self.lines[s].text).map(|c| (s, c)));
        if let Some(&h) = rows.first() {
            let body = &rows[1 + usize::from(sep_cells.is_some())..];
            self.doc.layout.tables.push(TableLayout {
                head: no,
                header: self.lines[h].no,
                sep: (sep_cells.as_ref()).map(|(s, c)| (self.lines[*s].no, c.clone())),
                rows: body.iter().map(|&r| self.lines[r].no).collect(),
            });
        }
        if !valid || !self.claim_name(&name, no) {
            return j;
        }
        if rows.is_empty() {
            self.error(
                no,
                0,
                head.len(),
                "parse",
                format!("table `{name}` has no header row"),
                None,
            );
            return j;
        }
        // Header.
        let hl = &self.lines[rows[0]];
        let hl_no = hl.no;
        let mut cols: Vec<Column> = Vec::new();
        let cells = row_cells(&hl.text);
        if cells.iter().all(|&(a, b)| hl.text[a..b].trim().is_empty()) {
            let len = split_comment(&hl.text).0.trim_end().len().max(1);
            self.error(
                hl_no,
                0,
                len,
                "parse",
                "a table needs at least one column",
                Some("a header row names its columns: `| plan | price |`".into()),
            );
            return j;
        }
        for (a, b) in cells {
            let raw = &hl.text[a..b];
            let lead = raw.len() - raw.trim_start().len();
            match self.header_cell(raw.trim(), hl.no, a + lead) {
                Ok(c) => cols.push(c),
                Err(()) => return j,
            }
        }
        for (a, c) in cols.iter().enumerate() {
            if cols[..a].iter().any(|x| x.name == c.name) {
                self.error(
                    hl.no,
                    0,
                    1,
                    "duplicate-name",
                    format!("column `{}` appears twice in `{name}`", c.name),
                    None,
                );
            }
        }
        let n = cols.len();
        let mut body = &rows[1..];
        let mut sep = None;
        // Separator row.
        if let Some((s, cells)) = &sep_cells {
            for (k, (kind, _)) in cells.iter().enumerate() {
                if let Some(c) = cols.get_mut(k) {
                    c.right = matches!(kind, Align::Right | Align::Center);
                }
            }
            body = &body[1..];
            sep = Some(self.lines[*s].no);
        }
        let mut table_rows = Vec::new();
        let mut shapes = Vec::new();
        let mut invisible_warned = vec![false; n];
        let too_many_rows = body.len() > self.max_rows;
        if too_many_rows {
            let first = self.lines[body[self.max_rows]].no;
            let msg = format!(
                "table `{name}` has more than {} rows",
                crate::num::group_thousands(&self.max_rows.to_string())
            );
            self.error(first, 0, 1, "limit", msg, None);
            body = &[];
        }
        for (k, &r) in body.iter().enumerate() {
            if k.is_multiple_of(1024) && !crate::limits::check() {
                break;
            }
            let l = &self.lines[r];
            let (p, comment) = row_pipes(&l.text);
            let code_end = comment.unwrap_or(l.text.len());
            let mut cells = Vec::new();
            let used = p.len().min(n + 1);
            for w in p[..used].windows(2) {
                cells.push((w[0] + 1, w[1]));
            }
            let after = p.get(used - 1).map(|x| x + 1).unwrap_or(l.text.len());
            let rest = l.text[after..code_end].trim();
            let mut shape = RowShape {
                present: 0,
                closed: true,
                at: after,
                end: after,
            };
            if !rest.is_empty() {
                if cells.len() < n && comment.is_none() {
                    // GitHub tables may omit the trailing pipe.
                    let te = l.text.trim_end().len();
                    cells.push((after, te));
                    shape = RowShape {
                        present: 0,
                        closed: false,
                        at: te,
                        end: l.text.len(),
                    };
                } else {
                    let lead = l.text[after..].len() - l.text[after..].trim_start().len();
                    self.error(
                        l.no,
                        after + lead,
                        rest.len(),
                        "parse",
                        "row has more cells than the header",
                        Some("start a row comment with `# ` (a `#` and a space)".into()),
                    );
                }
            }
            shape.present = cells.len().min(n);
            if cells.len() < n {
                self.warn(
                    l.no,
                    "short-row",
                    format!(
                        "row has {} cells, the header has {n}; missing cells are blank",
                        cells.len()
                    ),
                );
            }
            let mut row = Vec::new();
            for (k, col) in cols.iter().enumerate() {
                let (s, e) = cells.get(k).copied().unwrap_or((shape.at, shape.at));
                let raw = &l.text[s..e];
                // One warning per column of invisible characters in its text.
                if !invisible_warned[k] {
                    let found = if raw.trim_start().starts_with('=') {
                        crate::text::invisible_in_strings(raw)
                    } else {
                        crate::text::invisible_in(raw)
                    };
                    if let Some((off, c)) = found {
                        invisible_warned[k] = true;
                        self.warn_invisible(l.no, s + off, c, None);
                    }
                }
                let at = LitAt::Cell(self.doc.tables.len(), table_rows.len(), k);
                let content = self.data_cell(raw, col, l.no, s, at, excel);
                row.push(Cell {
                    content,
                    line: l.no,
                    start: s,
                    end: e,
                });
            }
            table_rows.push(row);
            shapes.push(shape);
        }
        let t = self.doc.tables.len();
        self.site(&name, NameKind::Table, no, at, at + words[1].len());
        for c in &cols {
            let (col, len) = c.at;
            self.site(&c.name, NameKind::Column(t), hl_no, col, col + len);
        }
        self.doc.table_idx.insert(name.clone(), t);
        self.doc.tables.push(TableDecl {
            name,
            excel,
            too_many_rows,
            cols,
            rows: table_rows,
            shapes,
            line: no,
            header: hl_no,
            sep,
            desc,
            section,
        });
        j
    }

    fn header_cell(&mut self, text: &str, line: usize, col: usize) -> Result<Column, ()> {
        let b = text.as_bytes();
        let eq = (0..b.len()).find(|&k| {
            b[k] == b'=' && (k == 0 || !b"=!<>".contains(&b[k - 1])) && b.get(k + 1) != Some(&b'=')
        });
        let (left, formula) = match eq {
            Some(k) => (&text[..k], Some((k + 1, &text[k + 1..]))),
            None => (text, None),
        };
        let (name, spec_text) = match left.find(':') {
            Some(k) => (left[..k].trim(), Some(left[k + 1..].trim())),
            None => (left.trim(), None),
        };
        // A column's name is its NFKC form, as any name (§4.3).
        let lead = left.len() - left.trim_start().len();
        let at = (col + lead, name.len());
        if let Some((off, c)) = name.char_indices().find(|&(_, c)| class(c).is_some()) {
            if let Some((msg, hint)) = refused(c, Place::Code) {
                self.error(
                    line,
                    col + lead + off,
                    c.len_utf8(),
                    "parse",
                    msg,
                    Some(hint),
                );
                return Err(());
            }
        }
        let name = match ident(name) {
            Ok(n) => n,
            Err(msg) => {
                let msg = if name.is_ascii() {
                    format!("`{name}` is not a valid column name")
                } else {
                    msg
                };
                self.error(
                    line,
                    col,
                    text.len().max(1),
                    "parse",
                    msg,
                    Some("column names follow identifier rules, e.g. `unit_price`".into()),
                );
                return Err(());
            }
        };
        let name = name.as_ref();
        if is_reserved(name) {
            self.error(
                line,
                at.0,
                at.1,
                "parse",
                format!("`{name}` is a reserved word and cannot name a column"),
                None,
            );
            return Err(());
        }
        let spec = match spec_text {
            None => None,
            Some(t) if ["number", "text", "date", "bool"].contains(&t) => {
                Some(ColSpec::Type(t.to_string()))
            }
            Some(t) => match parse_unit_text(t, &self.doc.reg) {
                Ok((u, hint)) => Some(ColSpec::Unit(u, hint)),
                Err(e) => {
                    // At the unit, in the header cell.
                    let at = col + (t.as_ptr() as usize - text.as_ptr() as usize);
                    let (a, b) = (e.span.0.min(t.len()), e.span.1.min(t.len()));
                    self.error(line, at + a, (b - a).max(1), e.code, e.msg, e.hint);
                    return Err(());
                }
            },
        };
        let formula = formula.map(|(off, f)| {
            let src = Source::single(f, line, col + off);
            let known = |n: &str| self.value_names.contains(n).then_some("value");
            let r = parse_known(f, 0, &self.doc.reg, true, &known);
            if let Err(e) = &r {
                self.doc.diags.push(diag_from(e, &src, Some(name)));
            }
            self.warn_invisible_in(&src, Some(name));
            (r, self.add_source(src))
        });
        Ok(Column {
            name: name.to_string(),
            spec,
            formula,
            right: false,
            at,
        })
    }

    fn data_cell(
        &mut self,
        raw: &str,
        col: &Column,
        line: usize,
        start: usize,
        at: LitAt,
        excel: bool,
    ) -> CellContent {
        let t = raw.trim();
        let lead = raw.len() - raw.trim_start().len();
        if let Some(f) = t.strip_prefix('=') {
            let src = Source::single(f, line, start + lead + 1);
            let known = |n: &str| self.value_names.contains(n).then_some("value");
            let r = parse_known(f, 0, &self.doc.reg, true, &known);
            if let Err(e) = &r {
                self.doc.diags.push(diag_from(e, &src, None));
            }
            return CellContent::Formula(r, self.add_source(src));
        }
        if col.formula.is_some() {
            return CellContent::Output(t.to_string());
        }
        let content = literal_cell(t, col, &self.doc.reg, excel);
        if self.doc.reg.noted() {
            if let Some(pair) = self.doc.reg.take_notes().into_iter().next() {
                self.lit_convention(at, pair, t, line, start + lead);
            }
        }
        match content {
            CellContent::Lit(v) => CellContent::Lit(self.located(v, t, line, start + lead)),
            c => c,
        }
    }

    /// Records that literal cell `at`, `text` at `line`, `col`, converts
    /// between the calendar and fixed units of `pair`: reading it warns.
    fn lit_convention(
        &mut self,
        at: LitAt,
        pair: (String, String),
        text: &str,
        line: usize,
        col: usize,
    ) {
        let k = match self.doc.convention_pairs.iter().position(|p| *p == pair) {
            Some(k) => k,
            None => {
                self.doc.convention_pairs.push(pair);
                self.doc.convention_pairs.len() - 1
            }
        };
        let src = self.add_source(Source::single(text, line, col));
        let k = u32::try_from(k).unwrap_or(u32::MAX);
        self.doc.lit_conventions.insert(at, (k, src));
    }

    /// A literal cell's value; an error starts at the cell (§14.3), in a
    /// source of its own, so each cell's error is its own diagnostic.
    fn located(&mut self, v: Value, text: &str, line: usize, col: usize) -> Value {
        match v {
            Value::Error(e) if e.origin.is_none() => {
                let src = self.add_source(Source::single(text, line, col));
                let mut e = (*e).clone();
                e.origin = Some((src, (0, text.len())));
                Value::Error(std::rc::Rc::new(e))
            }
            v => v,
        }
    }

    /// Records `fn name` as rejected when it wasn't declared: its first
    /// error since diagnostic `before` is what a call to it gives.
    fn reject_fn(&mut self, name: &str, before: usize) {
        if self.doc.fns.contains_key(name) {
            return;
        }
        let Some(d) = self.doc.diags[before..]
            .iter()
            .find(|d| d.sev == Sev::Error)
        else {
            return;
        };
        let code = match d.code.as_str() {
            "duplicate-name" => "duplicate-name",
            "limit" => "limit",
            _ => "parse",
        };
        let text = self.doc.line_text.get(&d.line).cloned().unwrap_or_default();
        let e = ParseError {
            code,
            msg: d.msg.clone(),
            hint: d.hint.clone(),
            span: (d.col, d.col + d.len),
        };
        let line = d.line;
        let src = self.add_source(Source::single(&text, line, 0));
        let v = crate::eval::parse_error_value(&e, src);
        self.doc.rejected_fns.entry(name.to_string()).or_insert(v);
    }

    /// A table or grid name must be an identifier (§4.3); otherwise a
    /// `parse` error at it.
    fn valid_block_name(&mut self, word: &str, kind: &str, no: usize, at: usize) -> bool {
        let ok = ident(word).is_ok_and(|n| lex(&n).is_ok_and(|t| t.len() == 1));
        if !ok {
            self.error(
                no,
                at,
                word.len(),
                "parse",
                format!("`{}` is not a valid {kind} name", crate::text::brief(word)),
                Some(NAME_HINT.into()),
            );
        }
        ok
    }

    fn grid(&mut self, i: usize) -> usize {
        let no = self.lines[i].no;
        let head = split_comment(&self.lines[i].text).0.trim_end().to_string();
        let words: Vec<&str> = head.split_whitespace().collect();
        let name = normalised(words[1]);
        let valid = self.valid_block_name(
            words[1],
            "grid",
            no,
            words[1].as_ptr() as usize - head.as_ptr() as usize,
        );
        if words.len() > 2 && valid {
            self.error(no, 0, head.len(), "parse", "expected `grid name`", None);
        }
        let mut j = i + 1;
        let mut cells = BTreeMap::new();
        let mut invisible_warned = false;
        // Its cell lines, in runs that blank lines end (for `fmt`).
        let mut runs: Vec<Vec<(usize, Option<usize>)>> = vec![Vec::new()];
        let block = self.lines[i].block;
        while j < self.lines.len() && self.lines[j].block == block {
            let l = &self.lines[j];
            if l.text.trim().is_empty() {
                // Blank lines belong to the grid when an indented line
                // follows them; skip them all at once (linear time).
                let more = self.lines[j + 1..]
                    .iter()
                    .take_while(|x| x.block == block)
                    .position(|x| !x.text.trim().is_empty());
                match more {
                    Some(k) if self.lines[j + 1 + k].text.starts_with(char::is_whitespace) => {
                        j += 1 + k;
                        runs.push(Vec::new());
                        continue;
                    }
                    _ => break,
                }
            }
            if !l.text.starts_with(char::is_whitespace) {
                break;
            }
            let (code, _) = split_comment(&l.text);
            let lead = code.len() - code.trim_start().len();
            let body = code.trim();
            if body.is_empty() {
                j += 1;
                continue;
            }
            // One cell reference, then `:` (§10.1): a second `:` in the
            // reference part (`A1:B1: 7`) is a range, not a cell.
            let head = body
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == ':' || c == '$'))
                .map_or(body, |k| &body[..k]);
            let colon = match body.find(':') {
                Some(k) if head.matches(':').count() < 2 => k,
                _ => {
                    let len = head.len().max(1);
                    let hint = "one cell per line, e.g. `A1: 7`".to_string();
                    let msg = "a grid line is `REF: value`";
                    self.error(l.no, lead, len, "parse", msg, Some(hint));
                    j += 1;
                    continue;
                }
            };
            let r = body[..colon].trim();
            let Some(pos) = crate::util::parse_cell_ref(r) else {
                self.error(
                    l.no,
                    lead,
                    colon.max(1),
                    "parse",
                    format!("`{r}` is not a cell reference"),
                    None,
                );
                j += 1;
                continue;
            };
            // Excel's sheet size: columns up to XFD, rows up to 1,048,576.
            if let Some(past) = crate::util::past_sheet(r) {
                let msg = format!("`{r}` is {past}");
                self.error(l.no, lead, r.len(), "parse", msg, None);
                j += 1;
                continue;
            }
            let rest = &body[colon + 1..];
            let rlead = rest.len() - rest.trim_start().len();
            let value = rest.trim();
            let vstart = lead + colon + 1 + rlead;
            // One warning per grid of invisible characters in its text.
            if !invisible_warned {
                let found = if value.starts_with('=') {
                    crate::text::invisible_in_strings(value)
                } else {
                    crate::text::invisible_in(value)
                };
                if let Some((off, c)) = found {
                    invisible_warned = true;
                    self.warn_invisible(l.no, vstart + off, c, None);
                }
            }
            let (content, annot) = if let Some(f) = value.strip_prefix('=') {
                let src = Source::single(f, l.no, vstart + 1);
                // In a grid, a name in a unit may be a cell (`2 USD*A1`).
                let known = |n: &str| {
                    if crate::util::is_cell_ref(n) {
                        Some("cell")
                    } else {
                        self.value_names.contains(n).then_some("value")
                    }
                };
                let r = parse_known(f, 0, &self.doc.reg, false, &known);
                if let Err(e) = &r {
                    self.doc.diags.push(diag_from(e, &src, None));
                }
                (
                    CellContent::Formula(r, self.add_source(src)),
                    Some(annot_for(&l.text, l.no)),
                )
            } else if value.is_empty() {
                (CellContent::Blank, Some(annot_for(&l.text, l.no)))
            } else {
                let (literal, pair) = excel_literal(value, &self.doc.reg, true);
                if let Some(pair) = pair.filter(|_| literal.is_some()) {
                    let at = LitAt::GCell(self.doc.grids.len(), pos.1, pos.0);
                    self.lit_convention(at, pair, value, l.no, vstart);
                }
                let v = literal.unwrap_or_else(|| {
                    bare_text(
                        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
                            value[1..value.len() - 1].to_string()
                        } else {
                            value.to_string()
                        },
                    )
                });
                let lit = CellContent::Lit(self.located(v, value, l.no, vstart));
                (lit, Some(annot_for(&l.text, l.no)))
            };
            if let Some(run) = runs.last_mut() {
                run.push((l.no, annot.as_ref().and_then(|a| a.at)));
            }
            if cells
                .insert(
                    (pos.1, pos.0),
                    (
                        r.to_string(),
                        GridCell {
                            content,
                            annot,
                            line: l.no,
                            col: vstart,
                        },
                    ),
                )
                .is_some()
            {
                self.error(
                    l.no,
                    lead,
                    r.len(),
                    "duplicate-name",
                    format!("cell {r} is defined twice"),
                    None,
                );
            }
            j += 1;
        }
        runs.retain(|r| !r.is_empty());
        self.doc.layout.grids.push(GridLayout { head: no, runs });
        if valid && self.claim_name(&name, no) {
            let at = words[1].as_ptr() as usize - head.as_ptr() as usize;
            self.site(&name, NameKind::Grid, no, at, at + words[1].len());
            self.doc.grid_idx.insert(name.clone(), self.doc.grids.len());
            let last = cells
                .keys()
                .fold((0, 0), |(r, c), &(row, col)| (r.max(row), c.max(col)));
            self.doc.grids.push(GridDecl {
                name,
                cells,
                line: no,
                last,
            });
        }
        j
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_columns_of_a_long_line_count_characters() {
        let text: String = (0..3000)
            .map(|i| ["a", "é", "€", "😀"][i % 7 % 4])
            .collect();
        let doc = parse_doc(&[SrcLine::new(0, &text)]);
        for (col, _) in text.char_indices().chain([(text.len(), ' ')]) {
            assert_eq!(
                doc.file_col(0, col),
                text[..col].chars().count() + 1,
                "{col}"
            );
        }
        // Many columns of one long line cost each a bounded count.
        let long = "é".repeat(2_000_000);
        let doc = parse_doc(&[SrcLine::new(0, &long)]);
        let t = std::time::Instant::now();
        for k in 0..100_000 {
            let col = long.len() - 2 * k;
            assert_eq!(doc.file_col(0, col), col / 2 + 1);
        }
        assert!(t.elapsed().as_secs() < 2, "{:?}", t.elapsed());
    }

    #[test]
    fn refused_characters_at_one_place_on_two_lines_do_not_panic() {
        // No reader gives two lines one number today; a mis-mapped Markdown
        // block once did (two leading byte order marks), and dropping the
        // repeated parse errors indexed past the ones kept.
        let doc = parse_doc(&[SrcLine::new(1, "\x01"), SrcLine::new(1, "\x01")]);
        assert!(!doc.diags.is_empty());
        assert!(
            doc.diags.iter().all(|d| d.code == "parse"),
            "{:?}",
            doc.diags
        );
    }

    #[test]
    fn grouping() {
        assert_eq!(strip_grouping("4,276 USD/month"), "4276 USD/month");
        assert_eq!(strip_grouping("-1,204,000.5"), "-1204000.5");
        assert_eq!(strip_grouping("12,34"), "12,34");
        assert_eq!(strip_grouping("pro"), "pro");
        // Only in the integer part, the first group not starting with 0.
        assert_eq!(strip_grouping("1,000.123,456"), "1,000.123,456");
        assert_eq!(strip_grouping("0,001"), "0,001");
        assert_eq!(strip_grouping("012,345"), "012,345");
        assert_eq!(strip_grouping("1,000.5"), "1000.5");
    }

    #[test]
    fn a_plain_number_in_a_cell_reads_as_the_expression_parser_reads_it() {
        let reg = Registry::new();
        let long = "9".repeat(1001);
        for s in [
            "1",
            "007",
            "1.50",
            "1,000",
            "0.0",
            "1.",
            ".5",
            "1.2.3",
            "12345678901234567890.25",
            &long,
        ] {
            let slow = match parse_expression(&strip_grouping(s), &reg) {
                Ok(e) if e.is_literal() => Some(literal_value(&e)),
                Ok(_) => None,
                Err(e) if e.code == "limit" => Some(Value::err("limit", e.msg)),
                Err(_) => None,
            };
            let fast = parse_data_literal(s, &reg);
            let shown = |v: &Option<Value>| v.as_ref().map(|v| crate::value::to_json(v, &reg));
            assert_eq!(shown(&fast), shown(&slow), "{s}");
        }
    }

    fn error_code(v: Option<Value>) -> Option<&'static str> {
        match v {
            Some(Value::Error(e)) => Some(e.code),
            _ => None,
        }
    }

    #[test]
    fn a_data_literal_beyond_the_number_limits_is_a_limit_error() {
        let reg = Registry::new();
        assert_eq!(
            error_code(parse_data_literal("1e999999", &reg)),
            Some("limit")
        );
    }

    #[test]
    fn text_containing_a_huge_number_stays_text() {
        let reg = Registry::new();
        assert!(parse_data_literal("pay 1e999999 now", &reg).is_none());
        assert!(parse_data_literal("x + 1e999999", &reg).is_none());
        assert_eq!(
            error_code(parse_data_literal("-1e999999 USD", &reg)),
            Some("limit")
        );
    }

    fn doc_of(src: &str) -> Doc {
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, text)| SrcLine::new(no, text))
            .collect();
        parse_doc(&lines)
    }

    #[test]
    fn a_bad_date_in_a_declaration_keeps_its_span_and_hint() {
        for src in [
            "x = 2026-02-29",
            "fn f(a) = 2026-02-29",
            "unit z = 2026-02-29",
        ] {
            let doc = doc_of(src);
            let d = doc
                .diags
                .first()
                .unwrap_or_else(|| panic!("{src}: no error"));
            assert_eq!(d.code, "parse", "{src}");
            if !src.starts_with("unit") {
                assert_eq!((d.col, d.len), (src.len() - 10, 10), "{src}");
            }
            assert_eq!(
                d.hint.as_deref(),
                Some("for subtraction, put spaces around `-`: 2026 - 02 - 29"),
                "{src}"
            );
        }
    }

    #[test]
    fn a_unit_size_or_rate_must_be_positive() {
        let doc = doc_of(
            "unit z = 0 m\nunit y = -2 m\nrate EUR = 0 USD\nrate GBP = -2 USD\nrate JPY = 0.0067 USD",
        );
        let errs: Vec<(usize, &str, &str)> = doc
            .diags
            .iter()
            .map(|d| (d.line, d.code.as_str(), d.msg.as_str()))
            .collect();
        assert_eq!(
            errs,
            vec![
                (0, "domain", "a unit's size must be positive"),
                (1, "domain", "a unit's size must be positive"),
                (2, "domain", "a rate must be positive"),
                (3, "domain", "a rate must be positive"),
            ]
        );
    }

    #[test]
    fn a_declaration_keeps_its_parse_error_code() {
        let doc = doc_of("unit w = 1 m^101\nrate EUR = 1e999999 USD\nunit v = 2 qq");
        let codes: Vec<&str> = doc.diags.iter().map(|d| d.code.as_str()).collect();
        assert_eq!(codes, vec!["limit", "limit", "unknown-unit"]);
    }

    #[test]
    fn a_derived_unit_keeps_its_dimension_exponents_within_100() {
        let doc = doc_of(
            "unit a = 1 m^100\nunit b = 1 a^100\nunit c = 1 b^100\nunit d = 1 c^100\nunit e = 1 d^100\nunit f = 1 e^100",
        );
        let first = &doc.diags[0];
        assert_eq!((first.line, first.code.as_str()), (1, "limit"));
        assert_eq!(first.msg, "unit exponent is out of range (beyond ±100)");
    }

    #[test]
    fn a_unit_size_only_has_to_be_in_the_number_range() {
        let doc = doc_of(
            "unit planck = 1.616255e-35 m\nunit planck_volume = 1 planck^3\nunit a = 1e9000 m\nunit b = 1 a^2",
        );
        let errs: Vec<(usize, &str, &str)> = doc
            .diags
            .iter()
            .map(|d| (d.line, d.code.as_str(), d.msg.as_str()))
            .collect();
        assert_eq!(
            errs,
            vec![(
                3,
                "limit",
                "a unit's size is out of range (beyond 10^10000)"
            )]
        );
        let mut ev = crate::eval::Evaluator::new(&doc);
        let src = ev.add_source(Source {
            text: String::new(),
            map: vec![(0, usize::MAX, 0)],
        });
        let t = std::time::Instant::now();
        for (expr, ok) in [
            ("1 planck_volume to m^3", true),
            ("1 a^100 to m^100", false),
        ] {
            let e = crate::parser::parse_expression(expr, &ev.reg).unwrap();
            let v = ev.eval(&e, crate::eval::Ctx::top(src));
            assert_eq!(!v.is_error(), ok, "{expr}");
        }
        assert!(t.elapsed().as_millis() < 300);
    }

    #[test]
    fn a_bad_date_in_a_date_column_says_why() {
        let doc =
            doc_of("table t\n| d: date |\n| ------- |\n| 2026-02-29 |\n| 2026-1-5 |\n| soon |");
        let ev = crate::eval::Evaluator::new(&doc);
        let msg = |r| match ev.cell(0, r, 0) {
            Value::Error(e) => (e.code, e.msg.clone()),
            v => panic!("row {r}: {v:?}"),
        };
        assert_eq!(
            msg(0),
            (
                "type",
                "2026-02-29 is not a valid date (February 2026 has 28 days)".into()
            )
        );
        assert_eq!(
            msg(1),
            ("type", "dates are written YYYY-MM-DD: 2026-01-05".into())
        );
        assert_eq!(
            msg(2),
            ("type", "column `d` holds date values, found text".into())
        );
    }

    fn texts(doc: &Doc, t: usize) -> Vec<Vec<String>> {
        let ev = crate::eval::Evaluator::new(doc);
        (0..doc.tables[t].rows.len())
            .map(|r| {
                (0..doc.tables[t].cols.len())
                    .map(|c| crate::value::display(&ev.cell(t, r, c), &doc.reg))
                    .collect()
            })
            .collect()
    }

    fn cell_value(doc: &Doc, r: usize, c: usize) -> Value {
        match &doc.tables[0].rows[r][c].content {
            CellContent::Lit(v) => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_data_cell_is_a_literal_never_an_expression() {
        let doc = doc_of(
            "table t\n| amt: USD | n: number | u |\n| - | - | - |\n| (500) | (1,000) | (500) |",
        );
        for c in [0, 1] {
            let Value::Error(e) = cell_value(&doc, 0, c) else {
                panic!("{c}")
            };
            assert_eq!(e.code, "type");
            let want = [
                "for a negative number write -500",
                "for a negative number write -1,000",
            ];
            assert_eq!(e.hint.as_deref(), Some(want[c]));
        }
        assert_eq!(cell_value(&doc, 0, 2), Value::Text("(500)".into()));
        // Where a number isn't valid either, there is no such hint.
        let doc = doc_of("table t\n| d: date | b: bool |\n| - | - |\n| (500) | (500) |");
        for c in [0, 1] {
            let Value::Error(e) = cell_value(&doc, 0, c) else {
                panic!("{c}")
            };
            assert_eq!((e.code, e.hint.as_deref()), ("type", None), "{c}");
        }
    }

    #[test]
    fn percent_is_no_column_unit() {
        let doc = doc_of("table t\n| p: percent |\n| - |\n| 5 |");
        let d: Vec<_> = doc
            .diags
            .iter()
            .map(|d| (d.line, d.col, d.code.as_str(), d.hint.as_deref()))
            .collect();
        assert_eq!(d, [(1, 5, "unknown-unit", Some("write `%`"))]);
    }

    #[test]
    fn a_header_may_omit_its_closing_pipe() {
        let doc = doc_of("table u\n| a | b\n| 1 | 2");
        assert!(doc.diags.is_empty(), "{:?}", doc.diags);
        let names: Vec<&str> = doc.tables[0].cols.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(texts(&doc, 0), [["1", "2"]]);
    }

    #[test]
    fn header_and_separator_rows_may_carry_a_comment_and_omit_the_closing_pipe() {
        for src in [
            "table u\n| a | b |  # note\n| - | -: |  # sep\n| 1 | 2 |",
            "table u\n| a | b\n| - | -:\n| 1 | 2 |",
        ] {
            let doc = doc_of(src);
            assert!(doc.diags.is_empty(), "{:?}", doc.diags);
            assert_eq!(texts(&doc, 0), [["1", "2"]]);
            let right: Vec<bool> = doc.tables[0].cols.iter().map(|c| c.right).collect();
            assert_eq!(right, [false, true]);
        }
    }

    #[test]
    fn table_rows_start_at_column_0() {
        let doc = doc_of("table t\n| a |\n| - |\n  | 1 |\n| 2 |");
        let d: Vec<_> = doc
            .diags
            .iter()
            .map(|d| (d.line, d.col, d.code.as_str(), d.msg.as_str()))
            .collect();
        assert_eq!(d, [(3, 0, "parse", "unexpected indentation")]);
        assert_eq!(texts(&doc, 0), [["2"]]);
    }

    #[test]
    fn a_table_needs_at_least_one_column() {
        for src in [
            "table t\n|\n| 1 |",
            "table t\n| |\n| 1 |",
            "table t\n|  # note\n| 1 |",
        ] {
            let d = diags_of(src);
            assert_eq!(
                d,
                [(
                    1,
                    0,
                    "parse".into(),
                    "a table needs at least one column".into()
                )],
                "{src:?}"
            );
            assert!(doc_of(src).table_idx.is_empty());
        }
    }

    #[test]
    fn the_annotation_is_a_comment_starting_with_the_marker_or_the_last_spaced_one() {
        let at = |t: &str| {
            let a = annot_for(t, 0);
            (a.at, a.existing)
        };
        assert_eq!(at("x = 1 # => 2"), (Some(6), Some("2".into())));
        assert_eq!(at("x = 1 #=> 2"), (None, None));
        assert_eq!(
            at("x = 1 + 1  # TODO: syntax is \"# => value\" here"),
            (None, None)
        );
        assert_eq!(at("y = 1  # tip: write # => to see results"), (None, None));
        assert_eq!(
            at("z = 2  # main KPI  # => 9"),
            (Some(19), Some("9".into()))
        );
        assert_eq!(
            at("z = 2  # a\t# => 9  # => 8"),
            (Some(19), Some("8".into()))
        );
        assert_eq!(
            at("z = 2  # a\t# => 9 # => 8"),
            (Some(11), Some("9 # => 8".into()))
        );
        assert_eq!(at("s = \"# => 1\""), (None, None));
    }

    #[test]
    fn a_grid_line_is_one_cell_reference_and_a_value() {
        for (src, col, msg) in [
            ("grid h\n  A1:B1: 7", 2, "a grid line is `REF: value`"),
            ("grid h\n  A1:B1:7", 2, "a grid line is `REF: value`"),
            ("grid h\n  A1 7", 2, "a grid line is `REF: value`"),
            ("grid k\n  XFE1: 5", 2, "`XFE1` is past column XFD"),
            (
                "grid k\n  A1048577: 5",
                2,
                "`A1048577` is past row 1,048,576",
            ),
        ] {
            assert_eq!(
                diags_of(src),
                [(1, col, "parse".into(), msg.into())],
                "{src:?}"
            );
        }
        assert!(diags_of("grid k\n  XFD1048576: 5\n  A1: 12:30").is_empty());
    }

    #[test]
    fn a_hash_after_a_pipe_starts_a_row_comment_when_spaced_or_last() {
        let doc = doc_of(
            "table t\n| a | b | c |\n| - | - | - |\n| 2 |  # note | see appendix\n\
             | #ff0000 | red | x |\n| 3 |  #todo\n| 4 | #\n| 5 |\t#\tx | y",
        );
        assert!(
            doc.diags.iter().all(|d| d.code == "short-row"),
            "{:?}",
            doc.diags
        );
        assert_eq!(
            texts(&doc, 0),
            [
                ["2", "blank", "blank"],
                ["\"#ff0000\"", "\"red\"", "\"x\""],
                ["3", "blank", "blank"],
                ["4", "blank", "blank"],
                ["5", "blank", "blank"],
            ]
        );
    }

    #[test]
    fn a_formula_cell_giving_a_plain_number_takes_its_unit_columns_unit() {
        let doc = doc_of(
            "table t\n| price: USD | rate: % |\n| - | - |\n| = 1/3 | = 0.04 |\n| = 2 km | = 4% |",
        );
        assert_eq!(texts(&doc, 0), [["0.33 USD", "4%"], ["!type", "4%"]]);
    }

    #[test]
    fn rate_declarations_are_recorded_with_their_line_and_code_range() {
        let doc = doc_of("x = 1\nrate EUR = 1.08 USD  # c\nrate GBP = 0 USD\nrate XX = 1 USD");
        let rates: Vec<(&str, &str, usize, usize)> = doc
            .rates
            .iter()
            .map(|r| (r.from.as_str(), r.to.as_str(), r.line, r.end))
            .collect();
        assert_eq!(rates, [("EUR", "USD", 1, 19), ("GBP", "USD", 2, 16)]);
    }

    #[test]
    fn rates_that_disagree_around_a_loop_are_one_error_at_the_last_rate_on_it() {
        let rates = [
            "rate EUR = 1.08 USD",
            "rate USD = 5 BRL",
            "rate EUR = 0.85 GBP",
            "rate GBP = 150 JPY",
            "rate JPY = 0.1 BRL",
            "rate BRL = 0.2 CHF",
        ];
        for reversed in [false, true] {
            let mut lines = rates.to_vec();
            if reversed {
                lines.reverse();
            }
            let doc = doc_of(&lines.join("\n"));
            let errs: Vec<(usize, usize, &str)> = doc
                .diags
                .iter()
                .map(|d| (d.line, d.col, d.code.as_str()))
                .collect();
            // Line 6 (`BRL`–`CHF`) is a bridge: not on the loop.
            let last = if reversed { 5 } else { 4 };
            assert_eq!(errs, [(last, 5, "rate-conflict")], "reversed: {reversed}");
            let d = &doc.diags[0];
            assert!(d.msg.contains("GBP → JPY (line"), "{}", d.msg);
            assert!(!d.msg.contains("CHF"), "{}", d.msg);
            assert_eq!(d.hint.as_deref(), Some(crate::units::CONFLICT_HINT));
        }
    }

    #[test]
    fn a_rate_declared_both_ways_or_to_itself_is_refused() {
        let doc = doc_of("rate EUR = 1.08 USD\nrate USD = 0.5 EUR\nrate GBP = 1.2 GBP");
        let errs: Vec<(usize, usize, &str, &str, Option<&str>)> = doc
            .diags
            .iter()
            .map(|d| {
                (
                    d.line,
                    d.col,
                    d.code.as_str(),
                    d.msg.as_str(),
                    d.hint.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            errs,
            [
                (
                    1,
                    5,
                    "duplicate-name",
                    "the rate between USD and EUR is already declared as rate EUR = 1.08 USD",
                    Some("first declared on line 1; one rate converts both ways"),
                ),
                (
                    2,
                    0,
                    "parse",
                    "a rate converts one currency to another, e.g. `rate GBP = 1.27 USD`",
                    None,
                ),
            ]
        );
    }

    #[test]
    fn a_unit_may_declare_its_plural_in_parentheses() {
        let doc = doc_of("unit person (people)\nunit dozen (dozen) = 12\nunit box\nunit boxes");
        let errs: Vec<(usize, usize, &str)> = doc
            .diags
            .iter()
            .map(|d| (d.line, d.col, d.code.as_str()))
            .collect();
        assert_eq!(errs, [(3, 5, "duplicate-name")]);
        assert_eq!(doc.reg.resolve("people"), Some("person"));
        assert_eq!(doc.reg.def("dozen").plural, "dozen");
        for bad in [
            "unit person (people",
            "unit person ()",
            "unit person (2)",
            "unit person (to)",
        ] {
            let doc = doc_of(bad);
            assert_eq!(doc.diags[0].code, "parse", "{bad}");
        }
    }

    /// Lines in Markdown blocks: each `(block, text)` on its own file line.
    fn blocks_of(lines: &[(usize, &str)]) -> Doc {
        let lines: Vec<SrcLine> = lines
            .iter()
            .enumerate()
            .map(|(no, &(block, text))| SrcLine {
                block,
                ..SrcLine::new(no, text)
            })
            .collect();
        parse_doc(&lines)
    }

    #[test]
    fn tables_and_grids_end_with_their_block() {
        let doc = blocks_of(&[
            (0, "table t"),
            (0, "| a |"),
            (0, "| - |"),
            (0, "| 1 |"),
            (1, "| 2 |"),
            (2, "grid g"),
            (2, "  A1: 1"),
            (3, "  A2: 2"),
        ]);
        assert_eq!(doc.tables[0].rows.len(), 1);
        assert_eq!(doc.grids[0].cells.len(), 1);
        let errors: Vec<usize> = doc.diags.iter().map(|d| d.line).collect();
        assert_eq!(errors, [4, 7], "{:?}", doc.diags);
    }

    #[test]
    fn blank_lines_inside_a_grid_are_read_once() {
        // Each blank line used to look ahead over all the blank lines after
        // it: 100,000 of them took minutes.
        let src = format!("grid g\n  A1: 1\n{}  A2: 2\n", "\n".repeat(50_000));
        let start = std::time::Instant::now();
        let doc = doc_of(&src);
        assert_eq!(doc.grids[0].cells.len(), 2);
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }

    /// Each value's name and the file lines its source spans.
    fn extents(doc: &Doc) -> Vec<(String, Vec<usize>)> {
        doc.values
            .iter()
            .map(|v| {
                let lines = doc.sources[v.src].map.iter().map(|m| m.1).collect();
                (v.name.clone(), lines)
            })
            .collect()
    }

    #[test]
    fn a_declaration_continues_over_blank_and_indented_lines_up_to_the_next_one() {
        let doc = doc_of("a = SUM(1, 2\n\nb = 10\nc = b * 2");
        assert_eq!(
            extents(&doc),
            [
                ("a".into(), vec![0]),
                ("b".into(), vec![2]),
                ("c".into(), vec![3])
            ]
        );
        assert_eq!(
            diags_of("a = SUM(1, 2\n\nb = 10\nc = b * 2"),
            [(0, 7, "parse".into(), "unclosed `(`".into())]
        );
        for (src, lines, ok) in [
            ("l = [\n  1,\n\n  2\n]", vec![0, 1, 2, 3, 4], true),
            ("g =\n    1\n\n    + 2", vec![0, 1, 2, 3], true),
            ("x = (1 +\n# note\n2\n)", vec![0, 1, 2, 3], true),
            ("x = 1 +\n  2\n\n# c\n\ny = 1", vec![0, 1], true),
            ("x = (1 +\n2 == 2)", vec![0, 1], true),
            ("x = (1 +\n  2\n\n# c\n## h\ny = 1", vec![0, 1], false),
            ("x = (1 +\n  2\ntable t\n| a |", vec![0, 1], false),
            ("x = (1 +\n  2\nfn f(a) = a", vec![0, 1], false),
            ("x = (1 +\n  2\nunit seat", vec![0, 1], false),
        ] {
            let doc = doc_of(src);
            let unclosed = doc.diags.iter().any(|d| d.msg == "unclosed `(`");
            assert_eq!(unclosed, !ok, "{src}: {:?}", doc.diags);
            assert_eq!(extents(&doc)[0].1, lines, "{src}");
        }
    }

    #[test]
    fn unit_and_rate_declarations_continue_like_values() {
        let doc = doc_of("unit dozen =\n    12\n\nrate EUR =\n  1.08 USD\nx = 1 dozen");
        assert!(doc.diags.is_empty(), "{:?}", doc.diags);
        assert!(doc.reg.resolve("dozen").is_some());
        assert_eq!(doc.rates.len(), 1);
    }

    #[test]
    fn a_version_other_than_0_1_refuses_the_file() {
        let refused = "this file is written for vinex 0.2; this vinex reads 0.1";
        for (src, line) in [
            ("# vinex 0.2\nx = 1\ny = = 2", 0),
            ("# My model\n# vinex 0.2\nx = 1", 1),
            ("\n# My model\n\n# vinex 0.2  \nx = 1", 3),
        ] {
            let doc = doc_of(src);
            assert_eq!(
                diags_of(src),
                [(line, 0, "parse".into(), refused.into())],
                "{src}"
            );
            assert!(doc.refused.is_some() && doc.values.is_empty(), "{src}");
        }
        for src in [
            "# vinex 0.1 pricing model",
            "# vinex 1",
            "# vinex 0.1.2",
            "# vinex 0.",
        ] {
            let d = diags_of(src);
            assert_eq!((d.len(), d[0].0, d[0].2.as_str()), (1, 0, "parse"), "{src}");
            assert!(
                d[0].3.starts_with("malformed version line"),
                "{src}: {}",
                d[0].3
            );
        }
        // Later lines count only when exactly `# vinex N.N`.
        for src in [
            "# Model\n# vinex 2 seats per user\nx = 1",
            "# vinex is great\nx = 1",
            "x = 1\n# vinex 0.2",
        ] {
            assert!(doc_of(src).refused.is_none(), "{src}");
            assert!(diags_of(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn a_version_line_that_is_not_first_warns() {
        let doc = doc_of("# My model\n# vinex 0.1\nx = 1");
        assert!(doc.pragma);
        let d: Vec<_> = doc
            .diags
            .iter()
            .map(|d| (d.sev, d.line, d.code.as_str(), d.msg.as_str()))
            .collect();
        assert_eq!(
            d,
            [(
                Sev::Warning,
                1,
                "pragma",
                "the version line must come first"
            )]
        );
        let doc = doc_of("\n\n# vinex 0.1\nx = 1");
        assert!(doc.pragma && doc.diags.is_empty());
        let d = diags_of("# vinex 0.1\n# vinex 0.1\nx = 1");
        assert_eq!(d, [(1, 0, "pragma".into(), "a second version line".into())]);
        // In Markdown, each block's first line may carry it.
        let doc = blocks_of(&[(0, "x = 1"), (1, "# vinex 0.2"), (1, "y = 1")]);
        assert_eq!(doc.diags.len(), 1);
        assert!(doc.diags[0]
            .msg
            .starts_with("this block is written for vinex 0.2"));
        assert_eq!(
            (doc.diags[0].line, doc.diags[0].code.as_str()),
            (1, "parse")
        );
        assert!(doc.refused.is_some());
    }

    #[test]
    fn a_keyword_cannot_name_a_unit() {
        for kw in [
            "table", "grid", "fn", "import", "unit", "rate", "to", "where", "limit",
        ] {
            assert_eq!(
                diags_of(&format!("unit {kw}")),
                [(
                    0,
                    5,
                    "parse".into(),
                    format!("`{kw}` is a keyword and cannot be a unit name")
                )]
            );
        }
    }

    #[test]
    fn a_reserved_word_cannot_name_a_column_or_a_parameter() {
        assert_eq!(
            diags_of("table t\n| a | and |\n| --- | --- |\n| 1 | 2 |"),
            [(
                1,
                6,
                "parse".into(),
                "`and` is a reserved word and cannot name a column".into()
            )]
        );
        assert_eq!(
            diags_of("fn g(x y) = x"),
            [(
                0,
                7,
                "parse".into(),
                "expected `,` or `)` after the parameter `x`".into()
            )]
        );
        assert_eq!(
            diags_of("fn h(x, true) = 1"),
            [(
                0,
                8,
                "parse".into(),
                "`true` is a reserved word and cannot name a parameter".into()
            )]
        );
    }

    #[test]
    fn table_and_grid_names_are_identifiers() {
        let hint = Some(NAME_HINT.to_string());
        for (src, at, name, kind) in [
            (
                "table sales-2026\n| a |\n| 1 |\nx = 1",
                6,
                "sales-2026",
                "table",
            ),
            ("table 2026\n| a |\n| 1 |\nx = 1", 6, "2026", "table"),
            ("grid my-g\n  A1: 1\nx = 1", 5, "my-g", "grid"),
        ] {
            let doc = doc_of(src);
            let d: Vec<_> = doc
                .diags
                .iter()
                .map(|d| (d.line, d.col, d.msg.clone(), d.hint.clone()))
                .collect();
            assert_eq!(
                d,
                [(
                    0,
                    at,
                    format!("`{name}` is not a valid {kind} name"),
                    hint.clone()
                )],
                "{src}"
            );
            assert_eq!(doc.values.len(), 1, "{src}: the block is skipped");
            assert!(doc.tables.is_empty() && doc.grids.is_empty(), "{src}");
        }
    }

    #[test]
    fn differing_duplicate_units_and_rates_are_duplicate_names() {
        let d = |src: &str| -> Vec<_> {
            doc_of(src)
                .diags
                .iter()
                .map(|d| (d.line, d.col, d.code.clone(), d.msg.clone(), d.hint.clone()))
                .collect()
        };
        let first = Some("first declared on line 1".to_string());
        assert_eq!(
            d("unit dozen = 12\nunit dozen = 13"),
            [(
                1,
                5,
                "duplicate-name".into(),
                "unit `dozen` is already declared differently".into(),
                first.clone()
            )]
        );
        assert_eq!(
            d("rate EUR = 1.08 USD\nrate EUR = 1.10 USD"),
            [(
                1,
                5,
                "duplicate-name".into(),
                "rate EUR is already declared as 1.08 USD".into(),
                first
            )]
        );
        assert!(d("rate EUR = 1.08 USD\nrate EUR = 1.08 USD\nunit u = 2\nunit u = 2").is_empty());
        // The first rate as written, not as displayed.
        assert_eq!(
            d("rate EUR = 1.0800001 USD\nrate EUR = 1.0800002 USD")[0].3,
            "rate EUR is already declared as 1.0800001 USD"
        );
    }

    #[test]
    fn an_indented_comment_line_after_a_declaration_is_a_comment() {
        assert!(diags_of("x = 1\n    # about x\ny = 2").is_empty());
        assert!(diags_of("x = 1\n\n  # about x\n\ny = 2").is_empty());
        assert_eq!(extents(&doc_of("x = 1\n    # about x\ny = 2"))[0].1, [0]);
    }

    #[test]
    fn a_keyword_glued_to_what_follows_is_no_table_or_grid() {
        // Fuzz: `grid:x` panicked looking for the grid's name.
        for src in ["grid:x\n  A1: 1", "table:x\n| a |", "grid(x)", "table[1]"] {
            let doc = doc_of(src);
            assert!(doc.tables.is_empty() && doc.grids.is_empty(), "{src}");
        }
    }

    #[test]
    fn unit_and_rate_lines_are_read_once_in_one_pass() {
        // Each `rate (` line used to join every line after it: 20,000 of
        // them took 95 s.
        for kw in ["rate (", "unit ["] {
            let src = format!("{kw}\n").repeat(20_000);
            let start = std::time::Instant::now();
            let doc = doc_of(&src);
            assert!(start.elapsed() < std::time::Duration::from_secs(5), "{kw}");
            assert!(!doc.diags.is_empty());
        }
        // A column-0 `rate (2)]` inside an open bracket is part of the value,
        // not also a rate declaration.
        let doc = doc_of("fn rate(x) = x * 2\nx = [1,\nrate (2)]");
        assert!(doc.diags.is_empty(), "{:?}", doc.diags);
    }

    #[test]
    fn an_indented_declaration_is_unexpected_indentation_not_a_continuation() {
        let stray = |line| {
            (
                line,
                0,
                "parse".to_string(),
                "unexpected indentation".to_string(),
            )
        };
        assert_eq!(diags_of("unit seat\n\n    x = 1\ny = 2 seat"), [stray(2)]);
        assert_eq!(diags_of("x = 1\n\n    y = 2"), [stray(2)]);
        assert_eq!(diags_of("cac = 180\n\n   = 180\nz = cac"), [stray(2)]);
        assert_eq!(
            diags_of("x = (1 +\n  fn f(a) = a"),
            [(0, 4, "parse".into(), "unclosed `(`".into()), stray(1)]
        );
        // `name ==` is a comparison, not a declaration.
        assert!(diags_of("x =\n    y == 2\ny = 2").is_empty());
    }

    #[test]
    fn a_quoted_cell_with_an_unknown_escape_is_a_parse_error() {
        let doc =
            doc_of("table t\n| a | b | c |\n| - | - | - |\n| \"x\\qy\" | C:\\temp | \"\\u{zz}\" |");
        let cell = |c: usize| match &doc.tables[0].rows[0][c].content {
            CellContent::Lit(v) => v.clone(),
            other => panic!("{other:?}"),
        };
        match cell(0) {
            Value::Error(e) => {
                assert_eq!((e.code, e.msg.as_str()), ("parse", "unknown escape `\\q`"))
            }
            v => panic!("{v:?}"),
        }
        assert!(matches!(cell(1), Value::Text(t) if &*t == "C:\\temp"));
        assert!(matches!(cell(2), Value::Error(e) if e.msg.starts_with("invalid escape")));
    }

    #[test]
    fn a_differing_duplicate_unit_is_reported_at_the_later_line() {
        let doc = doc_of("unit a = 2 b\nunit a = 3\nunit b = 1\nx = 1 a to b");
        let d: Vec<_> = doc
            .diags
            .iter()
            .map(|d| (d.line, d.col, d.code.as_str(), d.hint.clone()))
            .collect();
        assert_eq!(
            d,
            [(
                1,
                5,
                "duplicate-name",
                Some("first declared on line 1".into())
            )]
        );
        assert_eq!(doc.reg.def("a").factor, crate::num::int(2));
    }

    fn diags_of(src: &str) -> Vec<(usize, usize, String, String)> {
        doc_of(src)
            .diags
            .iter()
            .map(|d| (d.line, d.col, d.code.clone(), d.msg.clone()))
            .collect()
    }

    #[test]
    fn unit_or_rate_followed_by_something_other_than_a_name_says_so() {
        for (src, col, kw) in [
            ("unit 5x = 1", 5, "unit"),
            ("rate 1.08", 5, "rate"),
            ("rate% EUR = 1.08 USD", 4, "rate"),
            ("unit \"x\"", 5, "unit"),
        ] {
            let d = diags_of(src);
            assert_eq!(
                d,
                [(
                    0,
                    col,
                    "parse".into(),
                    format!("expected a name after `{kw}`")
                )],
                "{src}"
            );
        }
        assert!(diags_of("rate = 5%").is_empty());
        assert!(diags_of("unit = 3").is_empty());
    }

    #[test]
    fn a_parameter_twice_is_a_duplicate_name() {
        let d = diags_of("fn f(\u{ff58}, x) = x");
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(
            (d[0].1, d[0].2.as_str(), d[0].3.as_str()),
            (10, "duplicate-name", "parameter `x` appears twice in `f`")
        );
    }

    #[test]
    fn a_function_named_like_a_built_in_one_is_a_duplicate_name() {
        // Built-in functions are case-insensitive: `abs` and `Sum` are ABS
        // and SUM wherever they are called.
        for (src, msg) in [
            (
                "fn abs(x) = x",
                "`abs` conflicts with the built-in function `ABS`",
            ),
            (
                "fn Sum(x) = x",
                "`Sum` conflicts with the built-in function `SUM`",
            ),
        ] {
            let d = diags_of(src);
            assert_eq!(d.len(), 1, "{d:?}");
            assert_eq!(
                (d[0].1, d[0].2.as_str(), d[0].3.as_str()),
                (3, "duplicate-name", msg)
            );
        }
        assert!(diags_of("fn absolute(x) = x").is_empty());
    }

    #[test]
    fn a_lone_carriage_return_in_a_string_is_one_error() {
        let d = diags_of("s = \"a\rb\"");
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!((d[0].1, d[0].2.as_str()), (6, "parse"));
        assert!(d[0].3.starts_with("U+000D CARRIAGE RETURN"), "{d:?}");
    }

    #[test]
    fn characters_that_reorder_break_or_hide_text_are_errors_anywhere() {
        let rlo = "U+202E RIGHT-TO-LEFT OVERRIDE can make code display differently than it runs";
        for (src, line, col) in [
            ("# note \u{202e} here\nx = 1", 0, 7),
            ("## Head\u{202e}\nx = 1", 0, 7),
            ("x = 1 # \u{202e}", 0, 8),
            ("x = \"a\u{202e}\"", 0, 6),
            ("table t\n| a |\n|---|\n| b\u{202e} |", 3, 3),
            ("table t\n| a |\n| 1 | # \u{202e}", 2, 8),
            ("  \u{202e}", 0, 2),
        ] {
            let d = diags_of(src);
            let want = (line, col, "parse".to_string(), rlo.to_string());
            assert_eq!(
                d.iter().filter(|x| **x == want).count(),
                1,
                "{src:?}: {d:?}"
            );
        }
    }

    #[test]
    fn invisible_characters_in_text_warn_once_per_declaration_or_column() {
        let warned = |src: &str| -> Vec<(usize, usize)> {
            doc_of(src)
                .diags
                .iter()
                .filter(|d| d.code == "invisible-text")
                .map(|d| (d.line, d.col))
                .collect()
        };
        let msg = &doc_of("s = \"admin\u{200b}\"").diags[0];
        assert_eq!(
            (msg.sev, msg.msg.as_str(), msg.name.as_deref()),
            (
                Sev::Warning,
                "text contains U+200B ZERO WIDTH SPACE, which is invisible",
                Some("s")
            )
        );
        assert_eq!(
            msg.hint.as_deref(),
            Some("if it is meant to be there, write it as `\\u{200b}`")
        );
        assert_eq!(warned("s = \"a\u{200b}\" & \"\u{2060}\""), [(0, 6)]);
        assert_eq!(warned("# a\u{200b}\ns = 1 # \u{200b}"), []);
        assert_eq!(
            warned("t = \"\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{2764}\u{fe0f}\""),
            []
        );
        assert_eq!(warned("t = \"\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}\""), []);
        // Outside an emoji a joiner or a selector is just invisible.
        assert_eq!(warned("s = \"admin\u{200d}\""), [(0, 10)]);
        assert_eq!(warned("s = \"admin\u{fe0f}\""), [(0, 10)]);
        assert_eq!(warned("fn f(x) = x & \"\u{200b}\""), [(0, 15)]);
        assert_eq!(
            warned("table t\n| a | b = \"\u{200b}\" |\n|---|---|\n| x\u{200b} | |\n| \"\u{200b}\" | |\n| = \"\u{200b}\" | |"),
            [(1, 11), (3, 3)]
        );
        assert_eq!(
            warned("grid g\n  A1: x\u{200b}\n  A2: = \"\u{200b}\""),
            [(1, 7)]
        );
    }

    #[test]
    fn table_grid_and_column_names_are_their_nfkc_form() {
        let doc = doc_of("table \u{ff54}\u{ff42}\n| \u{ff50}rice | x\u{b2} = \u{ff50}rice |\n| 1 | |\ngrid \u{1d454}\n  A1: 1");
        assert!(doc.diags.is_empty(), "{:?}", doc.diags);
        let t = &doc.tables[doc.table_idx["tb"]];
        let names: Vec<&str> = t.cols.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["price", "x2"]);
        assert!(doc.grid_idx.contains_key("g"));
        let d = diags_of("table t\n| a\u{200b}b |\n| 1 |");
        assert_eq!((d[0].0, d[0].1), (1, 3), "{d:?}");
        assert!(
            d[0].3.starts_with("U+200B ZERO WIDTH SPACE is invisible"),
            "{d:?}"
        );
        let d = diags_of("table t\n| \u{ff54}\u{ff4f} |\n| 1 |");
        assert!(d[0].3.contains("looks like the keyword `to`"), "{d:?}");
    }

    #[test]
    fn every_declared_name_is_recorded_where_it_is_written() {
        use NameKind::*;
        let doc = doc_of(
            "unit seat\n\
             \u{ff50}rice = 1\n\
             fn f(a, \u{3b2}) = a\n\
             table t\n| Total | \u{ff58}: USD |\n| 1 | 2 |\n\
             grid g\n  A1: 1",
        );
        let mut sites: Vec<(&str, NameKind, usize, usize, usize)> = doc
            .names
            .iter()
            .map(|s| (s.name.as_str(), s.kind, s.line, s.col, s.len))
            .collect();
        sites.sort_by_key(|s| (s.2, s.3));
        assert_eq!(
            sites,
            [
                ("seat", Unit, 0, 5, 4),
                ("price", Value, 1, 0, 7),
                ("f", Function, 2, 3, 1),
                ("a", Param(2), 2, 5, 1),
                ("\u{3b2}", Param(2), 2, 8, 2),
                ("t", Table, 3, 6, 1),
                ("Total", Column(0), 4, 2, 5),
                ("x", Column(0), 4, 10, 3),
                ("g", Grid, 6, 5, 1),
            ]
        );
    }

    const ML: &str =
        "# vinex 0.1\na = 2 * 1  # => 2\nb = (2 +\n  3)  # => 5\nlonger_name = a + b  # => 7\n";

    #[test]
    fn the_layout_records_a_declarations_lines_and_its_annotation() {
        let doc = doc_of(ML);
        let b = &doc.layout.decls[1];
        assert_eq!(
            (b.first, b.last, b.name, b.eq, b.annot),
            (2, 3, 1, 3, Some(6))
        );
    }

    #[test]
    fn the_layout_records_a_tables_lines_and_its_separators_alignment() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pricing.vx"
        ))
        .unwrap();
        let doc = doc_of(&text);
        let t = &doc.layout.tables[0];
        assert_eq!(
            (t.head, t.header, t.rows.clone()),
            (19, 20, vec![22, 23, 24])
        );
        use Align::*;
        let sep = (21, vec![(Plain, 4), (Right, 5), (Right, 21), (Right, 24)]);
        assert_eq!(t.sep, Some(sep));
    }

    #[test]
    fn a_compact_separator_counts_its_dashes_and_colons() {
        let doc = doc_of("table t\n|a|b|\n|---|---:|\n|1|2|\n");
        let sep = doc.layout.tables[0].sep.clone();
        assert_eq!(sep, Some((2, vec![(Align::Plain, 3), (Align::Right, 4)])));
    }

    #[test]
    fn the_layout_records_a_grids_cell_lines_in_runs() {
        let doc = doc_of(
            "grid g\n  A1: 1\n  A2: = A1 * 2  # => 2\n  # note\n  A3: = A2 + 1  # => 3\n\n  B1: = A3  # => 3\nx = 1\n",
        );
        let g = &doc.layout.grids[0];
        let runs = vec![
            vec![(1, None), (2, Some(16)), (4, Some(16))],
            vec![(6, Some(12))],
        ];
        assert_eq!((g.head, g.runs.clone()), (0, runs));
    }

    #[test]
    fn the_layout_records_declarations_the_document_refuses() {
        let doc = doc_of(
            "x = 1\nx = 2\ntable t\n| a |\ntable t\n| b |\ngrid g\n  A1: 1\ngrid g\n  A1: 2\n",
        );
        let l = &doc.layout;
        assert_eq!((l.decls.len(), l.tables.len(), l.grids.len()), (2, 2, 2));
        assert_eq!(
            (doc.values.len(), doc.tables.len(), doc.grids.len()),
            (1, 1, 1)
        );
    }
}
