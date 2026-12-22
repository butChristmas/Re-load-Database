use super::ast::Statement;
use super::lexer::{lex, StringLiteral, Token, TokenKind};
use super::validator::validate;

/// A syntax error, with its zero-based byte offset in the query.
#[derive(Debug, Eq, PartialEq)]
pub struct ParseError {
    position: usize,
    message: &'static str,
}

impl ParseError {
    pub(super) fn new(position: usize, message: &'static str) -> Self {
        Self { position, message }
    }

    /// Byte offset of the invalid or missing input.
    pub fn position(&self) -> usize {
        self.position
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "query syntax error at byte {}: {}",
            self.position, self.message
        )
    }
}

impl std::error::Error for ParseError {}

pub(super) fn parse(input: &str) -> Result<Statement, ParseError> {
    let mut tokens = lex(input)?.into_iter();
    let Some(command_token) = tokens.next() else {
        return Err(ParseError::new(0, "expected PUT, GET, DELETE, or SCAN"));
    };
    let command_position = command_token.position;
    let command_end = command_token.end_position;
    let TokenKind::Word(command) = command_token.kind else {
        return Err(ParseError::new(
            command_position,
            "expected a query command",
        ));
    };

    let statement = if command.eq_ignore_ascii_case("PUT") {
        let key = take_string(&mut tokens, input, command_end)?;
        let value = take_string(&mut tokens, input, key.end_position)?;
        Statement::Put {
            key: key.value,
            value: value.value,
            key_position: key.position,
            value_position: value.position,
        }
    } else if command.eq_ignore_ascii_case("GET") {
        let key = take_string(&mut tokens, input, command_end)?;
        Statement::Get {
            key: key.value,
            key_position: key.position,
        }
    } else if command.eq_ignore_ascii_case("DELETE") {
        let key = take_string(&mut tokens, input, command_end)?;
        Statement::Delete {
            key: key.value,
            key_position: key.position,
        }
    } else if command.eq_ignore_ascii_case("SCAN") {
        let Some(prefix_token) = tokens.next() else {
            return Err(ParseError::new(input.len(), "expected PREFIX"));
        };
        let prefix_position = prefix_token.position;
        let prefix_end = prefix_token.end_position;
        match prefix_token.kind {
            TokenKind::Word(prefix_command) if prefix_command.eq_ignore_ascii_case("PREFIX") => {}
            _ => return Err(ParseError::new(prefix_position, "expected PREFIX")),
        }
        let has_separator = input.as_bytes()[command_end..prefix_position]
            .iter()
            .any(|byte| byte.is_ascii_whitespace());
        if !has_separator {
            return Err(ParseError::new(
                prefix_position,
                "expected whitespace before PREFIX",
            ));
        }
        let prefix = take_string(&mut tokens, input, prefix_end)?;
        Statement::ScanPrefix {
            prefix: prefix.value,
            prefix_position: prefix.position,
        }
    } else {
        return Err(ParseError::new(
            command_position,
            "expected PUT, GET, DELETE, or SCAN",
        ));
    };

    if let Some(token) = tokens.next() {
        if !matches!(token.kind, TokenKind::Semicolon) {
            return Err(ParseError::new(token.position, "unexpected trailing input"));
        }
        if let Some(token) = tokens.next() {
            return Err(ParseError::new(token.position, "unexpected trailing input"));
        }
    }
    validate(&statement)?;
    Ok(statement)
}

pub(super) fn parse_batch(input: &str) -> Result<Vec<Statement>, ParseError> {
    let tokens = lex(input)?;
    let semicolons: Vec<usize> = tokens
        .iter()
        .filter_map(|token| {
            if matches!(&token.kind, TokenKind::Semicolon) {
                Some(token.position)
            } else {
                None
            }
        })
        .collect();

    if semicolons.is_empty() {
        return if input.trim().is_empty() {
            Err(ParseError::new(0, "expected a query statement"))
        } else {
            Ok(vec![parse(input)?])
        };
    }

    let mut statements = Vec::new();
    let mut start = 0usize;
    for position in semicolons.iter().copied() {
        let segment = &input[start..position];
        if segment.trim().is_empty() {
            return Err(ParseError::new(start, "empty query statement"));
        }
        statements.push(parse(segment)?);
        start = position + 1;
    }

    if input[start..].trim().is_empty() {
        return Ok(statements);
    }
    statements.push(parse(&input[start..])?);
    Ok(statements)
}

fn take_string(
    tokens: &mut impl Iterator<Item = Token>,
    input: &str,
    previous_end: usize,
) -> Result<StringLiteral, ParseError> {
    let Some(token) = tokens.next() else {
        return Err(ParseError::new(
            input.len(),
            "expected a double-quoted string",
        ));
    };
    match token.kind {
        TokenKind::StringLiteral(value) => {
            let has_separator = input.as_bytes()[previous_end..token.position]
                .iter()
                .any(|byte| byte.is_ascii_whitespace());
            if !has_separator {
                return Err(ParseError::new(
                    token.position,
                    "expected whitespace between command arguments",
                ));
            }
            Ok(StringLiteral {
                value,
                position: token.position,
                end_position: token.end_position,
            })
        }
        _ => Err(ParseError::new(
            token.position,
            "expected a double-quoted string",
        )),
    }
}
