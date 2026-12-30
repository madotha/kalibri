//! All API tests in one program: one `mod` line per file here. A file directly under
//! `tests/` would be a program of its own, compiled and linked separately.

mod access;
mod admin_cli;
mod admin_users;
mod ammo;
mod common;
mod config_exit;
mod database;
mod demo;
mod export;
mod first_run;
mod first_run_log;
mod health;
mod import;
mod import_ammo;
mod import_fixtures;
mod import_sessions;
mod inventories;
mod invitations;
mod items;
mod lists;
mod mounts;
mod oidc;
mod overview;
mod password_change;
mod plain_http;
mod range_sessions;
mod recovery_kit;
mod rotate_data_key;
mod second_factor;
mod sessions;
mod sign_in;
mod static_app;
mod throttle;
mod trash;
mod usage;
