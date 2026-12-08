use crate::num::R;
use crate::units::Unit;

/// Byte span within a declaration's source text.
pub type Span = (usize, usize);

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
}

/// One node of an expression. Children are indices into the same arena, so
/// no node owns another: dropping, cloning and printing an expression never
/// recurse, however long its operator chains are.
#[derive(Clone, Debug)]
pub enum Node {
    Num {
        v: R,
        unit: Unit,
        pct: bool,
        span: Span,
    },
    Str(String, Span),
    Bool(bool, Span),
    Date(i64, Span),
    Blank(Span),
    List(Vec<NodeId>, Span),
    Name(String, Span),
    /// `$name`
    Top(String, Span),
    Neg(NodeId, Span),
    Not(NodeId, Span),
    Bin(BinOp, NodeId, NodeId, Span),
    And(NodeId, NodeId, Span),
    Or(NodeId, NodeId, Span),
    Coalesce(NodeId, NodeId, Span),
    To {
        e: NodeId,
        unit: Unit,
        pct: bool,
        span: Span,
    },
    Call(String, Vec<NodeId>, Span),
    Member(NodeId, String, Span),
    /// `B1:B3` inside a grid, or `grid.B1:B3`.
    Range(Option<NodeId>, String, String, Span),
    Index(NodeId, NodeId, Span),
    Where(NodeId, NodeId, Span),
    Sort(NodeId, Vec<(String, bool)>, Span),
    Select(NodeId, Vec<String>, Span),
    Limit(NodeId, NodeId, Span),
}

impl Node {
    pub fn span(&self) -> Span {
        match self {
            Node::Num { span, .. } | Node::To { span, .. } => *span,
            Node::Str(_, s)
            | Node::Bool(_, s)
            | Node::Date(_, s)
            | Node::Blank(s)
            | Node::List(_, s)
            | Node::Name(_, s)
            | Node::Top(_, s)
            | Node::Neg(_, s)
            | Node::Not(_, s)
            | Node::Bin(_, _, _, s)
            | Node::And(_, _, s)
            | Node::Or(_, _, s)
            | Node::Coalesce(_, _, s)
            | Node::Call(_, _, s)
            | Node::Member(_, _, s)
            | Node::Range(_, _, _, s)
            | Node::Index(_, _, s)
            | Node::Where(_, _, s)
            | Node::Sort(_, _, s)
            | Node::Select(_, _, s)
            | Node::Limit(_, _, s) => *s,
        }
    }

    /// The node's children, in evaluation order.
    pub fn children(&self) -> Vec<NodeId> {
        match self {
            Node::Num { .. }
            | Node::Str(..)
            | Node::Bool(..)
            | Node::Date(..)
            | Node::Blank(_)
            | Node::Name(..)
            | Node::Top(..) => vec![],
            Node::List(items, _) | Node::Call(_, items, _) => items.clone(),
            Node::Neg(a, _)
            | Node::Not(a, _)
            | Node::To { e: a, .. }
            | Node::Member(a, _, _)
            | Node::Sort(a, _, _)
            | Node::Select(a, _, _) => vec![*a],
            Node::Range(a, _, _, _) => a.iter().copied().collect(),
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
/// and the root.
#[derive(Clone, Debug)]
pub struct Expr {
    nodes: Vec<Node>,
    root: NodeId,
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
}

impl Builder {
    pub fn add(&mut self, n: Node) -> NodeId {
        let id = NodeId(u32::try_from(self.nodes.len()).expect("fewer than 2^32 nodes"));
        self.nodes.push(n);
        id
    }

    pub fn span(&self, id: NodeId) -> Span {
        self.nodes[id.index()].span()
    }

    pub fn finish(self, root: NodeId) -> Expr {
        Expr {
            nodes: self.nodes,
            root,
        }
    }
}

impl Expr {
    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn root_node(&self) -> &Node {
        &self[self.root]
    }

    pub fn span(&self) -> Span {
        self.root_node().span()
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
            Node::Num { .. } | Node::Str(..) | Node::Bool(..) | Node::Date(..) | Node::Blank(_) => {
                true
            }
            Node::Neg(e, _) => matches!(self[*e], Node::Num { .. }),
            _ => false,
        }
    }

    /// Literals and operators only: an input (§6.1).
    pub fn is_constant(&self) -> bool {
        self.reachable(self.root).all(|n| {
            matches!(
                n,
                Node::Num { .. }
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
                Node::Name(n, _) | Node::Top(n, _) => out.push(n.as_str()),
                Node::Call(f, _, _) => fns.push(f.as_str()),
                _ => {}
            }
        }
        (out, fns)
    }

    /// Predicate-shaped index expressions select rows (`t[plan == "pro"]`).
    pub fn is_predicate(&self, id: NodeId) -> bool {
        match &self[id] {
            Node::Bin(op, ..) => op.is_compare(),
            Node::And(..) | Node::Or(..) | Node::Not(..) | Node::Bool(..) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::parser::parse_expression;
    use crate::units::Registry;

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
