//! The Waymark sync server: a per-user store of encrypted blobs. It never sees
//! passwords or keys, so it can't read what it stores.

pub mod config;
pub mod db;
