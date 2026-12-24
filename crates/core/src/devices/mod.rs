//! The device list the window shows, and what the three buttons do (issue #9).
//!
//! Everything here is plain Rust so it is tested without Qt; the bridge only converts a [`Row`] to
//! model roles and forwards a [`Request`] to the connection loop.
//!
//! - [`text`]: device strings are made safe to show, as plain text, before they reach the UI.
//! - [`usb_ids`]: vendor and product names from `hwdata`'s `usb.ids`, optional at run time.
//! - [`kind`]: what a device is, from its interface classes.
//! - [`row`]: a connected device as one list row, keeping the list up to date from daemon events,
//!   and the changes between two lists so the model can insert, remove and update rows in place.
//! - [`actions`]: Allow, Block and Allow always as call sequences with their error handling, the
//!   lock-out guard in front of Block.

pub mod actions;
pub mod kind;
pub mod row;
#[cfg(test)]
mod tests;
pub mod text;
pub mod usb_ids;

pub use actions::{Action, Outcome, Request, device_names, lockout_names, perform};
pub use kind::{Kind, second_keyboard};
pub use row::{Change, Group, Link, Offer, Row, apply_event, diff, rows};
pub use usb_ids::UsbIds;
