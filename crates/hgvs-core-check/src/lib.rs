//! The shared core without the native file driver.
macro_rules! native_only {
    ($($item:item)*) => {};
}

#[path = "../../hgvs-sdk/src/core/mod.rs"]
mod core;
pub use core::*;
