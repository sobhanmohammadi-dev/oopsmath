//! Evaluates a [`Program`] against a [`Host`].
//!
//! The evaluator itself knows arithmetic, comparisons, `and`/`or`/`not`, and a small set of
//! methods on texts and lists. Every other call goes to the host:
//!
//! - a call in the condition asks [`Host::query`];
//! - a call of an action does [`Host::action`].
//!
//! Each host call gets a `site`: a number that counts the host calls of one check or of one
//! run, from 0, in the order the evaluator walks the tree. It is stable for a rule whose text
//! did not change, and lets the host keep the state of a call across checks (the answer of an
//! input panel, for example).

use crate::ast::{BinaryOp, Expr, Program, UnaryOp};
use crate::error::RuntimeError;
use crate::value::Value;

/// What a rule asks of the game.
pub trait Host {
    /// A question in a condition: `block.getid(1, 2, 3)`, `panel.input({...}, "4")`.
    fn query(&mut self, site: u64, name: &str, args: &[Value]) -> Result<Value, String>;

    /// An action of a rule: `block.destroy([0, 0, 10], [0, 0, 0])`, `panel.big(...)`.
    fn action(&mut self, site: u64, name: &str, args: &[Value]) -> Result<(), String>;
}

impl Program {
    /// Checks the condition of the rule. Panics not on errors: a call the host refuses or a
    /// wrong type is a [`RuntimeError`].
    pub fn check(&self, host: &mut dyn Host) -> Result<bool, RuntimeError> {
        let mut evaluator = Evaluator {
            host,
            sites: 0,
            mode: Mode::Query,
        };
        let value = evaluator.eval(&self.condition)?;
        value.as_bool().ok_or_else(|| {
            RuntimeError::new(format!(
                "the condition must be true or false, not {}",
                value.type_name()
            ))
        })
    }

    /// Runs the actions of the rule, one after the other.
    pub fn run_actions(&self, host: &mut dyn Host) -> Result<(), RuntimeError> {
        let mut evaluator = Evaluator {
            host,
            sites: 0,
            mode: Mode::Action,
        };
        for action in &self.actions {
            evaluator.eval(action)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Query,
    Action,
}

struct Evaluator<'a> {
    host: &'a mut dyn Host,
    sites: u64,
    mode: Mode,
}

/// The methods the evaluator itself knows: `text.lowers()`, `list.length()`, and so on. They
/// never reach the host.
const PURE_METHODS: [&str; 8] = [
    "lowers",
    "uppers",
    "trim",
    "length",
    "contains",
    "starts_with",
    "ends_with",
    "join",
];

impl Evaluator<'_> {
    fn next_site(&mut self) -> u64 {
        let site = self.sites;
        self.sites += 1;
        site
    }

    fn eval(&mut self, expr: &Expr) -> Result<Value, RuntimeError> {
        match expr {
            Expr::Literal(value) => Ok(value.clone()),
            Expr::Ident(name) => Err(RuntimeError::new(format!(
                "{name:?} is not a value: call it, as {name}.getid(...)"
            ))),
            Expr::List(items) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.eval(item)?);
                }
                Ok(Value::List(values))
            }
            Expr::Map(entries) => {
                let mut map = std::collections::BTreeMap::new();
                for (key, expr) in entries {
                    map.insert(key.clone(), self.eval(expr)?);
                }
                Ok(Value::Map(map))
            }
            Expr::Unary { op, expr } => {
                let value = self.eval(expr)?;
                match op {
                    UnaryOp::Not => {
                        value
                            .as_bool()
                            .map(|value| Value::Bool(!value))
                            .ok_or_else(|| {
                                RuntimeError::new(format!(
                                    "\"not\" needs true or false, not {}",
                                    value.type_name()
                                ))
                            })
                    }
                    UnaryOp::Negate => value
                        .as_number()
                        .map(|number| Value::Number(-number))
                        .ok_or_else(|| {
                            RuntimeError::new(format!(
                                "\"-\" needs a number, not {}",
                                value.type_name()
                            ))
                        }),
                }
            }
            Expr::Binary { op, left, right } => self.binary(*op, left, right),
            Expr::Call { target, name, args } => self.call(target, name, args),
        }
    }

    fn binary(&mut self, op: BinaryOp, left: &Expr, right: &Expr) -> Result<Value, RuntimeError> {
        // `and` and `or` stop at the first side that decides
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            let left = self.eval(left)?;
            let left = left.as_bool().ok_or_else(|| {
                RuntimeError::new(format!(
                    "{op:?} needs true or false, not {}",
                    left.type_name()
                ))
            })?;
            if (op == BinaryOp::And && !left) || (op == BinaryOp::Or && left) {
                return Ok(Value::Bool(left));
            }
            let right = self.eval(right)?;
            let right = right.as_bool().ok_or_else(|| {
                RuntimeError::new(format!(
                    "{op:?} needs true or false, not {}",
                    right.type_name()
                ))
            })?;
            return Ok(Value::Bool(right));
        }
        let left = self.eval(left)?;
        let right = self.eval(right)?;
        match op {
            BinaryOp::Equal | BinaryOp::NotEqual => {
                let equal = values_equal(&left, &right);
                Ok(Value::Bool(if op == BinaryOp::Equal {
                    equal
                } else {
                    !equal
                }))
            }
            BinaryOp::Less | BinaryOp::LessEqual | BinaryOp::Greater | BinaryOp::GreaterEqual => {
                let ordering = match (&left, &right) {
                    (Value::Number(a), Value::Number(b)) => a.partial_cmp(b),
                    (Value::Text(a), Value::Text(b)) => Some(a.cmp(b)),
                    _ => {
                        return Err(RuntimeError::new(format!(
                            "{op:?} compares two numbers or two texts, not {} and {}",
                            left.type_name(),
                            right.type_name()
                        )));
                    }
                };
                let Some(ordering) = ordering else {
                    return Ok(Value::Bool(false));
                };
                let result = match op {
                    BinaryOp::Less => ordering.is_lt(),
                    BinaryOp::LessEqual => ordering.is_le(),
                    BinaryOp::Greater => ordering.is_gt(),
                    BinaryOp::GreaterEqual => ordering.is_ge(),
                    _ => unreachable!(),
                };
                Ok(Value::Bool(result))
            }
            BinaryOp::Add => match (&left, &right) {
                (Value::Number(a), Value::Number(b)) => Ok(Value::Number(a + b)),
                (Value::Text(a), Value::Text(b)) => Ok(Value::Text(format!("{a}{b}"))),
                _ => Err(RuntimeError::new(format!(
                    "\"+\" needs two numbers or two texts, not {} and {}",
                    left.type_name(),
                    right.type_name()
                ))),
            },
            BinaryOp::Subtract | BinaryOp::Multiply | BinaryOp::Divide => {
                let (Some(a), Some(b)) = (left.as_number(), right.as_number()) else {
                    return Err(RuntimeError::new(format!(
                        "{op:?} needs two numbers, not {} and {}",
                        left.type_name(),
                        right.type_name()
                    )));
                };
                let value = match op {
                    BinaryOp::Subtract => a - b,
                    BinaryOp::Multiply => a * b,
                    BinaryOp::Divide => {
                        if b == 0.0 {
                            return Err(RuntimeError::new("division by zero"));
                        }
                        a / b
                    }
                    _ => unreachable!(),
                };
                Ok(Value::Number(value))
            }
            BinaryOp::And | BinaryOp::Or => unreachable!(),
        }
    }

    /// Evaluates arguments in query mode: a call inside the arguments of an action asks the
    /// host a question; only the action statement itself does something.
    fn eval_args(&mut self, args: &[Expr]) -> Result<Vec<Value>, RuntimeError> {
        let mode = std::mem::replace(&mut self.mode, Mode::Query);
        let result = args.iter().map(|arg| self.eval(arg)).collect();
        self.mode = mode;
        result
    }

    fn eval_in_query(&mut self, expr: &Expr) -> Result<Value, RuntimeError> {
        let mode = std::mem::replace(&mut self.mode, Mode::Query);
        let result = self.eval(expr);
        self.mode = mode;
        result
    }

    fn call(&mut self, target: &Expr, name: &str, args: &[Expr]) -> Result<Value, RuntimeError> {
        // A method on a value: `block.getid(1, 2, 3).lowers()`
        if PURE_METHODS.contains(&name) && !matches!(target, Expr::Ident(_)) {
            let value = self.eval_in_query(target)?;
            let values = self.eval_args(args)?;
            return pure_method(name, value, &values);
        }
        let Some(qualified) = qualified_name(target, name) else {
            return Err(RuntimeError::new(format!(
                "{name}(...) must be called on a name such as block or panel"
            )));
        };
        let values = self.eval_args(args)?;
        let site = self.next_site();
        match self.mode {
            Mode::Query => self
                .host
                .query(site, &qualified, &values)
                .map_err(RuntimeError::new),
            Mode::Action => {
                self.host
                    .action(site, &qualified, &values)
                    .map_err(RuntimeError::new)?;
                Ok(Value::Bool(true))
            }
        }
    }
}

/// The dotted name of a call: `block.getid`, `dummy.spawn`, or `name` for a bare function.
fn qualified_name(target: &Expr, name: &str) -> Option<String> {
    match target {
        Expr::Ident(namespace) if namespace.is_empty() => Some(name.to_string()),
        Expr::Ident(namespace) => Some(format!("{namespace}.{name}")),
        _ => None,
    }
}

fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a == b,
        _ => left == right,
    }
}

/// Runs a method the evaluator knows without asking the host.
fn pure_method(name: &str, value: Value, args: &[Value]) -> Result<Value, RuntimeError> {
    let no_args = |args: &[Value]| {
        if args.is_empty() {
            Ok(())
        } else {
            Err(RuntimeError::new(format!(
                "{name}() takes no argument, not {}",
                args.len()
            )))
        }
    };
    match name {
        "lowers" => {
            no_args(args)?;
            let text = value.as_text().ok_or_else(|| {
                RuntimeError::new(format!("lowers() needs a text, not {}", value.type_name()))
            })?;
            Ok(Value::Text(text.to_lowercase()))
        }
        "uppers" => {
            no_args(args)?;
            let text = value.as_text().ok_or_else(|| {
                RuntimeError::new(format!("uppers() needs a text, not {}", value.type_name()))
            })?;
            Ok(Value::Text(text.to_uppercase()))
        }
        "trim" => {
            no_args(args)?;
            let text = value.as_text().ok_or_else(|| {
                RuntimeError::new(format!("trim() needs a text, not {}", value.type_name()))
            })?;
            Ok(Value::Text(text.trim().to_string()))
        }
        "length" => {
            no_args(args)?;
            let length = match &value {
                Value::Text(text) => text.chars().count(),
                Value::List(items) => items.len(),
                Value::Map(entries) => entries.len(),
                _ => {
                    return Err(RuntimeError::new(format!(
                        "length() needs a text, a list or a map, not {}",
                        value.type_name()
                    )));
                }
            };
            Ok(Value::Number(length as f64))
        }
        "contains" => {
            if args.len() != 1 {
                return Err(RuntimeError::new("contains() takes one argument"));
            }
            match &value {
                Value::Text(text) => {
                    let needle = args[0]
                        .as_text()
                        .ok_or_else(|| RuntimeError::new("contains() of a text takes a text"))?;
                    Ok(Value::Bool(text.contains(needle)))
                }
                Value::List(items) => Ok(Value::Bool(
                    items.iter().any(|item| values_equal(item, &args[0])),
                )),
                _ => Err(RuntimeError::new(format!(
                    "contains() needs a text or a list, not {}",
                    value.type_name()
                ))),
            }
        }
        "starts_with" | "ends_with" => {
            if args.len() != 1 {
                return Err(RuntimeError::new(format!("{name}() takes one argument")));
            }
            let text = value.as_text().ok_or_else(|| {
                RuntimeError::new(format!("{name}() needs a text, not {}", value.type_name()))
            })?;
            let affix = args[0]
                .as_text()
                .ok_or_else(|| RuntimeError::new(format!("{name}() takes a text")))?;
            Ok(Value::Bool(if name == "starts_with" {
                text.starts_with(affix)
            } else {
                text.ends_with(affix)
            }))
        }
        "join" => {
            if args.len() > 1 {
                return Err(RuntimeError::new("join() takes at most one separator"));
            }
            let items = value.as_list().ok_or_else(|| {
                RuntimeError::new(format!("join() needs a list, not {}", value.type_name()))
            })?;
            let separator = match args.first() {
                Some(separator) => separator
                    .as_text()
                    .ok_or_else(|| RuntimeError::new("join() takes a text separator"))?,
                None => "",
            };
            let parts: Result<Vec<&str>, RuntimeError> = items
                .iter()
                .map(|item| {
                    item.as_text()
                        .ok_or_else(|| RuntimeError::new("join() needs a list of texts"))
                })
                .collect();
            Ok(Value::Text(parts?.join(separator)))
        }
        _ => Err(RuntimeError::new(format!("unknown method {name}()"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, Rule};

    /// A host that remembers every call, answers blocks from a list and input panels after
    /// they were answered once.
    #[derive(Default)]
    struct MockHost {
        calls: Vec<String>,
        actions: Vec<String>,
        answer: Option<String>,
        panels_opened: u32,
    }

    impl Host for MockHost {
        fn query(&mut self, site: u64, name: &str, args: &[Value]) -> Result<Value, String> {
            self.calls.push(format!("{site}:{name}({})", args.len()));
            match name {
                "block.getid" => {
                    let pos: Vec<i32> = args
                        .iter()
                        .map(|arg| arg.as_i32().ok_or("position"))
                        .collect::<Result<_, _>>()?;
                    Ok(Value::Text(if pos == [62, 82, 12] {
                        "Grass".into()
                    } else {
                        "air".into()
                    }))
                }
                "panel.input" => {
                    if self.answer.is_none() {
                        self.panels_opened += 1;
                        return Ok(Value::Bool(false));
                    }
                    let expected = args.get(1).and_then(Value::as_text).unwrap_or("");
                    Ok(Value::Bool(self.answer.as_deref().is_some_and(|answer| {
                        answer.eq_ignore_ascii_case(expected)
                    })))
                }
                other => Err(format!("unknown query {other}")),
            }
        }

        fn action(&mut self, site: u64, name: &str, args: &[Value]) -> Result<(), String> {
            self.calls.push(format!("{site}:{name}({})", args.len()));
            self.actions.push(name.to_string());
            let _ = args;
            Ok(())
        }
    }

    #[test]
    fn the_example_rule_parses_and_runs_its_action() {
        let program = parse(
            r#"if block.getid(62,82,12).lowers() == "grass": block.destroy([0,0,10],[0,0,0])"#,
        )
        .unwrap();
        let mut host = MockHost::default();
        assert!(program.check(&mut host).unwrap());
        program.run_actions(&mut host).unwrap();
        assert_eq!(host.calls[0], "0:block.getid(3)");
        assert_eq!(host.actions, ["block.destroy"]);
    }

    #[test]
    fn a_condition_that_is_false_runs_no_action_and_the_caller_decides() {
        let program =
            parse(r#"if block.getid(1, 2, 3).lowers() == "grass": item.give("diamond", 1)"#)
                .unwrap();
        let mut host = MockHost::default();
        assert!(!program.check(&mut host).unwrap());
        assert!(host.actions.is_empty());
    }

    #[test]
    fn lists_maps_and_several_actions_separate_by_semicolons() {
        let program = parse(
            r#"if block.getid(62, 82, 12) == "Grass" and not (1 > 2):
                    dummy.spawn([1, 2, 3], "Miner", "wave", {en: "Hello", fr: "Bonjour"});
                    item.give("diamond", 2);"#,
        )
        .unwrap();
        assert_eq!(program.actions.len(), 2);
        let mut host = MockHost::default();
        assert!(program.check(&mut host).unwrap());
        program.run_actions(&mut host).unwrap();
        assert_eq!(host.actions, ["dummy.spawn", "item.give"]);
    }

    #[test]
    fn text_lists_and_arithmetic_work_without_the_host() {
        let program = parse(
            r#"if 2 + 3 * 4 == 14 and ["a", "b"].length() == 2:
            item.give("a" + "b", 1)"#,
        )
        .unwrap();
        let mut host = MockHost::default();
        assert!(program.check(&mut host).unwrap());
        assert!(host.calls.is_empty(), "no call reached the host");

        let program = parse(
            r#"if "Grass".lowers().starts_with("gra") and " x ".trim() == "x":
            item.give("dirt", 1)"#,
        )
        .unwrap();
        assert!(program.check(&mut host).unwrap());
    }

    #[test]
    fn an_input_panel_is_asked_once_and_answers_when_the_player_did() {
        let program =
            parse(r#"if panel.input({en: "What is 2+2?"}, "4"): item.give("diamond", 1)"#).unwrap();
        let mut host = MockHost::default();
        assert!(!program.check(&mut host).unwrap());
        assert!(!program.check(&mut host).unwrap());
        assert_eq!(
            host.panels_opened, 2,
            "the host opens only what it has no answer for"
        );
        host.answer = Some("4".into());
        assert!(program.check(&mut host).unwrap());
        host.answer = Some("5".into());
        assert!(!program.check(&mut host).unwrap());
    }

    #[test]
    fn a_bad_rule_names_what_is_wrong_and_where() {
        let error = parse("if block.getid(1, 2, 3) = \"grass\": item.give(\"a\", 1)").unwrap_err();
        assert!(error.message.contains("=="), "{error}");
        assert!(parse("block.destroy([0,0,0], [0,0,0])").is_err());
        assert!(parse("if true: block.destroy([0,0,0], [0,0,0])").is_ok());
        assert!(parse(r#"if true: "not an action""#).is_err());
        assert!(parse("if true:").is_err());
    }

    #[test]
    fn a_wrong_type_is_a_runtime_error_not_a_panic() {
        let program = parse(r#"if 1 and true: item.give("dirt", 1)"#).unwrap();
        let mut host = MockHost::default();
        let error = program.check(&mut host).unwrap_err();
        assert!(error.message.contains("true or false"), "{error}");
        let program = parse(r#"if 1 / 0 == 1: item.give("dirt", 1)"#).unwrap();
        assert!(program.check(&mut host).is_err());
    }

    #[test]
    fn rules_are_cleaned_and_their_ids_stay_unique() {
        let rule = Rule::new("  ", "  ", "  if true: item.give(\"dirt\", 1) \u{7} ").sanitized();
        assert!(!rule.id.is_empty());
        assert_eq!(rule.name, "Rule");
        assert_eq!(rule.source, "if true: item.give(\"dirt\", 1)");
        assert!(rule.enabled);
        let rules = crate::rule::sanitize_rules(vec![
            Rule::new("same", "a", "if true: item.give(\"dirt\", 1)"),
            Rule::new("same", "b", "if true: item.give(\"dirt\", 1)"),
        ]);
        assert_ne!(rules[0].id, rules[1].id);
    }
}
