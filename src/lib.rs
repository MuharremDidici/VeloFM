pub mod app;
pub mod fs_core;
pub mod model;
pub mod platform;
pub mod tools;
pub mod ui;

/// Embedded ASCII version marker so Setup Wizard can read installed PE version without executing old binaries.
#[used]
pub static VELOFM_VERSION_MARKER: &[u8] =
    concat!("VELOFM_BIN_VER=", env!("CARGO_PKG_VERSION"), "\0").as_bytes();
