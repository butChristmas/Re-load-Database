//! Foundation crate for the Re-load • Database project.
//!
//! Re-load • Database is in beta; scoped internal reviews have identified
//! unresolved risks, and no comprehensive review has cleared it for
//! production or sensitive data.

pub mod audit;
mod backup;
mod crypto;
mod engine;
mod index;
mod recovery;
pub mod security;
pub mod service;
mod storage;
mod transaction;

pub use engine::{Database, Mutation};
pub mod query;

/// Version of this crate, supplied by Cargo from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
