use crate::units::Unit;
use crate::value::Num;
use std::rc::Rc;

/// Byte span within a declaration's source text.
pub type Span = (usize, usize);

/// The columns of the table a node is, when known (§7.4's nested brackets).
pub type ColsOf<'a> = dyn Fn(NodeId) -> Option<Rc<Vec<String>>> + 'a;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Cat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl BinOp {
    pub fn is_compare(self) -> bool {
        matches!(
            self,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        )
    }
}

/// A node's index in its expression's arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeId(u32);

impl NodeId {
    pub fn index(self) -> usize {
        self.0 as usize
    }

    /// The node at `i` in an expression's arena (`i` below its length).
    pub fn from_index(i: usize) -> NodeId {
        NodeId(u32::try_from(i).expect("fewer than 2^32 nodes"))
    }
}

/// A node's span, stored compactly (declarations are far below 4 GB).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sp(u32, u32);

impl From<Span> for Sp {
    fn from((a, b): Span) -> Sp {
        let c = |x: usize| u32::try_from(x).unwrap_or(u32::MAX);
        Sp(c(a), c(b))
    }
}

impl Sp {
    pub fn get(self) -> Span {
        (self.0 as usize, self.1 as usize)
    }
}

/// A function call's name and arguments.
#[derive(Clone, Debug)]
pub struct Call {
    pub name: String,
    pub args: Vec<NodeId>,
}

/// `B1:B3` inside a grid, or `grid.B1:B3`.
#[derive(Clone, Debug)]
pub struct Range {
    pub grid: Option<NodeId>,
    pub from: String,
    pub to: String,
}

/// One node of an expression. Children are indices into the same arena, so
/// no node owns another: dropping, cloning and printing an expression never
/// recurse, however long its operator chains are. Nodes are 24 bytes (a long
/// chain costs two per operator, and a 50 MB one must fit in the default
/// memory limit): payloads that don't fit are behind a thin pointer and
/// number literals live in the expression's literal table.
#[derive(Clone, Debug)]
// A `Box<String>` or `Box<Vec<_>>` is one pointer wide, where `String`,
// `Vec` and `Box<str>` are two or three: that keeps every node at 24 bytes.
#[allow(clippy::box_collection)]
pub enum Node {
    /// Index into the expression's number literals.
    Num(u32, Sp),
    Str(Box<String>, Sp),
    Bool(bool, Sp),
    Date(i64, Sp),
    Blank(Sp),
    List(Box<Vec<NodeId>>, Sp),
    Name(Box<String>, Sp),
    /// `$name`
    Top(Box<String>, Sp),
    /// `@name`
    At(Box<String>, Sp),
    Neg(NodeId, Sp),
    Not(NodeId, Sp),
    Bin(BinOp, NodeId, NodeId, Sp),
    And(NodeId, NodeId, Sp),
    Or(NodeId, NodeId, Sp),
    Coalesce(NodeId, NodeId, Sp),
    To {
        e: NodeId,
        /// The unit, and where `to` is written: the conversion itself
        /// starts there.
        unit: Box<(Unit, u32)>,
        hint: crate::value::Hint,
        span: Sp,
    },
    Call(Box<Call>, Sp),
    Member(NodeId, Box<String>, Sp),
    Range(Box<Range>, Sp),
    Index(NodeId, NodeId, Sp),
    Where(NodeId, NodeId, Sp),
    /// `t sort by a desc, b`: each key column, descending, and its span.
    Sort(NodeId, Box<Vec<(String, bool, Sp)>>, Sp),
    /// `t select a, b`: each column and its span.
    Select(NodeId, Box<Vec<(String, Sp)>>, Sp),
    Limit(NodeId, NodeId, Sp),
}

impl Node {
    pub fn span(&self) -> Span {
        match self {
            Node::To { span: s, .. }
            | Node::Num(_, s)
            | Node::Str(_, s)
            | Node::Bool(_, s)
            | Node::Date(_, s)
            | Node::Blank(s)
            | Node::List(_, s)
            | Node::Name(_, s)
            | Node::Top(_, s)
            | Node::At(_, s)
            | Node::Neg(_, s)
            | Node::Not(_, s)
            | Node::Bin(_, _, _, s)
            | Node::And(_, _, s)
            | Node::Or(_, _, s)
            | Node::Coalesce(_, _, s)
            | Node::Call(_, s)
            | Node::Member(_, _, s)
            | Node::Range(_, s)
            | Node::Index(_, _, s)
            | Node::Where(_, _, s)
            | Node::Sort(_, _, s)
            | Node::Select(_, _, s)
            | Node::Limit(_, _, s) => s.get(),
        }
    }

    /// The node's children, in evaluation order.
    pub fn children(&self) -> Vec<NodeId> {
        match self {
            Node::Num(..)
            | Node::Str(..)
            | Node::Bool(..)
            | Node::Date(..)
            | Node::Blank(_)
            | Node::Name(..)
            | Node::Top(..)
            | Node::At(..) => vec![],
            Node::List(items, _) => (**items).clone(),
            Node::Call(c, _) => c.args.clone(),
            Node::Neg(a, _)
            | Node::Not(a, _)
            | Node::To { e: a, .. }
            | Node::Member(a, _, _)
            | Node::Sort(a, _, _)
            | Node::Select(a, _, _) => vec![*a],
            Node::Range(r, _) => r.grid.iter().copied().collect(),
            Node::Bin(_, a, b, _)
            | Node::And(a, b, _)
            | Node::Or(a, b, _)
            | Node::Coalesce(a, b, _)
            | Node::Index(a, b, _)
            | Node::Where(a, b, _)
            | Node::Limit(a, b, _) => vec![*a, *b],
        }
    }
}

/// A parsed expression: an arena of nodes, children before their parents,
/// its number literals, and the root.
#[derive(Clone, Debug)]
pub struct Expr {
    nodes: Vec<Node>,
    /// Number literals, each stored once per expression however often it
    /// appears, and shared with the values evaluating it makes.
    nums: Vec<Rc<Num>>,
    /// The number literals whose unit converts between calendar and fixed
    /// time (`20 days/month`), with the units: reading one warns (§8.3).
    conventions: Vec<(u32, (String, String))>,
    root: NodeId,
    /// `select` and `sort by` nodes whose list a `,` ended because they are
    /// in arguments, before a name (§9.6).
    cut: Vec<NodeId>,
}

impl std::ops::Index<NodeId> for Expr {
    type Output = Node;
    fn index(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }
}

/// Builds an expression's arena; the parser's only way to make nodes.
#[derive(Default)]
pub struct Builder {
    nodes: Vec<Node>,
    nums: Vec<Rc<Num>>,
    conventions: Vec<(u32, (String, String))>,
    /// Literal by the text it was written as (number, then units).
    num_idx: std::collections::HashMap<String, u32>,
    cut: Vec<NodeId>,
}

impl Builder {
    pub fn add(&mut self, n: Node) -> NodeId {
        let id = NodeId(u32::try_from(self.nodes.len()).expect("fewer than 2^32 nodes"));
        self.nodes.push(n);
        id
    }

    /// A number literal written as `key`, built by `make` the first time.
    pub fn num<E>(
        &mut self,
        key: &str,
        span: Span,
        make: impl FnOnce() -> Result<(Rc<Num>, Option<(String, String)>), E>,
    ) -> Result<NodeId, E> {
        let k = match self.num_idx.get(key) {
            Some(&k) => k,
            None => {
                let k = u32::try_from(self.nums.len()).expect("fewer than 2^32 literals");
                let (n, pair) = make()?;
                self.nums.push(n);
                if let Some(pair) = pair {
                    self.conventions.push((k, pair));
                }
                self.num_idx.insert(key.to_string(), k);
                k
            }
        };
        Ok(self.add(Node::Num(k, span.into())))
    }

    pub fn span(&self, id: NodeId) -> Span {
        self.nodes[id.index()].span()
    }

    pub fn finish(mut self, root: NodeId) -> Expr {
        self.nodes.shrink_to_fit();
        Expr {
            nodes: self.nodes,
            nums: self.nums,
            conventions: self.conventions,
            root,
            cut: self.cut,
        }
    }

    /// Notes that a `,` ended `select` or `sort by` node `id`'s list.
    pub fn cut(&mut self, id: NodeId) {
        self.cut.push(id);
    }
}

impl Expr {
    /// A `,` in arguments ended `select` or `sort by` node `id`'s list
    /// before a name.
    pub fn is_cut(&self, id: NodeId) -> bool {
        self.cut.contains(&id)
    }

    /// The number literal of a `Num` node.
    pub fn num(&self, k: u32) -> &Rc<Num> {
        &self.nums[k as usize]
    }

    /// The calendar and fixed units a literal expression's number converts
    /// between (`20 days/month`, `-20 days/month`), if it does (§8.3).
    pub fn literal_convention(&self) -> Option<&(String, String)> {
        self.conventions.first().map(|(_, p)| p)
    }

    /// The calendar and fixed units literal `k`'s unit converts between,
    /// if it does (§8.3).
    pub fn num_convention(&self, k: u32) -> Option<&(String, String)> {
        if self.conventions.is_empty() {
            return None;
        }
        self.conventions
            .iter()
            .find(|(i, _)| *i == k)
            .map(|(_, p)| p)
    }

    /// How many distinct number literals the expression holds.
    pub fn literal_count(&self) -> usize {
        self.nums.len()
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    /// How many nodes the expression has.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn root_node(&self) -> &Node {
        &self[self.root]
    }

    pub fn span(&self) -> Span {
        self.root_node().span()
    }

    /// The nodes of the expression, from its root, parents first.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> + '_ {
        self.reachable(self.root)
    }

    /// The nodes reachable from `id` (itself included), parents first.
    fn reachable(&self, id: NodeId) -> impl Iterator<Item = &Node> + '_ {
        let mut stack = vec![id];
        std::iter::from_fn(move || {
            let n = &self[stack.pop()?];
            let mut kids = n.children();
            kids.reverse();
            stack.extend(kids);
            Some(n)
        })
    }

    /// A single literal (possibly negated): not annotated by `calc`.
    pub fn is_literal(&self) -> bool {
        match self.root_node() {
            Node::Num(..) | Node::Str(..) | Node::Bool(..) | Node::Date(..) | Node::Blank(_) => {
                true
            }
            Node::Neg(e, _) => matches!(self[*e], Node::Num(..)),
            _ => false,
        }
    }

    /// A literal input (§11.1): a literal, possibly negated, or a list of
    /// them. `calc` doesn't annotate it.
    pub fn is_literal_input(&self) -> bool {
        self.reachable(self.root).all(|n| match n {
            Node::Num(..)
            | Node::Str(..)
            | Node::Bool(..)
            | Node::Date(..)
            | Node::Blank(_)
            | Node::List(..) => true,
            Node::Neg(e, _) => matches!(self[*e], Node::Num(..)),
            _ => false,
        })
    }

    /// Literals and operators only: an input (§6.1).
    pub fn is_constant(&self) -> bool {
        self.reachable(self.root).all(|n| {
            matches!(
                n,
                Node::Num(..)
                    | Node::Str(..)
                    | Node::Bool(..)
                    | Node::Date(..)
                    | Node::Blank(_)
                    | Node::List(..)
                    | Node::Neg(..)
                    | Node::Not(..)
                    | Node::To { .. }
                    | Node::Bin(..)
                    | Node::And(..)
                    | Node::Or(..)
                    | Node::Coalesce(..)
            )
        })
    }

    /// The names and the functions the expression refers to (not member or
    /// column names after `.`, `sort` or `select`).
    pub fn names(&self) -> (Vec<&str>, Vec<&str>) {
        let mut out = Vec::new();
        let mut fns = Vec::new();
        for n in self.reachable(self.root) {
            match n {
                Node::Name(n, _) | Node::Top(n, _) | Node::At(n, _) => out.push(n.as_str()),
                Node::Call(c, _) => fns.push(c.name.as_str()),
                _ => {}
            }
        }
        (out, fns)
    }

    /// The operands of the comparison inside node `id` written at `at`.
    pub fn comparison_at(&self, id: NodeId, at: Span) -> Option<(NodeId, NodeId)> {
        self.reachable(id).find_map(|n| match n {
            Node::Bin(op, a, b, s) if op.is_compare() && s.get() == at => Some((*a, *b)),
            _ => None,
        })
    }

    /// Where the bare name `name` is written inside node `id`, except as the
    /// left side of `??` (already given a default).
    pub fn name_spans(&self, id: NodeId, name: &str) -> Vec<Span> {
        let defaulted: Vec<Span> = self
            .reachable(id)
            .filter_map(|n| match n {
                Node::Coalesce(a, _, _) => Some(self[*a].span()),
                _ => None,
            })
            .collect();
        let mut spans: Vec<Span> = self
            .reachable(id)
            .filter_map(|n| match n {
                Node::Name(n, sp) if n.as_str() == name && !defaulted.contains(&sp.get()) => {
                    Some(sp.get())
                }
                _ => None,
            })
            .collect();
        spans.sort_unstable();
        spans
    }

    /// The row conditions (of `where` and `t[pred]`) inside node `id`.
    pub fn inner_predicates(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.reachable(id).filter_map(|n| match n {
            Node::Where(_, p, _) => Some(*p),
            Node::Index(_, p, _) if self.may_be_condition(*p) => Some(*p),
            _ => None,
        })
    }

    /// The bare names in the bracket `id` of `t[…]`, outside the row
    /// conditions nested in it: the bracket is a row condition when one of
    /// them is a column of `t` (§7.4), otherwise a row index. A nested
    /// `u[…]` is a row index, and its bracket's names count, when
    /// `cols_of(u)` gives `u`'s columns and the bracket names none of them;
    /// when `u` isn't known (`None`), it is taken as a condition.
    pub fn bracket_names_with(&self, id: NodeId, cols_of: &ColsOf) -> Vec<&str> {
        enum Step {
            Enter(NodeId),
            /// A nested bracket starts: its names begin here in `out`.
            Mark,
            /// A nested bracket ended: a condition of a table with these
            /// columns keeps its names.
            Decide(Rc<Vec<String>>),
        }
        // Each node's names end up together at the end of `out`, so a
        // nested bracket's are `out[start..]` when it ends: one walk, each
        // name tested once per bracket it is in (at most 256, §7).
        let mut out = Vec::new();
        let mut starts = Vec::new();
        let mut stack = vec![Step::Enter(id)];
        while let Some(step) = stack.pop() {
            match step {
                Step::Enter(n) => match &self[n] {
                    Node::Name(name, _) => out.push(name.as_str()),
                    // A nested condition's names are its own rows' first.
                    Node::Where(a, ..) => stack.push(Step::Enter(*a)),
                    Node::Index(a, i, _) => {
                        stack.push(Step::Enter(*a));
                        if let Some(cols) = cols_of(*a) {
                            stack.extend([Step::Decide(cols), Step::Enter(*i), Step::Mark]);
                        }
                    }
                    node => stack.extend(node.children().into_iter().map(Step::Enter)),
                },
                Step::Mark => starts.push(out.len()),
                Step::Decide(cols) => {
                    let start = starts.pop().expect("marked");
                    if out[start..].iter().any(|n| cols.iter().any(|c| c == n)) {
                        out.truncate(start);
                    }
                }
            }
        }
        out
    }

    /// The bare names of bracket `id`, nested brackets taken as conditions.
    pub fn bracket_names(&self, id: NodeId) -> Vec<&str> {
        self.bracket_names_with(id, &|_| None)
    }

    /// Whether `t[id]` is a row condition, `t` having columns `cols`.
    pub fn is_condition<S: AsRef<str>>(&self, id: NodeId, cols: &[S]) -> bool {
        self.is_condition_with(id, cols, &|_| None)
    }

    /// [`Expr::is_condition`], knowing nested tables' columns (see
    /// [`Expr::bracket_names_with`]).
    pub fn is_condition_with<S: AsRef<str>>(
        &self,
        id: NodeId,
        cols: &[S],
        cols_of: &ColsOf,
    ) -> bool {
        self.bracket_names_with(id, cols_of)
            .into_iter()
            .any(|n| cols.iter().any(|c| c.as_ref() == n))
    }

    /// Whether `t[id]` may be a row condition: it names something that a
    /// table could have as a column, nested row indexes included. Decided
    /// when `t` is known.
    pub fn may_be_condition(&self, id: NodeId) -> bool {
        let none = Rc::new(Vec::new());
        !self
            .bracket_names_with(id, &|_| Some(none.clone()))
            .is_empty()
    }
}

#[cfg(test)]
mod tests {
    use crate::parser::parse_expression;
    use crate::units::Registry;

    #[test]
    fn nodes_are_small() {
        // A long chain costs about two nodes per operator (design §7).
        assert!(std::mem::size_of::<super::Node>() <= 24);
    }

    #[test]
    fn identical_number_literals_are_stored_once() {
        let reg = Registry::new();
        let e = parse_expression("1 + 1 + 2 USD + 2 USD + 2 + 1%", &reg).unwrap();
        assert_eq!(e.literal_count(), 4);
    }

    #[test]
    fn names_lists_every_name_and_function_an_expression_refers_to() {
        let reg = Registry::new();
        let e = parse_expression("SUM(t.a) + price * $k - f(x, [y]) to USD", &reg).unwrap();
        let (mut names, mut fns) = e.names();
        names.sort_unstable();
        fns.sort_unstable();
        assert_eq!(names, ["k", "price", "t", "x", "y"]);
        assert_eq!(fns, ["SUM", "f"]);
    }
}
