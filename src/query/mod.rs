mod ast;
mod executor;
mod lexer;
mod parser;
mod validator;

pub use ast::QueryResult;
pub use executor::{execute, execute_batch};
pub use parser::ParseError;

use std::error::Error;
use std::fmt;
use std::io;

/// Query parsing or database operation failed.
#[derive(Debug)]
pub enum QueryError {
    Parse(ParseError),
    Storage(io::Error),
    ResourceLimit(&'static str),
}

impl fmt::Display for QueryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => error.fmt(formatter),
            Self::Storage(error) => write!(formatter, "database operation failed: {error}"),
            Self::ResourceLimit(message) => write!(formatter, "query resource limit: {message}"),
        }
    }
}

impl Error for QueryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Parse(error) => Some(error),
            Self::Storage(error) => Some(error),
            Self::ResourceLimit(_) => None,
        }
    }
}
