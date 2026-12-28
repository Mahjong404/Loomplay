//! Headless `libmpv` (`d3d11:gpu-next`) FFI, DXGI adapter selection, 3-slot Mailbox,
//! and dedicated render engine for Loomplay.
//!
//! INV-01: This crate MUST remain strictly free of any `gpui` dependency.

pub mod dxgi;
pub mod engine;
pub mod mailbox;
pub mod mpv_ffi;
pub mod thumbnail;
pub mod window_win32;
