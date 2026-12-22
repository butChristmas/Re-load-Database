use crate::storage::MAX_VALUE_LEN;

use super::parser::ParseError;

const MAX_QUERY_BYTES: usize = 1024 * 1024;
const MAX_QUERY_TOKENS: usize = 64;

pub(super) enum TokenKind {
    Word(String),
    StringLiteral(Vec<u8>),
    Semicolon,
}

pub(super) struct Token {
    pub(super) kind: TokenKind,
    pub(super) position: usize,
    pub(super) end_position: usize,
}

pub(super) struct StringLiteral {
    pub(super) value: Vec<u8>,
    pub(super) position: usize,
    pub(super) end_position: usize,
}

pub(super) fn lex(input: &str) -> Result<Vec<Token>, ParseError> {
    if input.len() > MAX_QUERY_BYTES {
        return Err(ParseError::new(
            MAX_QUERY_BYTES,
            "query exceeds the supported byte size",
        ));
    }

    let mut tokens = Vec::new();
    let mut cursor = 0;
    while cursor < input.len() {
        let byte = input.as_bytes()[cursor];
        if byte.is_ascii_whitespace() {
            cursor += 1;
        } else if byte.is_ascii_alphabetic() {
            let start = cursor;
            while input
                .as_bytes()
                .get(cursor)
                .is_some_and(u8::is_ascii_alphabetic)
            {
                cursor += 1;
            }
            if tokens.len() >= MAX_QUERY_TOKENS {
                return Err(ParseError::new(
                    start,
                    "query exceeds the supported token count",
                ));
            }
            tokens.push(Token {
                kind: TokenKind::Word(input[start..cursor].to_owned()),
                position: start,
                end_position: cursor,
            });
        } else if byte == b'"' {
            let position = cursor;
            if tokens.len() >= MAX_QUERY_TOKENS {
                return Err(ParseError::new(
                    position,
                    "query exceeds the supported token count",
                ));
            }
            let value = parse_string(input, &mut cursor)?;
            tokens.push(Token {
                kind: TokenKind::StringLiteral(value),
                position,
                end_position: cursor,
            });
        } else if byte == b';' {
            if tokens.len() >= MAX_QUERY_TOKENS {
                return Err(ParseError::new(
                    cursor,
                    "query exceeds the supported token count",
                ));
            }
            tokens.push(Token {
                kind: TokenKind::Semicolon,
                position: cursor,
                end_position: cursor + 1,
            });
            cursor += 1;
        } else {
            return Err(ParseError::new(cursor, "unexpected character"));
        }
    }
    Ok(tokens)
}

fn parse_string(input: &str, cursor: &mut usize) -> Result<Vec<u8>, ParseError> {
    *cursor += 1;
    let mut bytes = Vec::new();
    loop {
        let Some(character) = input[*cursor..].chars().next() else {
            return Err(ParseError::new(*cursor, "unterminated string"));
        };
        if character == '"' {
            *cursor += 1;
            return Ok(bytes);
        }
        if character == '\\' {
            *cursor += 1;
            let Some(escaped) = input.as_bytes().get(*cursor).copied() else {
                return Err(ParseError::new(*cursor, "incomplete escape sequence"));
            };
            *cursor += 1;
            bytes.push(match escaped {
                b'"' => b'"',
                b'\\' => b'\\',
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'0' => b'\0',
                _ => return Err(ParseError::new(*cursor - 1, "unsupported escape sequence")),
            });
        } else {
            if character.is_control() {
                return Err(ParseError::new(
                    *cursor,
                    "control characters must be escaped",
                ));
            }
            let end = *cursor + character.len_utf8();
            bytes.extend_from_slice(&input.as_bytes()[*cursor..end]);
            *cursor = end;
        }
        if bytes.len() > MAX_VALUE_LEN {
            return Err(ParseError::new(
                *cursor,
                "string exceeds the supported size",
            ));
        }
    }
}
