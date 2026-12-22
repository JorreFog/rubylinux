//! Linux graphics services behind the API of `butterpollo-win-graphics`.
#![cfg(target_os = "linux")]

pub mod capture;
mod cursor;
pub mod encoder;
