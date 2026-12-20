//! The rules, with no game types.
//!
//! - `config`: `config/authme/config.toml`.
//! - `store`: `players.json` (the whitelist: each player's key hash and bound device) and
//!   `limbo.json` (game modes to give back).
//! - `crypto`: keys, SHA-256 and constant-time comparison.
//! - `gate`: who is held, the hello check, the admin commands, the gated tick.
pub mod config;
pub mod crypto;
pub mod gate;
pub mod store;
