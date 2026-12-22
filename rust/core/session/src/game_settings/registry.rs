//! Validation, normalization, snapshot serialization, and bounds checking for per-device
//! Windows registry game settings (`HKCU\Software\...`).
use super::paths::normal;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The app setting listing Windows `HKCU\Software\...` registry keys swapped per device.
pub const REGISTRY_SETTING: &str = "game-settings-registry";
/// Maximum number of registry keys an app may list.
pub const MAX_REGISTRY_KEYS: usize = 16;
/// Maximum total number of registry values across one exported/imported subtree.
pub const MAX_REGISTRY_VALUES: usize = 512;
/// Maximum total number of child subkeys across one exported/imported subtree.
pub const MAX_REGISTRY_SUBKEYS: usize = 256;
/// Maximum serialized JSON byte size for one registry subtree snapshot (1 MiB).
pub const MAX_REGISTRY_BYTES: usize = 1 << 20;
/// Maximum subkey nesting depth below the configured root key.
pub const MAX_REGISTRY_DEPTH: usize = 8;

const MAX_KEY_PATH: usize = 1024;

/// A callback that reads the current snapshot of a validated `HKCU\Software\...` key.
pub type RegistryReader = Box<dyn Fn(&str) -> Result<RegistrySnapshot> + Send + Sync>;
/// A callback that writes (or deletes when `!snapshot.existed`) a validated `HKCU\Software\...` key.
pub type RegistryWriter = Box<dyn Fn(&str, &RegistrySnapshot) -> Result<()> + Send + Sync>;

/// Deterministic snapshot of a single Windows registry key subtree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrySnapshot {
    pub version: u32,
    pub existed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<RegistryNode>,
}

/// One key node in a [`RegistrySnapshot`], using `BTreeMap` for deterministic serialization.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryNode {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, RegistryValue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subkeys: BTreeMap<String, RegistryNode>,
}

/// Supported Windows registry value representations in a [`RegistrySnapshot`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum RegistryValue {
    Sz(String),
    ExpandSz(String),
    MultiSz(Vec<String>),
    Dword(u32),
    Qword(u64),
    /// Hex-encoded raw bytes for `REG_BINARY`.
    Binary(String),
    /// Hex-encoded raw bytes for `REG_NONE`.
    None(String),
    /// Hex-encoded raw bytes for uncommon Windows registry types (e.g. `REG_DWORD_BIG_ENDIAN`, `REG_LINK`).
    Raw {
        reg_type: u32,
        data: String,
    },
}

impl RegistryValue {
    /// Encodes raw bytes as lowercase hex for `REG_BINARY`.
    pub fn binary(bytes: &[u8]) -> Self {
        Self::Binary(hex::encode(bytes))
    }

    /// Encodes raw bytes as lowercase hex for `REG_NONE`.
    pub fn none(bytes: &[u8]) -> Self {
        Self::None(hex::encode(bytes))
    }

    /// Encodes raw bytes as lowercase hex for an uncommon Windows registry type.
    pub fn raw(reg_type: u32, bytes: &[u8]) -> Self {
        Self::Raw {
            reg_type,
            data: hex::encode(bytes),
        }
    }

    /// Decodes a hex-encoded payload string into raw bytes.
    pub fn decode_hex(encoded: &str) -> Result<Vec<u8>> {
        hex::decode(encoded).context("invalid hex bytes in registry snapshot")
    }
}

impl RegistrySnapshot {
    /// Snapshot representing a key that did not exist in the registry.
    pub const fn missing() -> Self {
        Self {
            version: 1,
            existed: false,
            root: None,
        }
    }

    /// Snapshot representing an existing key and its subtree.
    pub const fn existing(root: RegistryNode) -> Self {
        Self {
            version: 1,
            existed: true,
            root: Some(root),
        }
    }

    /// Validates version, depth, value count, and hex payloads.
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 {
            bail!("unsupported registry snapshot version {}", self.version);
        }
        if !self.existed {
            if self.root.is_some() {
                bail!("nonexistent registry snapshot must not carry a root node");
            }
            return Ok(());
        }
        let Some(root) = &self.root else {
            bail!("existing registry snapshot is missing its root node");
        };
        let mut total_values = 0usize;
        let mut total_subkeys = 0usize;
        validate_node(root, 0, &mut total_values, &mut total_subkeys)?;
        Ok(())
    }

    /// Validates and serializes deterministically to UTF-8 JSON bytes within [`MAX_REGISTRY_BYTES`].
    pub fn to_json_bytes(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self).context("serializing registry snapshot")?;
        if bytes.len() > MAX_REGISTRY_BYTES {
            bail!(
                "registry snapshot is {} bytes, exceeding the 1 MiB limit",
                bytes.len()
            );
        }
        Ok(bytes)
    }

    /// Parses and validates a serialized registry snapshot within [`MAX_REGISTRY_BYTES`].
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_REGISTRY_BYTES {
            bail!(
                "registry snapshot is {} bytes, exceeding the 1 MiB limit",
                bytes.len()
            );
        }
        let snapshot: Self =
            serde_json::from_slice(bytes).context("invalid registry snapshot JSON")?;
        snapshot.validate()?;
        Ok(snapshot)
    }
}

fn validate_node(
    node: &RegistryNode,
    depth: usize,
    total_values: &mut usize,
    total_subkeys: &mut usize,
) -> Result<()> {
    if depth > MAX_REGISTRY_DEPTH {
        bail!("registry subtree exceeds maximum depth of {MAX_REGISTRY_DEPTH}");
    }
    for (name, value) in &node.values {
        if name.contains('\0') {
            bail!("registry value name contains a NUL character");
        }
        *total_values += 1;
        if *total_values > MAX_REGISTRY_VALUES {
            bail!("registry subtree exceeds maximum of {MAX_REGISTRY_VALUES} values");
        }
        match value {
            RegistryValue::Binary(encoded)
            | RegistryValue::None(encoded)
            | RegistryValue::Raw { data: encoded, .. } => {
                RegistryValue::decode_hex(encoded)?;
            }
            RegistryValue::Sz(text) | RegistryValue::ExpandSz(text) => {
                if text.contains('\0') {
                    bail!("registry string value {name:?} contains an embedded NUL");
                }
            }
            RegistryValue::MultiSz(items) => {
                if items.iter().any(|item| item.contains('\0')) {
                    bail!("registry multi-string value {name:?} contains an embedded NUL");
                }
            }
            RegistryValue::Dword(_) | RegistryValue::Qword(_) => {}
        }
    }
    for (name, child) in &node.subkeys {
        if name.is_empty() || name.contains(['\\', '\0']) {
            bail!("invalid registry subkey name {name:?}");
        }
        *total_subkeys += 1;
        if *total_subkeys > MAX_REGISTRY_SUBKEYS {
            bail!("registry subtree exceeds maximum of {MAX_REGISTRY_SUBKEYS} subkeys");
        }
        validate_node(child, depth + 1, total_values, total_subkeys)?;
    }
    Ok(())
}

/// Checks and normalizes one registry key path to canonical `HKCU\Software\...` form.
///
/// Accepts `HKCU\Software\...` or `HKEY_CURRENT_USER\Software\...` (case-insensitive prefix),
/// requires at least two path segments beneath `Software\` (after stripping an optional leading
/// `WOW6432Node` segment, e.g. `HKCU\Software\Company\Game` or
/// `HKCU\Software\WOW6432Node\Company\Game`), and rejects traversal (`..` / `.`), control
/// characters, trailing slashes, and sensitive Windows subtrees (`Policies`, `Classes`,
/// `RegisteredApplications`, `Microsoft\Windows`, `Microsoft\Windows NT`,
/// `Microsoft\Command Processor`, `Microsoft\Active Setup`).
pub fn check_registry_key(raw: &str) -> Result<String> {
    if raw.contains(['\r', '\n', '\0']) {
        bail!("a registry key must be one line without control characters");
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("no registry key is named");
    }
    if trimmed.chars().count() > MAX_KEY_PATH || trimmed.chars().any(char::is_control) {
        bail!("{trimmed}: a registry key must be one line of at most {MAX_KEY_PATH} characters");
    }
    let normalized_slashes = trimmed.replace('/', "\\");
    if normalized_slashes.ends_with('\\') {
        bail!("{trimmed}: remove the trailing backslash");
    }
    let lower = normalized_slashes.to_ascii_lowercase();
    let after_hive = if lower.starts_with("hkcu\\") {
        &normalized_slashes[5..]
    } else if lower.starts_with("hkey_current_user\\") {
        &normalized_slashes[18..]
    } else {
        bail!("{trimmed}: start with HKCU\\Software\\ or HKEY_CURRENT_USER\\Software\\");
    };
    let after_hive_lower = after_hive.to_ascii_lowercase();
    let after_software = if after_hive_lower.starts_with("software\\") {
        &after_hive[9..]
    } else {
        bail!("{trimmed}: only keys under HKCU\\Software\\<Company>\\<Game> are allowed");
    };
    let segments: Vec<&str> = after_software.split('\\').collect();
    if segments.iter().any(|segment| {
        let s = segment.trim();
        s.is_empty() || s == "." || s == ".."
    }) {
        bail!("{trimmed}: empty, '.', and '..' registry path segments are not allowed");
    }
    let lower_segs: Vec<String> = segments
        .iter()
        .map(|segment| segment.trim().to_ascii_lowercase())
        .collect();
    let effective = strip_wow6432_prefix(&lower_segs);
    if effective.len() < 2 {
        bail!(
            "{trimmed}: name a specific game key with at least two segments under HKCU\\Software\\ (for example HKCU\\Software\\Company\\Game)"
        );
    }
    if is_sensitive_subtree(effective) {
        bail!("{trimmed}: sensitive Windows registry subtrees cannot be managed");
    }
    Ok(format!("HKCU\\Software\\{}", segments.join("\\")))
}

fn strip_wow6432_prefix(mut lower_segs: &[String]) -> &[String] {
    while let Some((first, rest)) = lower_segs.split_first() {
        if first == "wow6432node" {
            lower_segs = rest;
        } else {
            break;
        }
    }
    lower_segs
}

fn is_sensitive_subtree(lower_segs: &[String]) -> bool {
    let seg = |index: usize| lower_segs.get(index).map(String::as_str);
    if matches!(
        seg(0),
        Some("policies" | "classes" | "registeredapplications")
    ) {
        return true;
    }
    if seg(0) == Some("microsoft")
        && matches!(
            seg(1),
            Some("windows" | "windows nt" | "command processor" | "active setup")
        )
    {
        return true;
    }
    false
}

/// Returns the `Software\...` subkey path relative to `HKEY_CURRENT_USER` after validation.
pub fn registry_subkey(raw: &str) -> Result<String> {
    let canonical = check_registry_key(raw)?;
    Ok(canonical
        .strip_prefix("HKCU\\")
        .unwrap_or(&canonical)
        .to_owned())
}

/// Whether two registry keys are identical or one is an ancestor of the other.
pub fn registry_overlaps(a: &str, b: &str) -> bool {
    let a = normal(a);
    let b = normal(b);
    a == b
        || a.strip_prefix(&b)
            .is_some_and(|rest| rest.starts_with('\\'))
        || b.strip_prefix(&a)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// The registry keys an app lists in `game-settings-registry`, validated and normalized.
pub fn registry_keys(extra: &BTreeMap<String, Value>) -> Result<Vec<String>> {
    let list = match extra.get(REGISTRY_SETTING) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list,
        Some(_) => bail!("{REGISTRY_SETTING} must be a list of registry keys"),
    };
    let mut keys: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in list {
        let raw = entry
            .as_str()
            .with_context(|| format!("{REGISTRY_SETTING} must be a list of registry keys"))?
            .trim();
        if raw.is_empty() {
            continue;
        }
        let canonical = check_registry_key(raw)?;
        let norm = normal(&canonical);
        if !seen.insert(norm) {
            bail!("{canonical} is listed twice");
        }
        if let Some(other) = keys
            .iter()
            .find(|existing| registry_overlaps(existing, &canonical))
        {
            bail!("{other} and {canonical} overlap in the registry");
        }
        keys.push(canonical);
    }
    if keys.len() > MAX_REGISTRY_KEYS {
        bail!("at most {MAX_REGISTRY_KEYS} registry keys per app");
    }
    Ok(keys)
}

/// The store's filename for a registry key snapshot: prefixed with `reg-` and suffixed with `.json`
/// so it never collides with file copies in the same app/device store folder.
pub fn registry_store_key(canonical: &str) -> String {
    let norm = normal(canonical);
    let leaf = norm.rsplit('\\').next().unwrap_or_default();
    let clean: String = leaf
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    format!("reg-{clean}-{:08x}.json", crc32fast::hash(norm.as_bytes()))
}
