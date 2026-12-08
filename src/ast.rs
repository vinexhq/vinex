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

#[derive(Clone, Debug)]
pub enum Expr {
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
    List(Vec<Expr>, Span),
    Name(String, Span),
    /// `$name`
    Top(String, Span),
    Neg(Box<Expr>, Span),
    Not(Box<Expr>, Span),
    Bin(BinOp, Box<Expr>, Box<Expr>, Span),
    And(Box<Expr>, Box<Expr>, Span),
    Or(Box<Expr>, Box<Expr>, Span),
    Coalesce(Box<Expr>, Box<Expr>, Span),
    To {
        e: Box<Expr>,
        unit: Unit,
        pct: bool,
        span: Span,
    },
    Call(String, Vec<Expr>, Span),
    Member(Box<Expr>, String, Span),
    /// `B1:B3` inside a grid, or `grid.B1:B3`.
    Range(Option<Box<Expr>>, String, String, Span),
    Index(Box<Expr>, Box<Expr>, Span),
    Where(Box<Expr>, Box<Expr>, Span),
    Sort(Box<Expr>, Vec<(String, bool)>, Span),
    Select(Box<Expr>, Vec<String>, Span),
    Limit(Box<Expr>, Box<Expr>, Span),
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Num { span, .. } | Expr::To { span, .. } => *span,
            Expr::Str(_, s)
            | Expr::Bool(_, s)
            | Expr::Date(_, s)
            | Expr::Blank(s)
            | Expr::List(_, s)
            | Expr::Name(_, s)
            | Expr::Top(_, s)
            | Expr::Neg(_, s)
            | Expr::Not(_, s)
            | Expr::Bin(_, _, _, s)
            | Expr::And(_, _, s)
            | Expr::Or(_, _, s)
            | Expr::Coalesce(_, _, s)
            | Expr::Call(_, _, s)
            | Expr::Member(_, _, s)
            | Expr::Range(_, _, _, s)
            | Expr::Index(_, _, s)
            | Expr::Where(_, _, s)
            | Expr::Sort(_, _, s)
            | Expr::Select(_, _, s)
            | Expr::Limit(_, _, s) => *s,
        }
    }

    /// A single literal (possibly negated): not annotated by `calc`.
    pub fn is_literal(&self) -> bool {
        match self {
            Expr::Num { .. } | Expr::Str(..) | Expr::Bool(..) | Expr::Date(..) | Expr::Blank(_) => {
                true
            }
            Expr::Neg(e, _) => matches!(**e, Expr::Num { .. }),
            _ => false,
        }
    }

    /// Literals and operators only: an input (§6.1).
    pub fn is_constant(&self) -> bool {
        match self {
            Expr::Num { .. } | Expr::Str(..) | Expr::Bool(..) | Expr::Date(..) | Expr::Blank(_) => {
                true
            }
            Expr::List(items, _) => items.iter().all(|e| e.is_constant()),
            Expr::Neg(e, _) | Expr::Not(e, _) => e.is_constant(),
            Expr::To { e, .. } => e.is_constant(),
            Expr::Bin(_, a, b, _)
            | Expr::And(a, b, _)
            | Expr::Or(a, b, _)
            | Expr::Coalesce(a, b, _) => a.is_constant() && b.is_constant(),
            _ => false,
        }
    }

    /// Predicate-shaped index expressions select rows (`t[plan == "pro"]`).
    pub fn is_predicate(&self) -> bool {
        match self {
            Expr::Bin(op, ..) => op.is_compare(),
            Expr::And(..) | Expr::Or(..) | Expr::Not(..) | Expr::Bool(..) => true,
            _ => false,
        }
    }
}
