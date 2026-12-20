//! Reads the tokens of a rule into a [`Program`].
//!
//! The grammar:
//!
//! ```text
//! rule      := "if" expr ":" statement (";" statement)* ";"?
//! statement := call
//! expr      := or
//! or        := and ("or" and)*
//! and       := equality ("and" equality)*
//! equality  := compare (("==" | "!=") compare)*
//! compare   := term (("<" | "<=" | ">" | ">=") term)*
//! term      := factor (("+" | "-") factor)*
//! factor    := unary (("*" | "/") unary)*
//! unary     := ("not" | "-") unary | postfix
//! postfix   := primary ("." ident "(" (expr ("," expr)*)? ")")*
//! primary   := number | text | "true" | "false" | ident "(" args ")" | ident
//!            | "[" (expr ("," expr)*)? "]" | "{" (key ":" expr ("," key ":" expr)*)? "}"
//! key       := ident | text
//! ```

use crate::ast::{BinaryOp, Expr, Program, UnaryOp};
use crate::error::ParseError;
use crate::lexer::{lex, Spanned, Token};
use crate::value::Value;

/// Parses one rule of Rasa.
pub fn parse(source: &str) -> Result<Program, ParseError> {
    let tokens = lex(source)?;
    let mut parser = Parser { tokens, at: 0 };
    let program = parser.rule()?;
    let next = parser.peek();
    if next.token != Token::End {
        return Err(ParseError::new(
            format!("unexpected {} after the rule", next.token.describe()),
            next.at,
        ));
    }
    Ok(program)
}

struct Parser {
    tokens: Vec<Spanned>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> &Spanned {
        &self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> Spanned {
        let token = self.peek().clone();
        if self.at < self.tokens.len() - 1 {
            self.at += 1;
        }
        token
    }

    fn expect(&mut self, expected: &Token, what: &str) -> Result<Spanned, ParseError> {
        let next = self.peek().clone();
        if &next.token == expected {
            self.advance();
            return Ok(next);
        }
        Err(ParseError::new(
            format!("expected {what}, found {}", next.token.describe()),
            next.at,
        ))
    }

    fn rule(&mut self) -> Result<Program, ParseError> {
        let next = self.peek().clone();
        if next.token != Token::If {
            return Err(ParseError::new(
                format!("a rule starts with \"if\", found {}", next.token.describe()),
                next.at,
            ));
        }
        self.advance();
        let condition = self.expr()?;
        self.expect(&Token::Colon, "\":\" after the condition")?;
        let mut actions = Vec::new();
        loop {
            if matches!(self.peek().token, Token::End) {
                break;
            }
            let action = self.expr()?;
            if !matches!(action, Expr::Call { .. }) {
                return Err(ParseError::new(
                    "an action must be a call, such as block.destroy(...)",
                    self.peek().at,
                ));
            }
            actions.push(action);
            match self.peek().token {
                Token::Semicolon => {
                    self.advance();
                    if matches!(self.peek().token, Token::End) {
                        break;
                    }
                }
                Token::End => break,
                _ => {
                    let next = self.peek().clone();
                    return Err(ParseError::new(
                        format!(
                            "expected \";\" between actions or the end of the rule, found {}",
                            next.token.describe()
                        ),
                        next.at,
                    ));
                }
            }
        }
        if actions.is_empty() {
            return Err(ParseError::new(
                "a rule needs at least one action after \":\"",
                self.peek().at,
            ));
        }
        Ok(Program { condition, actions })
    }

    fn expr(&mut self) -> Result<Expr, ParseError> {
        self.or()
    }

    fn or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.and()?;
        while self.peek().token == Token::Or {
            self.advance();
            let right = self.and()?;
            left = Expr::Binary {
                op: BinaryOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.equality()?;
        while self.peek().token == Token::And {
            self.advance();
            let right = self.equality()?;
            left = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn equality(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.compare()?;
        loop {
            let op = match self.peek().token {
                Token::EqualEqual => BinaryOp::Equal,
                Token::NotEqual => BinaryOp::NotEqual,
                _ => break,
            };
            self.advance();
            let right = self.compare()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn compare(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.term()?;
        loop {
            let op = match self.peek().token {
                Token::Less => BinaryOp::Less,
                Token::LessEqual => BinaryOp::LessEqual,
                Token::Greater => BinaryOp::Greater,
                Token::GreaterEqual => BinaryOp::GreaterEqual,
                _ => break,
            };
            self.advance();
            let right = self.term()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn term(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.factor()?;
        loop {
            let op = match self.peek().token {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Subtract,
                _ => break,
            };
            self.advance();
            let right = self.factor()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn factor(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek().token {
                Token::Star => BinaryOp::Multiply,
                Token::Slash => BinaryOp::Divide,
                _ => break,
            };
            self.advance();
            let right = self.unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek().token {
            Token::Not => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(self.unary()?),
                })
            }
            Token::Minus => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnaryOp::Negate,
                    expr: Box::new(self.unary()?),
                })
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.primary()?;
        while self.peek().token == Token::Dot {
            self.advance();
            let name = self.ident("a method name after \".\"")?;
            let args = self.call_args()?;
            expr = Expr::Call {
                target: Box::new(expr),
                name,
                args,
            };
        }
        Ok(expr)
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        let next = self.peek().clone();
        match next.token {
            Token::Number(number) => {
                self.advance();
                Ok(Expr::Literal(Value::Number(number)))
            }
            Token::Text(text) => {
                self.advance();
                Ok(Expr::Literal(Value::Text(text)))
            }
            Token::True => {
                self.advance();
                Ok(Expr::Literal(Value::Bool(true)))
            }
            Token::False => {
                self.advance();
                Ok(Expr::Literal(Value::Bool(false)))
            }
            Token::Ident(name) => {
                self.advance();
                if self.peek().token == Token::LeftParen {
                    let args = self.call_args()?;
                    return Ok(Expr::Call {
                        target: Box::new(Expr::Ident(String::new())),
                        name,
                        args,
                    });
                }
                Ok(Expr::Ident(name))
            }
            Token::LeftParen => {
                self.advance();
                let expr = self.expr()?;
                self.expect(&Token::RightParen, "\")\"")?;
                Ok(expr)
            }
            Token::LeftBracket => {
                self.advance();
                let mut items = Vec::new();
                if self.peek().token != Token::RightBracket {
                    loop {
                        items.push(self.expr()?);
                        if self.peek().token == Token::Comma {
                            self.advance();
                            continue;
                        }
                        break;
                    }
                }
                self.expect(&Token::RightBracket, "\"]\"")?;
                Ok(Expr::List(items))
            }
            Token::LeftBrace => {
                self.advance();
                let mut entries = Vec::new();
                if self.peek().token != Token::RightBrace {
                    loop {
                        let key = match self.advance() {
                            Spanned {
                                token: Token::Ident(key),
                                ..
                            }
                            | Spanned {
                                token: Token::Text(key),
                                ..
                            } => key,
                            other => {
                                return Err(ParseError::new(
                                    format!(
                                        "expected a key of a map, found {}",
                                        other.token.describe()
                                    ),
                                    other.at,
                                ));
                            }
                        };
                        self.expect(&Token::Colon, "\":\" after the map key")?;
                        entries.push((key, self.expr()?));
                        if self.peek().token == Token::Comma {
                            self.advance();
                            continue;
                        }
                        break;
                    }
                }
                self.expect(&Token::RightBrace, "\"}\"")?;
                Ok(Expr::Map(entries))
            }
            other => Err(ParseError::new(
                format!("expected a value, found {}", other.describe()),
                next.at,
            )),
        }
    }

    fn ident(&mut self, what: &str) -> Result<String, ParseError> {
        let next = self.peek().clone();
        match next.token {
            Token::Ident(name) => {
                self.advance();
                Ok(name)
            }
            _ => Err(ParseError::new(
                format!("expected {what}, found {}", next.token.describe()),
                next.at,
            )),
        }
    }

    fn call_args(&mut self) -> Result<Vec<Expr>, ParseError> {
        self.expect(&Token::LeftParen, "\"(\"")?;
        let mut args = Vec::new();
        if self.peek().token != Token::RightParen {
            loop {
                args.push(self.expr()?);
                if self.peek().token == Token::Comma {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        self.expect(&Token::RightParen, "\")\" after the arguments")?;
        Ok(args)
    }
}
