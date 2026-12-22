//! Unit tests for multi-client guest joins and keyboard/mouse takeover.

use super::*;
use crate::state::test_support::Fixture;
use butterpollo_session::{multiclient::LAUNCH_OPTION, session::Role};

#[test]
fn joined_rejects_unknown_or_ended_guests_without_recording_pads() {
    let f = Fixture::new();
    let mut guest_client = f.client(0);
    guest_client.uuid = "guest-device".into();
    let mut launch = f.launch(guest_client, Role::Stream);
    launch.options.insert(LAUNCH_OPTION.into(), "42".into());

    let guests = &f.host.device_guests;
    assert!(!guests.joined(42, &launch));
    assert!(locked(&guests.pads).is_empty());
    assert!(!guests.streaming.load(Ordering::Acquire));

    // Admit a valid guest, then confirm joined returns true and records its pad.
    let Admission::Granted { id, .. } = ({
        let mut state = locked(&guests.state);
        let _ = state.follow_game(Some(("game-1", "parity-device")));
        state.admit(
            "guest-device",
            "Guest",
            JoinPolicy::Allow,
            Permission::ControllerKeyboardMouse,
            unix_now(),
            Instant::now(),
        )
    }) else {
        panic!("expected guest to be admitted");
    };
    launch.options.insert(LAUNCH_OPTION.into(), id.to_string());
    assert!(guests.joined(id, &launch));
    assert!(locked(&guests.pads).contains_key(&id));
    assert!(guests.streaming.load(Ordering::Acquire));
}

#[test]
fn kbm_transfer_away_from_owner_records_owner_release() {
    let f = Fixture::new();
    let owner_client = f.client(0);
    let owner = f.session(owner_client, Role::Stream);
    let mut guest_client = f.client(0);
    guest_client.uuid = "guest-device".into();
    let mut guest_launch = f.launch(guest_client, Role::Stream);

    let guests = &f.host.device_guests;
    let Admission::Granted { id, .. } = ({
        let mut state = locked(&guests.state);
        let _ = state.follow_game(Some(("game-1", "parity-device")));
        state.admit(
            "guest-device",
            "Guest",
            JoinPolicy::Allow,
            Permission::ControllerKeyboardMouse,
            unix_now(),
            Instant::now(),
        )
    }) else {
        panic!("expected guest to be admitted");
    };
    guest_launch
        .options
        .insert(LAUNCH_OPTION.into(), id.to_string());
    assert!(guests.joined(id, &guest_launch));
    let guest = Session::new(guest_launch, Default::default());

    // Owner holds pointer, then gives it to the guest: owner releases held mouse buttons only.
    assert_eq!(locked(&guests.kbm).holder(), Source::Owner);
    guests.give_keyboard_mouse(Some(id)).unwrap();
    assert_eq!(guests.take_release(&owner), Some(ReleaseKind::Mouse));
    assert_eq!(guests.take_release(&owner), None);
    assert_eq!(guests.take_release(&guest), None);

    // Owner takes pointer back by sending mouse input: guest releases mouse buttons only.
    let mouse_perm = butterpollo_input_policy::input::required_permission(
        &butterpollo_input_policy::input::Input::Relative { x: 1, y: 1 },
    );
    assert!(guests.admits(&owner, mouse_perm));
    assert_eq!(guests.take_release(&guest), Some(ReleaseKind::Mouse));
    assert_eq!(guests.take_release(&owner), None);

    // Guest takes pointer via admits once handoff idle elapses: owner releases mouse buttons only.
    {
        let mut kbm = locked(&guests.kbm);
        let past = Instant::now() - policy::HANDOFF_IDLE - Duration::from_secs(1);
        assert_eq!(kbm.input(Source::Owner, past), Verdict::Accept);
    }
    assert!(guests.admits(&guest, mouse_perm));
    assert_eq!(guests.take_release(&owner), Some(ReleaseKind::Mouse));
    assert_eq!(guests.take_release(&owner), None);
}

#[test]
fn kbm_transfer_away_from_owner_notifies_every_owner_session() {
    let f = Fixture::new();
    let owner_client = f.client(0);
    let owner_stream = f.session(owner_client.clone(), Role::Stream);
    let owner_input = f.session(owner_client, Role::InputOnly);
    let mut guest_client = f.client(0);
    guest_client.uuid = "guest-device".into();
    let mut guest_launch = f.launch(guest_client, Role::Stream);

    let guests = &f.host.device_guests;
    let Admission::Granted { id, .. } = ({
        let mut state = locked(&guests.state);
        let _ = state.follow_game(Some(("game-1", "parity-device")));
        state.admit(
            "guest-device",
            "Guest",
            JoinPolicy::Allow,
            Permission::ControllerKeyboardMouse,
            unix_now(),
            Instant::now(),
        )
    }) else {
        panic!("expected guest to be admitted");
    };
    guest_launch
        .options
        .insert(LAUNCH_OPTION.into(), id.to_string());
    assert!(guests.joined(id, &guest_launch));

    guests.give_keyboard_mouse(Some(id)).unwrap();
    assert_eq!(guests.take_release(&owner_stream), Some(ReleaseKind::Mouse));
    assert_eq!(guests.take_release(&owner_input), Some(ReleaseKind::Mouse));
    assert_eq!(guests.take_release(&owner_stream), None);
    assert_eq!(guests.take_release(&owner_input), None);
}

#[test]
fn shared_keyboard_allows_concurrent_input_while_mouse_handoff_and_revoke_distinguish_releases() {
    let f = Fixture::new();
    let owner_client = f.client(0);
    let owner = f.session(owner_client, Role::Stream);

    let guests = &f.host.device_guests;
    let spawn_guest = |device: &str, permission: Permission| {
        let mut client = f.client(0);
        client.uuid = device.into();
        let mut launch = f.launch(client, Role::Stream);
        let Admission::Granted { id, .. } = ({
            let mut state = locked(&guests.state);
            let _ = state.follow_game(Some(("game-1", "parity-device")));
            state.admit(
                device,
                device,
                JoinPolicy::Allow,
                permission,
                unix_now(),
                Instant::now(),
            )
        }) else {
            panic!("expected guest to be admitted");
        };
        launch.options.insert(LAUNCH_OPTION.into(), id.to_string());
        assert!(guests.joined(id, &launch));
        (id, Session::new(launch, Default::default()))
    };

    let (kbm_id, kbm_guest) = spawn_guest("guest-kbm", Permission::ControllerKeyboardMouse);
    let (_pad_id, pad_guest) = spawn_guest("guest-pad", Permission::Controller);
    let (_view_id, view_guest) = spawn_guest("guest-view", Permission::View);

    let key_perm = butterpollo_input_policy::input::KEYBOARD_PERMISSION;
    let mouse_perm = butterpollo_input_policy::input::required_permission(
        &butterpollo_input_policy::input::Input::Relative { x: 1, y: 0 },
    );

    // Even right after the owner uses the mouse, a keyboard-permitted guest can press keys
    // concurrently without waiting for HANDOFF_IDLE or queueing any release.
    assert!(guests.admits(&owner, mouse_perm));
    assert!(guests.admits(&kbm_guest, key_perm));
    assert!(guests.admits(&owner, key_perm));
    assert_eq!(guests.take_release(&owner), None);
    assert_eq!(guests.take_release(&kbm_guest), None);

    // View and Controller guests are still denied keyboard input.
    assert!(!guests.admits(&pad_guest, key_perm));
    assert!(!guests.admits(&view_guest, key_perm));

    // When the guest holds the mouse and the local PC mouse is bumped, only ReleaseKind::Mouse
    // is queued so the guest's held movement keys stay down.
    guests.give_keyboard_mouse(Some(kbm_id)).unwrap();
    assert_eq!(guests.take_release(&owner), Some(ReleaseKind::Mouse));
    guests.local_input();
    assert_eq!(guests.take_release(&kbm_guest), Some(ReleaseKind::Mouse));
    assert!(guests.admits(&kbm_guest, key_perm));

    // Downgrading the guest's permission queues ReleaseKind::KeyboardMouse (and upgrades any
    // pending Mouse release) so held keys are released too.
    guests.give_keyboard_mouse(Some(kbm_id)).unwrap();
    let _ = guests.take_release(&owner);
    guests.local_input();
    guests
        .set_permission(&f.host, kbm_id, Permission::Controller)
        .unwrap();
    assert_eq!(
        guests.take_release(&kbm_guest),
        Some(ReleaseKind::KeyboardMouse)
    );
    assert!(!guests.admits(&kbm_guest, key_perm));
}

#[test]
fn sweeper_parks_when_idle_wakes_on_signal_and_exits_promptly_on_stop() {
    let f = Fixture::new();
    assert!(!has_active_work(&f.host));

    let weak = Arc::downgrade(&f.host);
    let handle = std::thread::Builder::new()
        .name("test-guests-sweeper".into())
        .spawn(move || sweeper(&weak))
        .unwrap();

    // Let the sweeper complete its initial pass and park indefinitely on the condvar.
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        !handle.is_finished(),
        "sweeper should stay parked while idle"
    );

    // Stopping the host + waking the sweeper must exit far faster than SWEEP_EVERY (1 s).
    let began = Instant::now();
    f.host.stop.store(true, Ordering::Release);
    f.host.device_guests.wake_sweeper();
    handle.join().unwrap();
    assert!(
        began.elapsed() < Duration::from_millis(400),
        "sweeper took {:?} to wake and exit on stop",
        began.elapsed()
    );
}

#[test]
fn sweeper_exits_when_host_drops_without_stop_flag() {
    let f = Fixture::new();
    let weak = Arc::downgrade(&f.host);
    let handle = std::thread::Builder::new()
        .name("test-guests-sweeper-drop".into())
        .spawn(move || sweeper(&weak))
        .unwrap();

    std::thread::sleep(Duration::from_millis(50));
    let began = Instant::now();
    drop(f);
    handle.join().unwrap();
    assert!(
        began.elapsed() < Duration::from_millis(400),
        "sweeper took {:?} to exit after Host drop",
        began.elapsed()
    );
}
