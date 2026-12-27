//! All API tests in one program: one `mod` line per file here. A file directly under
//! `tests/` would be a program of its own, compiled and linked separately.

mod access;
mod common;
mod config_exit;
mod database;
mod health;
mod sessions;
mod sign_in;
mod static_app;
mod throttle;
