//! The rules page: the policy's rules as list rows in plain terms, and deleting one (issue #37).
//!
//! Everything here is plain Rust so it is tested without Qt; the bridge only converts a [`Row`] to
//! model roles and forwards a [`Removal`] to the connection loop. As ADR 0006 says, no sentence is
//! made here: a row holds the facts (target, device, how wide it matches, port, interface kinds) and
//! the QML words them.
//!
//! - [`row`]: one listed rule as a row, and the changes between two listings.
//! - [`removal`]: Delete as its call sequence, with the lock-out guard in front.
//! - [`Status`]: what shows in place of the list when there is none to show.

pub mod removal;
pub mod row;
mod status;
#[cfg(test)]
mod tests;

pub use removal::{Removal, RemoveOutcome, perform_removal};
pub use row::{Reach, Row, diff, error_key, rows};
pub use status::Status;
