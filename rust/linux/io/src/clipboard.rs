//! The desktop's clipboard.
use anyhow::{Result, bail};
use std::path::PathBuf;

const UNAVAILABLE: &str = "this desktop gives background programs no access to the clipboard";
/// Raised by every new content.
pub fn sequence() -> u32 {
    0
}
pub fn read() -> Result<String> {
    bail!(UNAVAILABLE)
}
pub fn write(_text: &str) -> Result<()> {
    bail!(UNAVAILABLE)
}
pub fn read_png(_max_bytes: usize) -> Result<Option<Vec<u8>>> {
    bail!(UNAVAILABLE)
}
pub fn write_png(_png: &[u8]) -> Result<()> {
    bail!(UNAVAILABLE)
}
pub fn write_text_and_png(_text: &str, _png: &[u8]) -> Result<()> {
    bail!(UNAVAILABLE)
}
pub fn has_files() -> bool {
    false
}
pub fn read_files() -> Result<Vec<PathBuf>> {
    Ok(vec![])
}
pub fn write_files(_paths: &[PathBuf]) -> Result<()> {
    bail!(UNAVAILABLE)
}
