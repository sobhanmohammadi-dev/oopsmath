//! The syntax tree of a rule.

use crate::value::Value;

/// A parsed rule: its condition and the actions it runs when the condition is true.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub condition: Expr,
    pub actions: Vec<Expr>,
}

impl Program {
    /// The names of the calls the actions make, such as `block.destroy`, in order.
    pub fn action_names(&self) -> Vec<&str> {
        self.actions
            .iter()
            .filter_map(|action| match action {
                Expr::Call { target, name, .. } => {
                    let namespace = match target.as_ref() {
                        Expr::Ident(namespace) => Some(namespace.as_str()),
                        _ => None,
                    };
                    Some(namespace.map_or(name.as_str(), |_| name.as_str()))
                }
                _ => None,
            })
            .collect()
    }
}

/// An expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Literal(Value),
    Ident(String),
    List(Vec<Expr>),
    Map(Vec<(String, Expr)>),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// A call: a function (`block.getid(1, 2, 3)`) or a method on the result of one
    /// (`block.getid(1, 2, 3).lowers()`).
    Call {
        target: Box<Expr>,
        name: String,
        args: Vec<Expr>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Negate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
}
