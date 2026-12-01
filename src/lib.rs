//! Core of Rust Photo Editor. Everything here is independent of the GUI so it can be tested headless.

pub mod adjust;
pub mod blend;
pub mod document;
pub mod fun;
pub mod history;
pub mod io;
pub mod magic;
pub mod wild;
pub mod tools;

// The user interface, shared by the desktop, web and iPhone builds.
pub mod app;
pub mod platform;
