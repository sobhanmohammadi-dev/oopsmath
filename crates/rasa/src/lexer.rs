//! Splits a rule into tokens, each with the character position it starts at.

use crate::error::ParseError;

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Ident(String),
    Number(f64),
    Text(String),
    If,
    And,
    Or,
    Not,
    True,
    False,
    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    LeftBrace,
    RightBrace,
    Comma,
    Colon,
    Dot,
    Semicolon,
    EqualEqual,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Plus,
    Minus,
    Star,
    Slash,
    End,
}

impl Token {
    /// How the token reads in an error.
    pub fn describe(&self) -> String {
        match self {
            Token::Ident(name) => format!("{name:?}"),
            Token::Number(number) => format!("{number}"),
            Token::Text(text) => format!("{text:?}"),
            Token::If => "\"if\"".into(),
            Token::And => "\"and\"".into(),
            Token::Or => "\"or\"".into(),
            Token::Not => "\"not\"".into(),
            Token::True => "\"true\"".into(),
            Token::False => "\"false\"".into(),
            Token::LeftParen => "\"(\"".into(),
            Token::RightParen => "\")\"".into(),
            Token::LeftBracket => "\"[\"".into(),
            Token::RightBracket => "\"]\"".into(),
            Token::LeftBrace => "\"{\"".into(),
            Token::RightBrace => "\"}\"".into(),
            Token::Comma => "\",\"".into(),
            Token::Colon => "\":\"".into(),
            Token::Dot => "\".\"".into(),
            Token::Semicolon => "\";\"".into(),
            Token::EqualEqual => "\"==\"".into(),
            Token::NotEqual => "\"!=\"".into(),
            Token::Less => "\"<\"".into(),
            Token::LessEqual => "\"<=\"".into(),
            Token::Greater => "\">\"".into(),
            Token::GreaterEqual => "\">=\"".into(),
            Token::Plus => "\"+\"".into(),
            Token::Minus => "\"-\"".into(),
            Token::Star => "\"*\"".into(),
            Token::Slash => "\"/\"".into(),
            Token::End => "the end of the rule".into(),
        }
    }
}

/// A token and where it starts in the source.
#[derive(Clone, Debug, PartialEq)]
pub struct Spanned {
    pub token: Token,
    pub at: usize,
}

/// Reads the tokens of `source`, ending with [`Token::End`].
pub fn lex(source: &str) -> Result<Vec<Spanned>, ParseError> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let start = at;
        let c = chars[at];
        if c.is_whitespace() {
            at += 1;
            continue;
        }
        if c == '/' && chars.get(at + 1) == Some(&'/') {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let mut word = String::new();
            while at < chars.len() && (chars[at].is_ascii_alphanumeric() || chars[at] == '_') {
                word.push(chars[at]);
                at += 1;
            }
            let token = match word.as_str() {
                "if" => Token::If,
                "and" => Token::And,
                "or" => Token::Or,
                "not" => Token::Not,
                "true" => Token::True,
                "false" => Token::False,
                _ => Token::Ident(word),
            };
            tokens.push(Spanned { token, at: start });
            continue;
        }
        if c.is_ascii_digit() || (c == '-' && chars.get(at + 1).is_some_and(char::is_ascii_digit)) {
            // A minus sign belongs to the number only where a value may start: after an
            // operator, a separator or an opening bracket. Elsewhere it is subtraction.
            let after_value = tokens.last().is_some_and(|last| {
                matches!(
                    last.token,
                    Token::Number(_)
                        | Token::Text(_)
                        | Token::Ident(_)
                        | Token::RightParen
                        | Token::RightBracket
                        | Token::RightBrace
                        | Token::True
                        | Token::False
                )
            });
            if c == '-' && after_value {
                at += 1;
                tokens.push(Spanned {
                    token: Token::Minus,
                    at: start,
                });
                continue;
            }
            let mut text = String::new();
            let mut seen_dot = false;
            if c == '-' {
                text.push('-');
                at += 1;
            }
            while at < chars.len() {
                let next = chars[at];
                if next.is_ascii_digit() {
                    text.push(next);
                    at += 1;
                } else if next == '.'
                    && !seen_dot
                    && chars.get(at + 1).is_some_and(char::is_ascii_digit)
                {
                    seen_dot = true;
                    text.push(next);
                    at += 1;
                } else {
                    break;
                }
            }
            let number: f64 = text
                .parse()
                .map_err(|_| ParseError::new(format!("{text:?} is not a number"), start))?;
            tokens.push(Spanned {
                token: Token::Number(number),
                at: start,
            });
            continue;
        }
        if c == '"' {
            at += 1;
            let mut text = String::new();
            let mut closed = false;
            while at < chars.len() {
                let next = chars[at];
                at += 1;
                if next == '"' {
                    closed = true;
                    break;
                }
                if next == '\\' {
                    let Some(escaped) = chars.get(at) else {
                        break;
                    };
                    at += 1;
                    match escaped {
                        'n' => text.push('\n'),
                        't' => text.push('\t'),
                        '"' => text.push('"'),
                        '\\' => text.push('\\'),
                        other => {
                            return Err(ParseError::new(
                                format!("\\{other} is not an escape: use \\\", \\\\, \\n or \\t"),
                                at - 1,
                            ));
                        }
                    }
                    continue;
                }
                text.push(next);
            }
            if !closed {
                return Err(ParseError::new("a text has no closing quote", start));
            }
            tokens.push(Spanned {
                token: Token::Text(text),
                at: start,
            });
            continue;
        }
        let two = chars.get(at + 1).copied();
        let (token, width) = match (c, two) {
            ('=', Some('=')) => (Token::EqualEqual, 2),
            ('!', Some('=')) => (Token::NotEqual, 2),
            ('<', Some('=')) => (Token::LessEqual, 2),
            ('>', Some('=')) => (Token::GreaterEqual, 2),
            ('(', _) => (Token::LeftParen, 1),
            (')', _) => (Token::RightParen, 1),
            ('[', _) => (Token::LeftBracket, 1),
            (']', _) => (Token::RightBracket, 1),
            ('{', _) => (Token::LeftBrace, 1),
            ('}', _) => (Token::RightBrace, 1),
            (',', _) => (Token::Comma, 1),
            (':', _) => (Token::Colon, 1),
            ('.', _) => (Token::Dot, 1),
            (';', _) => (Token::Semicolon, 1),
            ('<', _) => (Token::Less, 1),
            ('>', _) => (Token::Greater, 1),
            ('+', _) => (Token::Plus, 1),
            ('-', _) => (Token::Minus, 1),
            ('*', _) => (Token::Star, 1),
            ('/', _) => (Token::Slash, 1),
            ('=', _) => {
                return Err(ParseError::new(
                    "\"=\" is not a symbol: use \"==\" to compare",
                    start,
                ));
            }
            _ => {
                return Err(ParseError::new(
                    format!("{c:?} is not a symbol of Rasa"),
                    start,
                ));
            }
        };
        tokens.push(Spanned { token, at: start });
        at += width;
    }
    tokens.push(Spanned {
        token: Token::End,
        at: chars.len(),
    });
    Ok(tokens)
}
