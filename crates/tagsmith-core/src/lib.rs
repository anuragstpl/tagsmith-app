//! Tagsmith's engine.
//!
//! - [`ndef`]: NDEF message bytes ↔ records (what NFC tags store).
//! - [`content`]: records ↔ what they mean (link, text, Wi-Fi, contact, phone, email, text
//!   message, place, app), with checks before anything is written.
//! - [`store`]: scan history and saved records.

pub mod content;
pub mod ndef;
pub mod store;

pub use content::{decode_contents, encode_contents, Content, WifiAuth};
pub use store::{Saved, Scan, Store};
