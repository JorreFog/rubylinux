//! Windows per-user registry subtree export/import for per-device game settings (issue #223).
//!
//! When Rubylight runs as a SYSTEM service, the predefined `HKEY_CURRENT_USER` handle stays
//! mapped to SYSTEM's profile even while a thread impersonates the signed-in user. Every
//! operation here therefore impersonates via [`crate::user_folder::as_user`] and opens the
//! impersonated user's hive through `RegOpenCurrentUser`, closing every handle via RAII.
use anyhow::{Context, Result, bail};
use butterpollo_session::game_settings::{
    MAX_REGISTRY_BYTES, MAX_REGISTRY_DEPTH, MAX_REGISTRY_SUBKEYS, MAX_REGISTRY_VALUES,
    RegistryNode, RegistrySnapshot, RegistryValue, registry_subkey,
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND,
        },
        Storage::FileSystem::DELETE,
        System::Registry::{
            HKEY, KEY_READ, KEY_WRITE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ,
            REG_NONE, REG_OPTION_NON_VOLATILE, REG_QWORD, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
            RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW,
            RegEnumValueW, RegOpenCurrentUser, RegOpenKeyExW, RegQueryInfoKeyW, RegSetValueExW,
        },
    },
    core::{PCWSTR, PWSTR},
};

/// Owned Win32 registry key handle closed automatically on drop.
struct OwnedHkey(HKEY);
impl Drop for OwnedHkey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is a valid opened HKEY owned exclusively by this wrapper.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn open_current_user(access: REG_SAM_FLAGS) -> Result<OwnedHkey> {
    let mut handle = HKEY::default();
    // SAFETY: `handle` is a valid out-pointer; on success `OwnedHkey` closes it on drop.
    unsafe { RegOpenCurrentUser(access.0, &mut handle) }
        .ok()
        .context("opening current user registry hive (RegOpenCurrentUser)")?;
    Ok(OwnedHkey(handle))
}

/// Exports the validated `HKCU\Software\...` registry subtree while impersonating the signed-in
/// Windows user. Returns [`RegistrySnapshot::missing`] when the key does not exist.
pub fn export_key(canonical: &str) -> Result<RegistrySnapshot> {
    let subkey = registry_subkey(canonical)?;
    let mut outcome: Option<Result<RegistrySnapshot>> = None;
    crate::user_folder::as_user(&mut || {
        outcome = Some(export_subkey_on_current_user(&subkey));
    })
    .context("impersonating signed-in user to read registry settings")?;
    outcome.context("registry export closure did not run")?
}

/// Imports (or deletes when `!snapshot.existed`) the validated `HKCU\Software\...` registry
/// subtree while impersonating the signed-in Windows user.
pub fn import_key(canonical: &str, snapshot: &RegistrySnapshot) -> Result<()> {
    let subkey = registry_subkey(canonical)?;
    snapshot.validate()?;
    // Enforce serialized byte ceiling before touching the registry.
    let _ = snapshot.to_json_bytes()?;
    let mut outcome: Option<Result<()>> = None;
    crate::user_folder::as_user(&mut || {
        outcome = Some(import_subkey_on_current_user(&subkey, snapshot));
    })
    .context("impersonating signed-in user to write registry settings")?;
    outcome.context("registry import closure did not run")?
}

/// Like [`export_key`] without impersonation, for tests running as the current user.
pub fn export_key_unimpersonated(canonical: &str) -> Result<RegistrySnapshot> {
    let subkey = registry_subkey(canonical)?;
    export_subkey_on_current_user(&subkey)
}

/// Like [`import_key`] without impersonation, for tests running as the current user.
pub fn import_key_unimpersonated(canonical: &str, snapshot: &RegistrySnapshot) -> Result<()> {
    let subkey = registry_subkey(canonical)?;
    snapshot.validate()?;
    let _ = snapshot.to_json_bytes()?;
    import_subkey_on_current_user(&subkey, snapshot)
}

fn export_subkey_on_current_user(subkey: &str) -> Result<RegistrySnapshot> {
    let hkcu = open_current_user(KEY_READ)?;
    let wide = to_wide(subkey);
    let mut handle = HKEY::default();
    // SAFETY: `hkcu.0` is an open registry hive, `wide` is NUL-terminated, and `handle` is valid.
    let status = unsafe {
        RegOpenKeyExW(
            hkcu.0,
            PCWSTR(wide.as_ptr()),
            Some(0),
            KEY_READ,
            &mut handle,
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Ok(RegistrySnapshot::missing());
    }
    status
        .ok()
        .with_context(|| format!("opening HKCU\\{subkey}"))?;
    let root_key = OwnedHkey(handle);
    let mut total_values = 0usize;
    let mut total_subkeys = 0usize;
    let mut total_bytes = 0usize;
    let root = read_node(
        root_key.0,
        0,
        &mut total_values,
        &mut total_subkeys,
        &mut total_bytes,
    )
    .with_context(|| format!("exporting HKCU\\{subkey}"))?;
    let snapshot = RegistrySnapshot::existing(root);
    // Verify serialized size stays within MAX_REGISTRY_BYTES.
    let _ = snapshot.to_json_bytes()?;
    Ok(snapshot)
}

fn read_node(
    key: HKEY,
    depth: usize,
    total_values: &mut usize,
    total_subkeys: &mut usize,
    total_bytes: &mut usize,
) -> Result<RegistryNode> {
    if depth > MAX_REGISTRY_DEPTH {
        bail!("registry subtree exceeds maximum depth of {MAX_REGISTRY_DEPTH}");
    }
    let mut max_subkey_len = 0u32;
    let mut max_value_name_len = 0u32;
    let mut max_value_len = 0u32;
    // SAFETY: `key` is a valid open HKEY and all out-pointers are valid stack locals.
    unsafe {
        RegQueryInfoKeyW(
            key,
            None,
            None,
            None,
            None,
            Some(&mut max_subkey_len),
            None,
            None,
            Some(&mut max_value_name_len),
            Some(&mut max_value_len),
            None,
            None,
        )
    }
    .ok()
    .context("querying registry key info")?;

    if max_value_len as usize > MAX_REGISTRY_BYTES {
        bail!("registry value is {max_value_len} bytes, exceeding the 1 MiB limit");
    }

    let mut node = RegistryNode::default();
    let mut name_buf = vec![0u16; (max_value_name_len as usize).max(256) + 2];
    let mut data_buf = vec![0u8; (max_value_len as usize).max(64)];

    for index in 0u32.. {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut raw_type = 0u32;
        // SAFETY: `key` is open; `name_buf` and `data_buf` remain live and writable for the call.
        let mut status = unsafe {
            RegEnumValueW(
                key,
                index,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut raw_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if status == ERROR_MORE_DATA {
            let needed = data_len as usize;
            if needed > MAX_REGISTRY_BYTES {
                bail!("registry value is {needed} bytes, exceeding the 1 MiB limit");
            }
            if needed > data_buf.len() {
                data_buf.resize(needed, 0);
            }
            if name_buf.len() < 16_385 {
                name_buf.resize(16_385, 0);
            }
            name_len = name_buf.len() as u32;
            data_len = data_buf.len() as u32;
            // SAFETY: resized buffers are valid and writable for the retry call.
            status = unsafe {
                RegEnumValueW(
                    key,
                    index,
                    Some(PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    Some(&mut raw_type),
                    Some(data_buf.as_mut_ptr()),
                    Some(&mut data_len),
                )
            };
        }
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        status.ok().context("enumerating registry values")?;

        *total_values += 1;
        if *total_values > MAX_REGISTRY_VALUES {
            bail!("registry subtree exceeds maximum of {MAX_REGISTRY_VALUES} values");
        }
        let data = &data_buf[..data_len as usize];
        *total_bytes = total_bytes.saturating_add(data.len());
        if *total_bytes > MAX_REGISTRY_BYTES {
            bail!("registry subtree exceeds 1 MiB limit");
        }
        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let value = decode_value(&name, REG_VALUE_TYPE(raw_type), data)?;
        node.values.insert(name, value);
    }

    let mut subkey_buf = vec![0u16; (max_subkey_len as usize).max(256) + 2];
    for index in 0u32.. {
        let mut subkey_len = subkey_buf.len() as u32;
        // SAFETY: `key` is open and `subkey_buf` is valid and writable for the call.
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index,
                Some(PWSTR(subkey_buf.as_mut_ptr())),
                &mut subkey_len,
                None,
                None,
                None,
                None,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        status.ok().context("enumerating registry subkeys")?;
        *total_subkeys += 1;
        if *total_subkeys > MAX_REGISTRY_SUBKEYS {
            bail!("registry subtree exceeds maximum of {MAX_REGISTRY_SUBKEYS} subkeys");
        }
        let child_name = String::from_utf16_lossy(&subkey_buf[..subkey_len as usize]);
        let child_wide = to_wide(&child_name);
        let mut child_handle = HKEY::default();
        // SAFETY: `key` is open, `child_wide` is NUL-terminated, and `child_handle` is closed by OwnedHkey.
        let open_status = unsafe {
            RegOpenKeyExW(
                key,
                PCWSTR(child_wide.as_ptr()),
                Some(0),
                KEY_READ,
                &mut child_handle,
            )
        };
        open_status
            .ok()
            .with_context(|| format!("opening subkey {child_name:?}"))?;
        let child_key = OwnedHkey(child_handle);
        let child_node = read_node(
            child_key.0,
            depth + 1,
            total_values,
            total_subkeys,
            total_bytes,
        )?;
        node.subkeys.insert(child_name, child_node);
    }

    Ok(node)
}

fn decode_utf16_le(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&chunk| u16::from_le_bytes(chunk))
        .collect()
}

fn decode_value(_name: &str, reg_type: REG_VALUE_TYPE, data: &[u8]) -> Result<RegistryValue> {
    match reg_type {
        REG_SZ => {
            let mut units = decode_utf16_le(data);
            if let Some(pos) = units.iter().position(|&unit| unit == 0) {
                units.truncate(pos);
            }
            Ok(RegistryValue::Sz(String::from_utf16_lossy(&units)))
        }
        REG_EXPAND_SZ => {
            let mut units = decode_utf16_le(data);
            if let Some(pos) = units.iter().position(|&unit| unit == 0) {
                units.truncate(pos);
            }
            Ok(RegistryValue::ExpandSz(String::from_utf16_lossy(&units)))
        }
        REG_MULTI_SZ => {
            let mut units = decode_utf16_le(data);
            while units.last() == Some(&0) {
                units.pop();
            }
            if units.is_empty() {
                return Ok(RegistryValue::MultiSz(Vec::new()));
            }
            let items = units
                .split(|unit| *unit == 0)
                .map(String::from_utf16_lossy)
                .collect();
            Ok(RegistryValue::MultiSz(items))
        }
        REG_DWORD => {
            if let Ok(bytes) = <[u8; 4]>::try_from(data) {
                Ok(RegistryValue::Dword(u32::from_le_bytes(bytes)))
            } else {
                Ok(RegistryValue::raw(REG_DWORD.0, data))
            }
        }
        REG_QWORD => {
            if let Ok(bytes) = <[u8; 8]>::try_from(data) {
                Ok(RegistryValue::Qword(u64::from_le_bytes(bytes)))
            } else {
                Ok(RegistryValue::raw(REG_QWORD.0, data))
            }
        }
        REG_BINARY => Ok(RegistryValue::binary(data)),
        REG_NONE => Ok(RegistryValue::none(data)),
        other => Ok(RegistryValue::raw(other.0, data)),
    }
}

fn import_subkey_on_current_user(subkey: &str, snapshot: &RegistrySnapshot) -> Result<()> {
    let access = REG_SAM_FLAGS(KEY_READ.0 | KEY_WRITE.0 | DELETE.0);
    let hkcu = open_current_user(access)?;
    let wide = to_wide(subkey);
    if !snapshot.existed {
        // SAFETY: `hkcu.0` is an open registry hive and `wide` is NUL-terminated.
        let deleted = unsafe { RegDeleteTreeW(hkcu.0, PCWSTR(wide.as_ptr())) };
        if deleted != ERROR_FILE_NOT_FOUND && deleted != ERROR_PATH_NOT_FOUND {
            deleted
                .ok()
                .with_context(|| format!("clearing HKCU\\{subkey}"))?;
        }
        return Ok(());
    }
    let root = snapshot
        .root
        .as_ref()
        .context("registry snapshot marked existed without root node")?;
    // Open or create `subkey` in place so another process holding an open HKEY to `subkey`
    // does not trigger ERROR_KEY_DELETED (1018) on a delete-then-recreate cycle.
    let mut handle = HKEY::default();
    // SAFETY: `hkcu.0` is open, `wide` is NUL-terminated, and `handle` is closed by OwnedHkey.
    unsafe {
        RegCreateKeyExW(
            hkcu.0,
            PCWSTR(wide.as_ptr()),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            access,
            None,
            &mut handle,
            None,
        )
    }
    .ok()
    .with_context(|| format!("opening or creating HKCU\\{subkey}"))?;
    let root_key = OwnedHkey(handle);
    // Clear existing child subkeys and values without deleting `root_key` itself.
    // SAFETY: `root_key.0` is open with KEY_READ | KEY_WRITE | DELETE and `lpSubKey` is null.
    let cleared = unsafe { RegDeleteTreeW(root_key.0, PCWSTR::null()) };
    if cleared != ERROR_FILE_NOT_FOUND && cleared != ERROR_PATH_NOT_FOUND {
        cleared
            .ok()
            .with_context(|| format!("clearing children of HKCU\\{subkey}"))?;
    }
    clear_key_values(root_key.0).with_context(|| format!("clearing values of HKCU\\{subkey}"))?;
    write_node_contents(root_key.0, root, 0).with_context(|| format!("importing HKCU\\{subkey}"))
}

fn clear_key_values(key: HKEY) -> Result<()> {
    let mut max_value_name_len = 0u32;
    // SAFETY: `key` is open and `max_value_name_len` is a valid stack local.
    unsafe {
        RegQueryInfoKeyW(
            key,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(&mut max_value_name_len),
            None,
            None,
            None,
        )
    }
    .ok()
    .context("querying registry key value count")?;
    let mut name_buf = vec![0u16; (max_value_name_len as usize).max(256) + 2];
    let mut names: Vec<Vec<u16>> = Vec::new();
    for index in 0u32.. {
        let mut name_len = name_buf.len() as u32;
        // SAFETY: `key` is open and `name_buf` is valid and writable for the call.
        let mut status = unsafe {
            RegEnumValueW(
                key,
                index,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if status == ERROR_MORE_DATA {
            if name_buf.len() < 16_385 {
                name_buf.resize(16_385, 0);
            }
            name_len = name_buf.len() as u32;
            // SAFETY: resized `name_buf` is valid and writable for the retry call.
            status = unsafe {
                RegEnumValueW(
                    key,
                    index,
                    Some(PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    None,
                    None,
                    None,
                )
            };
        }
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        status
            .ok()
            .context("enumerating registry values to clear")?;
        let mut wide_name = name_buf[..name_len as usize].to_vec();
        wide_name.push(0);
        names.push(wide_name);
    }
    for wide_name in names {
        // SAFETY: `key` is open with KEY_WRITE and `wide_name` is NUL-terminated.
        let status = unsafe { RegDeleteValueW(key, PCWSTR(wide_name.as_ptr())) };
        if status != ERROR_FILE_NOT_FOUND {
            status.ok().context("deleting existing registry value")?;
        }
    }
    Ok(())
}

fn write_node(parent: HKEY, name: &str, node: &RegistryNode, depth: usize) -> Result<()> {
    if depth > MAX_REGISTRY_DEPTH {
        bail!("registry subtree exceeds maximum depth of {MAX_REGISTRY_DEPTH}");
    }
    let wide = to_wide(name);
    let mut handle = HKEY::default();
    // SAFETY: `parent` is open, `wide` is NUL-terminated, and `handle` is closed by OwnedHkey.
    unsafe {
        RegCreateKeyExW(
            parent,
            PCWSTR(wide.as_ptr()),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut handle,
            None,
        )
    }
    .ok()
    .with_context(|| format!("creating registry key {name:?}"))?;
    let key = OwnedHkey(handle);
    write_node_contents(key.0, node, depth)
}

fn write_node_contents(key: HKEY, node: &RegistryNode, depth: usize) -> Result<()> {
    if depth > MAX_REGISTRY_DEPTH {
        bail!("registry subtree exceeds maximum depth of {MAX_REGISTRY_DEPTH}");
    }
    for (val_name, value) in &node.values {
        let wide_val = to_wide(val_name);
        let (reg_type, bytes) = encode_value(value)?;
        // SAFETY: `key` is open, `wide_val` is NUL-terminated, and `bytes` is a valid slice.
        unsafe {
            RegSetValueExW(
                key,
                PCWSTR(wide_val.as_ptr()),
                Some(0),
                reg_type,
                Some(&bytes),
            )
        }
        .ok()
        .with_context(|| format!("writing registry value {val_name:?}"))?;
    }

    for (child_name, child_node) in &node.subkeys {
        write_node(key, child_name, child_node, depth + 1)?;
    }
    Ok(())
}

fn encode_utf16_le(units: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(units.len() * 2);
    for unit in units {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn encode_value(value: &RegistryValue) -> Result<(REG_VALUE_TYPE, Vec<u8>)> {
    match value {
        RegistryValue::Sz(text) => Ok((REG_SZ, encode_utf16_le(&to_wide(text)))),
        RegistryValue::ExpandSz(text) => Ok((REG_EXPAND_SZ, encode_utf16_le(&to_wide(text)))),
        RegistryValue::MultiSz(items) => {
            let mut units = Vec::new();
            for item in items {
                units.extend(item.encode_utf16());
                units.push(0);
            }
            if units.is_empty() {
                units.push(0);
            }
            units.push(0);
            Ok((REG_MULTI_SZ, encode_utf16_le(&units)))
        }
        RegistryValue::Dword(v) => Ok((REG_DWORD, v.to_le_bytes().to_vec())),
        RegistryValue::Qword(v) => Ok((REG_QWORD, v.to_le_bytes().to_vec())),
        RegistryValue::Binary(encoded) => Ok((REG_BINARY, RegistryValue::decode_hex(encoded)?)),
        RegistryValue::None(encoded) => Ok((REG_NONE, RegistryValue::decode_hex(encoded)?)),
        RegistryValue::Raw { reg_type, data } => {
            Ok((REG_VALUE_TYPE(*reg_type), RegistryValue::decode_hex(data)?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(1);

    struct TempRegKey(String);
    impl TempRegKey {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let pid = std::process::id();
            Self(format!(
                r"HKCU\Software\RubylightTest\RegSettings_{pid}_{id}"
            ))
        }
    }
    impl Drop for TempRegKey {
        fn drop(&mut self) {
            let _ = import_key_unimpersonated(&self.0, &RegistrySnapshot::missing());
        }
    }

    #[test]
    fn round_trips_all_registry_value_types_subkeys_and_nonexistent_restore() {
        let key = TempRegKey::new();
        // Before creation: exports as nonexistent.
        let initial = export_key_unimpersonated(&key.0).unwrap();
        assert_eq!(initial, RegistrySnapshot::missing());

        // Populate every supported type + nested subkey.
        let mut child = RegistryNode::default();
        child
            .values
            .insert("Raw".into(), RegistryValue::binary(&[1, 2, 3, 255]));
        child
            .values
            .insert("EmptyNone".into(), RegistryValue::none(&[]));
        let mut root = RegistryNode::default();
        root.values
            .insert("StringVal".into(), RegistryValue::Sz("1920x1080".into()));
        root.values.insert(
            "ExpandVal".into(),
            RegistryValue::ExpandSz("%LOCALAPPDATA%\\MyGame".into()),
        );
        root.values.insert(
            "MultiVal".into(),
            RegistryValue::MultiSz(vec!["One".into(), "Two".into()]),
        );
        root.values
            .insert("DwordVal".into(), RegistryValue::Dword(120));
        root.values.insert(
            "QwordVal".into(),
            RegistryValue::Qword(0x0123_4567_89ab_cdef),
        );
        root.subkeys.insert("Video".into(), child);

        let expected = RegistrySnapshot::existing(root);
        import_key_unimpersonated(&key.0, &expected).unwrap();

        let exported = export_key_unimpersonated(&key.0).unwrap();
        assert_eq!(exported, expected);

        // Restoring a nonexistent snapshot deletes the entire subtree cleanly.
        import_key_unimpersonated(&key.0, &RegistrySnapshot::missing()).unwrap();
        assert_eq!(
            export_key_unimpersonated(&key.0).unwrap(),
            RegistrySnapshot::missing()
        );
    }

    #[test]
    fn rejects_sensitive_registry_subtrees_before_touching_windows() {
        assert!(export_key_unimpersonated(r"HKCU\Software\Policies\Test").is_err());
        assert!(
            import_key_unimpersonated(
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                &RegistrySnapshot::missing()
            )
            .is_err()
        );
    }

    #[test]
    fn import_in_place_succeeds_while_another_handle_is_held_open() {
        let key = TempRegKey::new();
        let mut stale_child = RegistryNode::default();
        stale_child
            .values
            .insert("OldChildVal".into(), RegistryValue::Dword(7));
        let mut initial_root = RegistryNode::default();
        initial_root
            .values
            .insert("StaleVal".into(), RegistryValue::Sz("old".into()));
        initial_root
            .values
            .insert("Shared".into(), RegistryValue::Dword(1));
        initial_root.subkeys.insert("StaleSub".into(), stale_child);
        import_key_unimpersonated(&key.0, &RegistrySnapshot::existing(initial_root)).unwrap();

        // Hold an open HKEY to `subkey` (as a running app or Explorer would).
        let subkey = registry_subkey(&key.0).unwrap();
        let hkcu = open_current_user(KEY_READ).unwrap();
        let wide = to_wide(&subkey);
        let mut held = HKEY::default();
        // SAFETY: `hkcu.0` is open and `wide` is NUL-terminated.
        unsafe { RegOpenKeyExW(hkcu.0, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut held) }
            .ok()
            .unwrap();
        let _held_guard = OwnedHkey(held);

        let mut replacement = RegistryNode::default();
        replacement
            .values
            .insert("Shared".into(), RegistryValue::Dword(2));
        replacement
            .values
            .insert("FreshVal".into(), RegistryValue::Sz("new".into()));
        let expected = RegistrySnapshot::existing(replacement);

        // Must overwrite cleanly in place without ERROR_KEY_DELETED (1018).
        import_key_unimpersonated(&key.0, &expected).unwrap();
        assert_eq!(export_key_unimpersonated(&key.0).unwrap(), expected);
    }

    #[test]
    fn decode_value_truncates_embedded_nuls_and_round_trips_uncommon_types() {
        let with_embedded_nul =
            encode_utf16_le(&[b'a' as u16, b'b' as u16, 0, b'c' as u16, b'd' as u16, 0]);
        assert_eq!(
            decode_value("Sz", REG_SZ, &with_embedded_nul).unwrap(),
            RegistryValue::Sz("ab".into())
        );
        assert_eq!(
            decode_value("Exp", REG_EXPAND_SZ, &with_embedded_nul).unwrap(),
            RegistryValue::ExpandSz("ab".into())
        );

        // Uncommon type (REG_DWORD_BIG_ENDIAN = 5) round-trips cleanly via RegistryValue::Raw.
        let key = TempRegKey::new();
        let mut root = RegistryNode::default();
        root.values.insert(
            "BigEndian".into(),
            RegistryValue::raw(5, &[0x00, 0x00, 0x01, 0x02]),
        );
        let expected = RegistrySnapshot::existing(root);
        import_key_unimpersonated(&key.0, &expected).unwrap();
        assert_eq!(export_key_unimpersonated(&key.0).unwrap(), expected);
    }
}
