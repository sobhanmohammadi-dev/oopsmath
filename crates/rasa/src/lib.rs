//! Rasa: the small rule language of the rulebook.
//!
//! Rasa is a standalone crate with no dependency on the game. A rule is one `if` statement:
//!
//! ```text
//! if block.getid(62, 82, 12).lowers() == "grass": block.destroy([0, 0, 10], [0, 0, 0])
//! ```
//!
//! The crate gives:
//!
//! - [`parse`]: text to a [`Program`];
//! - [`Program::check`]: evaluates the condition of a rule against a [`Host`] (the game);
//! - [`Program::run_actions`]: runs the actions of a rule against a [`Host`];
//! - [`Rule`]: one editable, serialisable rule of the rulebook.
//!
//! The game plugs itself in through [`Host`]: every call of a condition asks a query, and every
//! call of an action does something. The full language is documented in
//! `docs/reference/rasa.md`.

mod ast;
mod error;
mod lexer;
mod parser;
pub mod rule;
mod runtime;
mod value;

pub use ast::{BinaryOp, Expr, Program, UnaryOp};
pub use error::{ParseError, RasaError, RuntimeError};
pub use parser::parse;
pub use rule::{sanitize_rules, Rule};
pub use runtime::Host;
pub use value::Value;

/// The longest source of a rule, in characters.
pub const MAX_SOURCE_LENGTH: usize = 4000;
/// The longest name of a rule, in characters.
pub const MAX_NAME_LENGTH: usize = 120;
/// The most rules a rulebook holds.
pub const MAX_RULES: usize = 256;
