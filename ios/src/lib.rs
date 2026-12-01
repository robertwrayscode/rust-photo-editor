//! The iPhone app's Rust half. Xcode links this static library into the app;
//! `photo_editor_start` and `photo_editor_receive_file` come from the main crate.

pub use rust_photo_editor::platform;
