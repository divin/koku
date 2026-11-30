//! koku's library: the database layer and the HTTP API.
//!
//! Split out from `main.rs` so integration tests can use the router.

pub mod api;
pub mod db;
