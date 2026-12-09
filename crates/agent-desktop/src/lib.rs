#![forbid(unsafe_code)]
#![warn(clippy::all)]
//! Tuzygent Pure-Rust Desktop Control Center (`egui / eframe`).

pub mod app;
pub mod backend;
pub mod messages;
pub mod model;
pub mod prefs;
pub mod state;
pub mod theme;
pub mod ui;
