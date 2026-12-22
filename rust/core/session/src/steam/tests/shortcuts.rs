//! Tests for non-Steam shortcuts (`shortcuts.vdf`) discovery, launch IDs, artwork, and sync.
use super::super::shortcuts::{crc32_ieee, legacy_shortcut_appid, parse_shortcuts};
use super::super::*;
use super::*;
use butterpollo_config::config::Config;
use serde_json::json;
use std::collections::HashMap;

fn int32(key: &str, value: u32) -> Vec<u8> {
    let mut out = vec![0x02];
    out.extend(key.as_bytes());
    out.push(0);
    out.extend(value.to_le_bytes());
    out
}

fn shortcuts_vdf(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut out = object("shortcuts", entries);
    out.push(0x08);
    out
}

fn write_shortcuts(root: &Path, user: &str, bytes: &[u8]) {
    let dir = root.join("userdata").join(user).join("config");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("shortcuts.vdf"), bytes).unwrap();
}

fn shortcut_game(appid: u32, name: &str, last_played: u64) -> Game {
    Game {
        appid,
        name: name.into(),
        app_type: "shortcut".into(),
        install_dir: PathBuf::from(format!("C:\\Games\\{name}")),
        library_path: PathBuf::from("C:\\Steam"),
        installed: true,
        last_played,
        history: true,
        shortcut: true,
        ..Default::default()
    }
}

#[test]
fn crc32_ieee_matches_standard_check_value_and_sets_shortcut_high_bit() {
    assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32_ieee(b""), 0);
    let id = legacy_shortcut_appid(r#""C:\Games\Celeste\Celeste.exe""#, "Celeste");
    assert_ne!(id & 0x8000_0000, 0);
    assert_eq!(
        id,
        crc32_ieee(br#""C:\Games\Celeste\Celeste.exe"Celeste"#) | 0x8000_0000
    );
}

#[test]
fn binary_shortcuts_vdf_parses_valid_entries_filters_invalid_and_handles_legacy_ids() {
    let temp = tempfile::tempdir().unwrap();
    let steam = temp.path().join("Steam");
    let game_dir = temp.path().join("Games").join("Retro");
    let start_dir = temp.path().join("Games").join("RetroStart");
    std::fs::create_dir_all(&game_dir).unwrap();
    std::fs::create_dir_all(&start_dir).unwrap();
    let exe_a = game_dir.join("retro.exe");
    let exe_b = game_dir.join("legacy.exe");
    let icon_png = game_dir.join("cover.png");
    let icon_ico = game_dir.join("cover.ico");
    std::fs::write(&exe_a, b"MZ").unwrap();
    std::fs::write(&exe_b, b"MZ").unwrap();
    std::fs::write(&icon_png, b"png").unwrap();
    std::fs::write(&icon_ico, b"ico").unwrap();

    let quoted_exe_a = format!("\"{}\"", exe_a.display());
    let quoted_start = format!("\"{}\\\\\"", start_dir.display());
    let quoted_exe_b = format!("\"{}\"", exe_b.display());

    let data = shortcuts_vdf(&[
        // Valid shortcut with explicit appid, StartDir, icon PNG, LastPlayTime, and tags.
        object(
            "0",
            &[
                int32("appid", 0x8123_4567),
                text("AppName", "Retro Game"),
                text("Exe", &quoted_exe_a),
                text("StartDir", &quoted_start),
                text("icon", &icon_png.to_string_lossy()),
                int32("IsHidden", 0),
                int32("LastPlayTime", 1_700_000_500),
                object("tags", &[text("0", "Favorites")]),
            ],
        ),
        // Missing appid (CRC32 fallback), lowercase keys, missing StartDir -> parent of Exe,
        // and unsupported .ico icon ignored.
        object(
            "1",
            &[
                text("appname", "Legacy Tool"),
                text("exe", &quoted_exe_b),
                text("startdir", ""),
                text("Icon", &icon_ico.to_string_lossy()),
                int32("ishidden", 0),
                int32("lastplaytime", 1_700_000_100),
            ],
        ),
        // Hidden shortcut -> skipped.
        object(
            "2",
            &[
                int32("appid", 0x8000_0010),
                text("AppName", "Hidden Game"),
                text("Exe", &quoted_exe_a),
                int32("IsHidden", 1),
            ],
        ),
        // Missing exe on disk -> skipped.
        object(
            "3",
            &[
                int32("appid", 0x8000_0011),
                text("AppName", "Gone Game"),
                text("Exe", &game_dir.join("missing.exe").to_string_lossy()),
            ],
        ),
        // Network share path -> skipped before touching the share.
        object(
            "4",
            &[
                int32("appid", 0x8000_0012),
                text("AppName", "Remote Share"),
                text("Exe", r"\\attacker\share\game.exe"),
            ],
        ),
        // Relative path -> skipped.
        object(
            "5",
            &[
                int32("appid", 0x8000_0013),
                text("AppName", "Relative"),
                text("Exe", r"relative\game.exe"),
            ],
        ),
        // Empty AppName -> skipped.
        object(
            "6",
            &[
                int32("appid", 0x8000_0014),
                text("AppName", "   "),
                text("Exe", &quoted_exe_a),
            ],
        ),
    ]);

    let parsed = parse_shortcuts(&data, &steam).expect("valid shortcuts.vdf");
    assert_eq!(parsed.len(), 2);

    assert_eq!(parsed[0].appid, 0x8123_4567);
    assert_eq!(parsed[0].name, "Retro Game");
    assert_eq!(parsed[0].app_type, "shortcut");
    assert!(parsed[0].shortcut);
    assert!(parsed[0].installed);
    assert!(parsed[0].history);
    assert_eq!(parsed[0].last_played, 1_700_000_500);
    assert!(same_path(&parsed[0].install_dir, &start_dir));
    assert!(same_path(&parsed[0].library_path, &steam));
    let parsed_icon = parsed[0].icon_path.as_deref().unwrap();
    assert!(same_path(parsed_icon, &icon_png));

    let expected_legacy = legacy_shortcut_appid(&quoted_exe_b, "Legacy Tool");
    assert_eq!(parsed[1].appid, expected_legacy);
    assert_eq!(parsed[1].name, "Legacy Tool");
    assert!(same_path(&parsed[1].install_dir, &game_dir));
    assert_eq!(parsed[1].icon_path, None);
    assert_eq!(parsed[1].last_played, 1_700_000_100);
}

#[test]
fn empty_and_malformed_shortcuts_vdf_are_told_apart() {
    let root = Path::new(r"C:\Steam");
    // Standard Steam empty file: \x00shortcuts\x00\x08\x08.
    let empty = parse_shortcuts(b"\x00shortcuts\x00\x08\x08", root).unwrap();
    assert!(empty.is_empty());
    // Third-party writer omitting outer root 0x08.
    let short = parse_shortcuts(b"\x00shortcuts\x00\x08", root).unwrap();
    assert!(short.is_empty());
    // Empty, truncated, wrong root key, or trailing garbage fail parsing.
    for bad in [
        &b""[..],
        b"\x00shortcuts\x00",
        b"\x00shortcuts\x00\x000\x00\x01AppName\x00Foo\x00",
        b"\x00other\x00\x08\x08",
        b"\x00shortcuts\x00\x08\x08junk",
        b"\xff\xfe",
    ] {
        assert!(parse_shortcuts(bad, root).is_none(), "{bad:?}");
    }
}

#[test]
fn shortcut_discovery_dedups_users_preserves_store_games_and_finds_grid_art() {
    let temp = tempfile::tempdir().unwrap();
    let steam = temp.path().join("Steam");
    let apps = steam.join("steamapps");
    let store_dir = apps.join("common").join("Dota 2");
    let game_dir = temp.path().join("Games").join("HadesLocal");
    std::fs::create_dir_all(&store_dir).unwrap();
    std::fs::create_dir_all(&game_dir).unwrap();
    std::fs::write(
        apps.join("appmanifest_570.acf"),
        "\"AppState\" { \"appid\" \"570\" \"name\" \"Dota 2\" \"installdir\" \"Dota 2\" }",
    )
    .unwrap();
    let exe = game_dir.join("hades.exe");
    let icon = game_dir.join("icon.png");
    std::fs::write(&exe, b"MZ").unwrap();
    std::fs::write(&icon, b"png").unwrap();

    let shortcut_id = 0x89AB_CDEFu32;
    // User 1 has an older last_played and a bogus shortcut colliding with store app 570.
    write_shortcuts(
        &steam,
        "1001",
        &shortcuts_vdf(&[
            object(
                "0",
                &[
                    int32("appid", 570),
                    text("AppName", "Fake Dota"),
                    text("Exe", &exe.to_string_lossy()),
                ],
            ),
            object(
                "1",
                &[
                    int32("appid", shortcut_id),
                    text("AppName", "Hades Old"),
                    text("Exe", &exe.to_string_lossy()),
                    text("icon", &icon.to_string_lossy()),
                    int32("LastPlayTime", 100),
                ],
            ),
        ]),
    );
    // User 2 has the same shortcut with a newer LastPlayTime and custom grid portrait art.
    write_shortcuts(
        &steam,
        "2002",
        &shortcuts_vdf(&[object(
            "0",
            &[
                int32("appid", shortcut_id),
                text("AppName", "Hades Local"),
                text("Exe", &exe.to_string_lossy()),
                int32("LastPlayTime", 900),
            ],
        )]),
    );
    let grid = steam.join("userdata/2002/config/grid");
    std::fs::create_dir_all(&grid).unwrap();
    let grid_portrait = grid.join(format!("{shortcut_id}p.png"));
    std::fs::write(&grid_portrait, b"png").unwrap();

    // Default discover_checked keeps shortcuts out.
    let without = discover_checked(std::slice::from_ref(&steam));
    assert_eq!(without.games.len(), 1);
    assert_eq!(without.games[0].appid, 570);
    assert!(!without.games[0].shortcut);

    // Opt-in discover_checked_with merges shortcuts without overwriting store app 570.
    let with = discover_checked_with(std::slice::from_ref(&steam), true);
    assert!(!with.incomplete);
    assert!(!with.unreadable_shortcuts);
    assert_eq!(with.games.len(), 2);

    let store = with.games.iter().find(|g| g.appid == 570).unwrap();
    assert_eq!(store.name, "Dota 2");
    assert!(!store.shortcut);

    let sc = with.games.iter().find(|g| g.appid == shortcut_id).unwrap();
    assert_eq!(sc.name, "Hades Local");
    assert!(sc.shortcut);
    assert_eq!(sc.last_played, 900);
    let sc_portrait = sc.portrait_path.as_deref().unwrap();
    assert!(same_path(sc_portrait, &grid_portrait));
    // Preserved icon fallback from user 1 when user 2 had none and grid had no icon.
    let sc_icon = sc.icon_path.as_deref().unwrap();
    assert!(same_path(sc_icon, &icon));
    let sc_art = sc.artwork().unwrap();
    assert!(same_path(sc_art, &grid_portrait));
}

#[test]
fn shortcut_launch_command_uses_64bit_rungameid_and_round_trips_through_game_of() {
    let appid = 0x8000_1234u32;
    let rungameid = shortcut_rungameid(appid);
    assert_eq!(rungameid, (u64::from(appid) << 32) | 0x0200_0000);

    let sc = shortcut_game(appid, "Emulator", 500);
    let cmd = launch_command_for(&sc);
    let expected = format!("cmd /c start \"\" steam://rungameid/{rungameid}");
    assert_eq!(cmd, expected);

    let store = game(570, "Dota 2", 500);
    assert_eq!(launch_command_for(&store), launch_command(570));

    // Only the 64-bit command is enough for game_of and launched_through_steam.
    let manual = json!({"name": "Emulator", "cmd": cmd});
    assert_eq!(game_of(&manual), Some(appid));
    assert!(launched_through_steam(&manual));

    // Normal 32-bit rungameid still decodes directly; non-shortcut 64-bit values return None.
    assert_eq!(
        game_of(&json!({"cmd": "cmd /c start \"\" steam://rungameid/570"})),
        Some(570)
    );
    let not_shortcut_64 = (1u64 << 32) | 0x0100_0000;
    assert_eq!(
        game_of(&json!({"cmd": format!("steam://rungameid/{not_shortcut_64}")})),
        None
    );
}

#[test]
fn include_shortcuts_setting_controls_selection_and_clean_reconcile_removal() {
    let default_settings = Settings::from_config(&Config::default());
    assert!(!default_settings.include_shortcuts);
    let enabled_config = Config::parse("steam_include_shortcuts = true").unwrap();
    let enabled_settings = Settings::from_config(&enabled_config);
    assert!(enabled_settings.include_shortcuts);

    let store = game(570, "Dota 2", 100);
    let sc = shortcut_game(0x8000_0042, "Non-Steam Game", 200);
    let catalog = [store.clone(), sc.clone()];

    // Even with include_tools = true, shortcuts stay out unless include_shortcuts = true.
    let mut tools_only = default_settings.clone();
    tools_only.include_tools = true;
    let ids = |s: &Settings| {
        select(&catalog, s, 1000)
            .iter()
            .map(|g| g.appid)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&tools_only), [570]);
    assert_eq!(ids(&enabled_settings), [570, 0x8000_0042]);

    // Syncing with include_shortcuts = true adds the shortcut with 64-bit rungameid and type.
    let mut apps = vec![];
    assert!(reconcile(
        &mut apps,
        &[&store, &sc],
        &enabled_settings,
        &HashMap::new(),
        &[]
    ));
    assert_eq!(apps.len(), 2);
    let synced_sc = apps
        .iter()
        .find(|a| a["steam-app-type"] == "shortcut")
        .unwrap();
    assert_eq!(synced_sc["cmd"], launch_command_for(&sc));
    assert_eq!(synced_sc["synced-by"], "steam");

    // Turning include_shortcuts back off cleanly removes only the synced shortcut.
    assert!(reconcile(
        &mut apps,
        &[&store],
        &default_settings,
        &HashMap::new(),
        &[]
    ));
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["steam-id"], "570");
}

#[test]
fn unreadable_shortcuts_vdf_preserves_synced_shortcuts_without_blocking_clean_libraries() {
    let temp = tempfile::tempdir().unwrap();
    let steam = temp.path().join("Steam");
    let apps_dir = steam.join("steamapps");
    std::fs::create_dir_all(apps_dir.join("common")).unwrap();
    // Corrupt shortcuts.vdf.
    write_shortcuts(
        &steam,
        "1001",
        b"\x00shortcuts\x00\x000\x00\x01AppName\x00Truncated",
    );

    // With include_shortcuts = false, the corrupt file is not read and discovery stays clean.
    let ignored = discover_checked(std::slice::from_ref(&steam));
    assert!(!ignored.incomplete);
    assert!(!ignored.unreadable_shortcuts);

    // With include_shortcuts = true, unreadable_shortcuts protects synced shortcuts from deletion,
    // while normal uninstalled Steam games in readable_libraries can still be removed.
    let broken = discover_checked_with(std::slice::from_ref(&steam), true);
    assert!(broken.unreadable_shortcuts);
    assert!(broken.incomplete);

    let sc_app = json!({
        "name": "Saved Shortcut",
        "uuid": canonical_uuid(0x8000_0055),
        "steam-id": 0x8000_0055u32.to_string(),
        "steam-managed": "auto",
        "synced-by": "steam",
        "steam-app-type": "shortcut",
        "steam-install-dir": "C:/Games/Saved",
    });
    let store_dir = apps_dir
        .join("common")
        .join("Dota 2")
        .to_string_lossy()
        .replace('\\', "/");
    let store_app = json!({
        "name": "Removed Store Game",
        "uuid": canonical_uuid(570),
        "steam-id": "570",
        "steam-managed": "auto",
        "synced-by": "steam",
        "steam-app-type": "game",
        "steam-install-dir": store_dir,
    });
    assert!(!broken.allows_removal(&sc_app, Some(0x8000_0055)));
    assert!(broken.allows_removal(&store_app, Some(570)));

    let config = Config::parse("steam_include_shortcuts = true").unwrap();
    let settings = Settings::from_config(&config);
    let mut apps = vec![sc_app.clone(), store_app];
    assert!(reconcile_checked(
        &mut apps,
        &[],
        &settings,
        &HashMap::new(),
        &[],
        &broken
    ));
    assert_eq!(apps, [sc_app]);

    // Conversely, an unplugged Steam library drive does not block deleting a shortcut when
    // shortcuts.vdf itself read cleanly.
    let partial_drive = Discovery {
        unreadable_libraries: vec![PathBuf::from(r"D:\SteamLibrary\steamapps")],
        incomplete: true,
        unreadable_shortcuts: false,
        ..Default::default()
    };
    assert!(partial_drive.allows_removal(&apps[0], Some(0x8000_0055)));
}

#[test]
fn is_shortcut_app_recognizes_manual_and_hand_authored_64bit_rungameid() {
    let manual_shortcut = json!({
        "name": "Manual Shortcut",
        "steam-id": 0x8000_0055u32.to_string(),
        "steam-managed": "manual",
        "cmd": format!("cmd /c start \"\" steam://rungameid/{}", shortcut_rungameid(0x8000_0055)),
    });
    assert!(is_shortcut_app(&manual_shortcut));
    assert_eq!(game_of(&manual_shortcut), Some(0x8000_0055));

    let store_game = json!({
        "name": "Dota 2",
        "steam-id": "570",
        "steam-managed": "manual",
        "cmd": "cmd /c start \"\" steam://rungameid/570",
    });
    assert!(!is_shortcut_app(&store_game));
}

#[test]
fn library_stamp_changes_when_shortcuts_vdf_changes() {
    let temp = tempfile::tempdir().unwrap();
    let steam = temp.path().join("Steam");
    std::fs::create_dir_all(steam.join("steamapps").join("common")).unwrap();
    let roots = [steam.clone()];
    let before = library_stamp(&roots);
    write_shortcuts(&steam, "1001", b"\x00shortcuts\x00\x08\x08");
    let added = library_stamp(&roots);
    assert_ne!(added, before);
    write_shortcuts(
        &steam,
        "1001",
        &shortcuts_vdf(&[object("0", &[text("AppName", "Extra")])]),
    );
    assert_ne!(library_stamp(&roots), added);
}

#[cfg(windows)]
#[test]
fn shortcuts_and_artwork_reject_reparse_point_junctions() {
    let temp = tempfile::tempdir().unwrap();
    let steam = temp.path().join("Steam");
    let target_dir = temp.path().join("TargetDir");
    let plain_dir = temp.path().join("PlainDir");
    std::fs::create_dir_all(&target_dir).unwrap();
    std::fs::create_dir_all(&plain_dir).unwrap();
    let target_exe = target_dir.join("game.exe");
    let target_icon = target_dir.join("secret.png");
    let plain_exe = plain_dir.join("plain.exe");
    std::fs::write(&target_exe, b"MZ").unwrap();
    std::fs::write(&target_icon, b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(&plain_exe, b"MZ").unwrap();

    // Create a directory junction (requires no elevation on Windows).
    let link_dir = temp.path().join("JunctionDir");
    let status = std::process::Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &link_dir.to_string_lossy(),
            &target_dir.to_string_lossy(),
        ])
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J failed");

    let junction_exe = link_dir.join("game.exe");
    let junction_icon = link_dir.join("secret.png");
    let data = shortcuts_vdf(&[
        // Shortcut whose Exe goes through a junction -> rejected entirely.
        object(
            "0",
            &[
                int32("appid", 0x8000_0101),
                text("AppName", "Junction Exe"),
                text("Exe", &junction_exe.to_string_lossy()),
            ],
        ),
        // Shortcut with plain Exe but junction StartDir and junction icon -> StartDir falls back
        // to plain Exe parent and icon is rejected.
        object(
            "1",
            &[
                int32("appid", 0x8000_0102),
                text("AppName", "Junction Icon"),
                text("Exe", &plain_exe.to_string_lossy()),
                text("StartDir", &link_dir.to_string_lossy()),
                text("icon", &junction_icon.to_string_lossy()),
            ],
        ),
    ]);
    let parsed = parse_shortcuts(&data, &steam).expect("valid shortcuts.vdf");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].appid, 0x8000_0102);
    assert!(same_path(&parsed[0].install_dir, &plain_dir));
    assert_eq!(parsed[0].icon_path, None);

    // A junction replacing `userdata/<uid>/config/grid` must also be rejected by `artwork()`.
    let grid_target = temp.path().join("GridTarget");
    std::fs::create_dir_all(&grid_target).unwrap();
    std::fs::write(grid_target.join("2147483906p.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    let config_dir = steam.join("userdata").join("1001").join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let grid_junction = config_dir.join("grid");
    let status = std::process::Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &grid_junction.to_string_lossy(),
            &grid_target.to_string_lossy(),
        ])
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J for grid failed");
    let (portrait, header, icon) = artwork(0x8000_0102, &steam, std::slice::from_ref(&steam));
    assert_eq!((portrait, header, icon), (None, None, None));
}
