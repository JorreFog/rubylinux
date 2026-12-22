//! Pure state machine, WAN/stream-safety guard, and XInput edge decoder for the
//! optional host-side full-screen pairing PIN prompt.
//!
//! No Windows calls live here so every navigation, timeout, focus-safety, and
//! WAN-safety rule is unit-tested on any OS.

use std::time::{Duration, Instant};

/// Default lifetime before an unanswered pairing PIN popup auto-dismisses.
pub const POPUP_TIMEOUT: Duration = Duration::from_secs(300);

/// XInput left-stick threshold (~50% deflection) for directional navigation.
pub const STICK_DEADZONE: i16 = 16_000;

/// Inputs that decide whether a pairing request may open the native host popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupPolicyInput {
    /// Host setting `pairing_pin_popup` (opt-in, default false).
    pub enabled: bool,
    /// True when the request arrived from outside the local network (WAN / internet tunnel).
    pub from_internet: bool,
    /// True when any stream session is currently active (never steal focus during streaming).
    pub active_stream: bool,
    /// True when running in an interactive desktop session where a prompt can be seen and used.
    pub interactive_session: bool,
}

/// Decision for opening the native host pairing PIN prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupEligibility {
    Show,
    Disabled,
    /// Strictly respects Rubylight's WAN/remote pairing safety warning: internet requests
    /// stay in the web console with the explicit internet warning.
    BlockedWan,
    /// Never steals focus from a live stream.
    BlockedActiveStream,
    /// Headless / Session 0 service context cannot display an interactive prompt.
    NoInteractiveSession,
}

impl PopupEligibility {
    pub fn may_show(self) -> bool {
        self == Self::Show
    }
}

/// Decide whether an incoming pairing request may open the host full-screen PIN popup.
pub fn should_show_popup(input: PopupPolicyInput) -> PopupEligibility {
    if !input.enabled {
        return PopupEligibility::Disabled;
    }
    if input.from_internet {
        return PopupEligibility::BlockedWan;
    }
    if input.active_stream {
        return PopupEligibility::BlockedActiveStream;
    }
    if !input.interactive_session {
        return PopupEligibility::NoInteractiveSession;
    }
    PopupEligibility::Show
}

/// Cardinal movement direction from keyboard arrows, gamepad D-pad, or left stick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Focusable controls on the couch-readable pairing prompt.
///
/// Layout grid:
/// - Row 0: Keypad(1), Keypad(2), Keypad(3)
/// - Row 1: Keypad(4), Keypad(5), Keypad(6)
/// - Row 2: Keypad(7), Keypad(8), Keypad(9)
/// - Row 3: Clear,     Keypad(0), Backspace
/// - Row 4: Deny,      Approve
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupFocus {
    Keypad(u8),
    Clear,
    Backspace,
    Deny,
    Approve,
}

impl PopupFocus {
    /// Ordered list of every interactive control on the prompt.
    pub const ALL: [PopupFocus; 14] = [
        PopupFocus::Keypad(1),
        PopupFocus::Keypad(2),
        PopupFocus::Keypad(3),
        PopupFocus::Keypad(4),
        PopupFocus::Keypad(5),
        PopupFocus::Keypad(6),
        PopupFocus::Keypad(7),
        PopupFocus::Keypad(8),
        PopupFocus::Keypad(9),
        PopupFocus::Clear,
        PopupFocus::Keypad(0),
        PopupFocus::Backspace,
        PopupFocus::Deny,
        PopupFocus::Approve,
    ];

    /// Move focus one step in `dir` across the keypad and action rows.
    pub fn step(self, dir: Direction) -> Self {
        use PopupFocus::*;
        match (self, dir) {
            // Row 0: 1 2 3
            (Keypad(1), Direction::Right) => Keypad(2),
            (Keypad(2), Direction::Right) => Keypad(3),
            (Keypad(3), Direction::Right) => Keypad(1),
            (Keypad(1), Direction::Left) => Keypad(3),
            (Keypad(2), Direction::Left) => Keypad(1),
            (Keypad(3), Direction::Left) => Keypad(2),
            (Keypad(1), Direction::Down) => Keypad(4),
            (Keypad(2), Direction::Down) => Keypad(5),
            (Keypad(3), Direction::Down) => Keypad(6),
            (Keypad(1), Direction::Up) => Deny,
            (Keypad(2), Direction::Up) => Approve,
            (Keypad(3), Direction::Up) => Approve,
            // Row 1: 4 5 6
            (Keypad(4), Direction::Right) => Keypad(5),
            (Keypad(5), Direction::Right) => Keypad(6),
            (Keypad(6), Direction::Right) => Keypad(4),
            (Keypad(4), Direction::Left) => Keypad(6),
            (Keypad(5), Direction::Left) => Keypad(4),
            (Keypad(6), Direction::Left) => Keypad(5),
            (Keypad(4), Direction::Up) => Keypad(1),
            (Keypad(5), Direction::Up) => Keypad(2),
            (Keypad(6), Direction::Up) => Keypad(3),
            (Keypad(4), Direction::Down) => Keypad(7),
            (Keypad(5), Direction::Down) => Keypad(8),
            (Keypad(6), Direction::Down) => Keypad(9),
            // Row 2: 7 8 9
            (Keypad(7), Direction::Right) => Keypad(8),
            (Keypad(8), Direction::Right) => Keypad(9),
            (Keypad(9), Direction::Right) => Keypad(7),
            (Keypad(7), Direction::Left) => Keypad(9),
            (Keypad(8), Direction::Left) => Keypad(7),
            (Keypad(9), Direction::Left) => Keypad(8),
            (Keypad(7), Direction::Up) => Keypad(4),
            (Keypad(8), Direction::Up) => Keypad(5),
            (Keypad(9), Direction::Up) => Keypad(6),
            (Keypad(7), Direction::Down) => Clear,
            (Keypad(8), Direction::Down) => Keypad(0),
            (Keypad(9), Direction::Down) => Backspace,
            // Row 3: Clear 0 Backspace
            (Clear, Direction::Right) => Keypad(0),
            (Keypad(0), Direction::Right) => Backspace,
            (Backspace, Direction::Right) => Clear,
            (Clear, Direction::Left) => Backspace,
            (Keypad(0), Direction::Left) => Clear,
            (Backspace, Direction::Left) => Keypad(0),
            (Clear, Direction::Up) => Keypad(7),
            (Keypad(0), Direction::Up) => Keypad(8),
            (Backspace, Direction::Up) => Keypad(9),
            (Clear, Direction::Down) => Deny,
            (Keypad(0), Direction::Down) => Approve,
            (Backspace, Direction::Down) => Approve,
            // Row 4: Deny Approve
            (Deny, Direction::Right | Direction::Left) => Approve,
            (Approve, Direction::Right | Direction::Left) => Deny,
            (Deny, Direction::Up) => Clear,
            (Approve, Direction::Up) => Keypad(0),
            (Deny, Direction::Down) => Keypad(1),
            (Approve, Direction::Down) => Keypad(2),
            // Fallback for out-of-range digit values
            (Keypad(_), _) => Keypad(1),
        }
    }
}

/// Events handled by [`PinPopupState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupInput {
    Digit(u8),
    Backspace,
    Clear,
    Move(Direction),
    Activate,
    Cancel,
    Submit,
    Tap(PopupFocus),
    Tick(Instant),
    ExternalCancel,
}

/// Terminal decision produced by the pairing PIN prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopupOutcome {
    Approved(String),
    Denied,
    TimedOut,
    Cancelled,
}

/// Pure navigable state of one active host pairing PIN prompt.
#[derive(Clone, Debug)]
pub struct PinPopupState {
    pub request_id: String,
    pub device_name: String,
    pub source: String,
    pub digits: [Option<u8>; 4],
    pub focus: PopupFocus,
    pub created: Instant,
    pub timeout: Duration,
    pub outcome: Option<PopupOutcome>,
}

impl PinPopupState {
    pub fn new(
        request_id: impl Into<String>,
        device_name: impl Into<String>,
        source: impl Into<String>,
        now: Instant,
        timeout: Duration,
    ) -> Self {
        Self {
            request_id: request_id.into(),
            device_name: device_name.into(),
            source: source.into(),
            digits: [None; 4],
            focus: PopupFocus::Keypad(1),
            created: now,
            timeout,
            outcome: None,
        }
    }

    /// Number of entered digits (0..=4).
    pub fn len(&self) -> usize {
        self.digits.iter().filter(|d| d.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Complete 4-digit PIN string when all four slots are filled.
    pub fn pin_string(&self) -> Option<String> {
        let mut out = String::with_capacity(4);
        for d in self.digits {
            let d = d?;
            out.push(char::from(b'0' + d));
        }
        Some(out)
    }

    /// Seconds left before automatic timeout dismissal.
    pub fn remaining_seconds(&self, now: Instant) -> u64 {
        let elapsed = now.saturating_duration_since(self.created);
        self.timeout.saturating_sub(elapsed).as_secs()
    }

    /// Process one input event; returns the resulting terminal outcome when the popup closes.
    pub fn handle(&mut self, input: PopupInput) -> Option<PopupOutcome> {
        if self.outcome.is_some() {
            return self.outcome.clone();
        }
        match input {
            PopupInput::Digit(d) if d <= 9 => {
                self.push_digit(d);
            }
            PopupInput::Digit(_) => {}
            PopupInput::Backspace => {
                self.pop_digit();
            }
            PopupInput::Clear => {
                self.digits = [None; 4];
            }
            PopupInput::Move(dir) => {
                self.focus = self.focus.step(dir);
            }
            PopupInput::Activate => {
                self.activate(self.focus);
            }
            PopupInput::Tap(target) => {
                self.focus = target;
                self.activate(target);
            }
            PopupInput::Submit => {
                if let Some(pin) = self.pin_string() {
                    self.outcome = Some(PopupOutcome::Approved(pin));
                }
            }
            PopupInput::Cancel => {
                self.outcome = Some(PopupOutcome::Denied);
            }
            PopupInput::ExternalCancel => {
                self.outcome = Some(PopupOutcome::Cancelled);
            }
            PopupInput::Tick(now) => {
                if now.saturating_duration_since(self.created) >= self.timeout {
                    self.outcome = Some(PopupOutcome::TimedOut);
                }
            }
        }
        self.outcome.clone()
    }

    fn push_digit(&mut self, digit: u8) {
        if let Some(slot) = self.digits.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(digit);
            if self.pin_string().is_some() {
                self.focus = PopupFocus::Approve;
            }
        }
    }

    fn pop_digit(&mut self) {
        if let Some(slot) = self.digits.iter_mut().rev().find(|slot| slot.is_some()) {
            *slot = None;
        }
    }

    fn activate(&mut self, target: PopupFocus) {
        match target {
            PopupFocus::Keypad(d) if d <= 9 => self.push_digit(d),
            PopupFocus::Keypad(_) => {}
            PopupFocus::Clear => self.digits = [None; 4],
            PopupFocus::Backspace => self.pop_digit(),
            PopupFocus::Deny => self.outcome = Some(PopupOutcome::Denied),
            PopupFocus::Approve => {
                if let Some(pin) = self.pin_string() {
                    self.outcome = Some(PopupOutcome::Approved(pin));
                }
            }
        }
    }
}

/// XInput button bitmasks (matches Win32 `XINPUT_GAMEPAD_*`).
pub mod xinput_bits {
    pub const DPAD_UP: u16 = 0x0001;
    pub const DPAD_DOWN: u16 = 0x0002;
    pub const DPAD_LEFT: u16 = 0x0004;
    pub const DPAD_RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
}

/// Convert left-stick coordinates into a cardinal direction outside [`STICK_DEADZONE`].
pub fn stick_direction(lx: i16, ly: i16) -> Option<Direction> {
    let ax = i32::from(lx).abs();
    let ay = i32::from(ly).abs();
    let dz = i32::from(STICK_DEADZONE);
    if ax < dz && ay < dz {
        return None;
    }
    if ax >= ay {
        Some(if lx < 0 {
            Direction::Left
        } else {
            Direction::Right
        })
    } else {
        Some(if ly > 0 {
            Direction::Up
        } else {
            Direction::Down
        })
    }
}

/// Decode rising-edge XInput button and left-stick transitions into [`PopupInput`] events.
/// Returns `(events, next_stick_dir)`.
pub fn decode_xinput(
    prev_buttons: u16,
    curr_buttons: u16,
    stick_x: i16,
    stick_y: i16,
    prev_stick_dir: Option<Direction>,
    has_digits: bool,
) -> (Vec<PopupInput>, Option<Direction>) {
    let pressed = curr_buttons & !prev_buttons;
    let mut events = Vec::new();
    if pressed & xinput_bits::DPAD_UP != 0 {
        events.push(PopupInput::Move(Direction::Up));
    } else if pressed & xinput_bits::DPAD_DOWN != 0 {
        events.push(PopupInput::Move(Direction::Down));
    } else if pressed & xinput_bits::DPAD_LEFT != 0 {
        events.push(PopupInput::Move(Direction::Left));
    } else if pressed & xinput_bits::DPAD_RIGHT != 0 {
        events.push(PopupInput::Move(Direction::Right));
    }

    let curr_stick = stick_direction(stick_x, stick_y);
    if curr_stick != prev_stick_dir
        && let Some(dir) = curr_stick
    {
        events.push(PopupInput::Move(dir));
    }

    if pressed & xinput_bits::A != 0 {
        events.push(PopupInput::Activate);
    }
    if pressed & xinput_bits::X != 0 {
        events.push(PopupInput::Backspace);
    }
    if pressed & xinput_bits::B != 0 {
        events.push(if has_digits {
            PopupInput::Backspace
        } else {
            PopupInput::Cancel
        });
    }
    if pressed & xinput_bits::BACK != 0 {
        events.push(PopupInput::Cancel);
    }
    if pressed & xinput_bits::START != 0 {
        events.push(PopupInput::Submit);
    }
    (events, curr_stick)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wan_and_active_stream_guards_are_strictly_enforced() {
        let lan_idle = PopupPolicyInput {
            enabled: true,
            from_internet: false,
            active_stream: false,
            interactive_session: true,
        };
        assert_eq!(should_show_popup(lan_idle), PopupEligibility::Show);
        assert!(should_show_popup(lan_idle).may_show());

        // Opt-in disabled
        assert_eq!(
            should_show_popup(PopupPolicyInput {
                enabled: false,
                ..lan_idle
            }),
            PopupEligibility::Disabled
        );
        // WAN / internet pairing NEVER opens host couch popup
        assert_eq!(
            should_show_popup(PopupPolicyInput {
                from_internet: true,
                ..lan_idle
            }),
            PopupEligibility::BlockedWan
        );
        // Active stream NEVER gets focus stolen
        assert_eq!(
            should_show_popup(PopupPolicyInput {
                active_stream: true,
                ..lan_idle
            }),
            PopupEligibility::BlockedActiveStream
        );
        // Non-interactive Session 0 cannot show UI
        assert_eq!(
            should_show_popup(PopupPolicyInput {
                interactive_session: false,
                ..lan_idle
            }),
            PopupEligibility::NoInteractiveSession
        );
    }

    #[test]
    fn keyboard_touch_and_gamepad_entry_approve_deny_and_timeout() {
        let t0 = Instant::now();
        let mut s = PinPopupState::new(
            "req-1",
            "Living Room TV",
            "192.168.1.50",
            t0,
            Duration::from_secs(60),
        );
        assert_eq!(s.focus, PopupFocus::Keypad(1));
        assert!(s.pin_string().is_none());

        // Activating Approve before 4 digits does nothing.
        assert_eq!(s.handle(PopupInput::Tap(PopupFocus::Approve)), None);
        assert!(s.outcome.is_none());

        // Enter 4 digits via mix of keyboard and keypad activation.
        s.handle(PopupInput::Digit(4));
        s.handle(PopupInput::Tap(PopupFocus::Keypad(8)));
        s.handle(PopupInput::Digit(1));
        s.handle(PopupInput::Backspace);
        assert_eq!(s.len(), 2);
        s.handle(PopupInput::Digit(2));
        s.handle(PopupInput::Digit(9));
        assert_eq!(s.pin_string().as_deref(), Some("4829"));
        // Filling the 4th digit moves focus directly to Approve for 1-press confirm.
        assert_eq!(s.focus, PopupFocus::Approve);
        assert_eq!(
            s.handle(PopupInput::Activate),
            Some(PopupOutcome::Approved("4829".into()))
        );

        // Deny works cleanly.
        let mut s2 = PinPopupState::new(
            "req-2",
            "Phone",
            "192.168.1.60",
            t0,
            Duration::from_secs(60),
        );
        assert_eq!(
            s2.handle(PopupInput::Tap(PopupFocus::Deny)),
            Some(PopupOutcome::Denied)
        );

        // Timeout auto-dismisses cleanly.
        let mut s3 = PinPopupState::new(
            "req-3",
            "Tablet",
            "192.168.1.61",
            t0,
            Duration::from_secs(30),
        );
        assert_eq!(s3.remaining_seconds(t0 + Duration::from_secs(10)), 20);
        assert_eq!(
            s3.handle(PopupInput::Tick(t0 + Duration::from_secs(29))),
            None
        );
        assert_eq!(
            s3.handle(PopupInput::Tick(t0 + Duration::from_secs(30))),
            Some(PopupOutcome::TimedOut)
        );

        // External cancel (e.g. answered in web console or stream started) dismisses cleanly.
        let mut s4 =
            PinPopupState::new("req-4", "Deck", "192.168.1.62", t0, Duration::from_secs(60));
        assert_eq!(
            s4.handle(PopupInput::ExternalCancel),
            Some(PopupOutcome::Cancelled)
        );
    }

    #[test]
    fn xinput_edge_decoder_navigates_and_submits_without_repeat_spam() {
        // Rising edge on D-pad right moves focus; holding it produces no duplicate event.
        let (ev1, stick1) = decode_xinput(0, xinput_bits::DPAD_RIGHT, 0, 0, None, false);
        assert_eq!(ev1, vec![PopupInput::Move(Direction::Right)]);
        assert_eq!(stick1, None);
        let (ev2, _) = decode_xinput(
            xinput_bits::DPAD_RIGHT,
            xinput_bits::DPAD_RIGHT,
            0,
            0,
            None,
            false,
        );
        assert!(ev2.is_empty());

        // Left stick outside deadzone emits directional edge once.
        let (ev3, stick3) = decode_xinput(0, 0, 0, -24_000, None, false);
        assert_eq!(ev3, vec![PopupInput::Move(Direction::Down)]);
        assert_eq!(stick3, Some(Direction::Down));
        let (ev4, stick4) = decode_xinput(0, 0, 0, -24_000, stick3, false);
        assert!(ev4.is_empty());
        assert_eq!(stick4, Some(Direction::Down));

        // B acts as Backspace when digits exist, Cancel when empty.
        let (ev_bs, _) = decode_xinput(0, xinput_bits::B, 0, 0, None, true);
        assert_eq!(ev_bs, vec![PopupInput::Backspace]);
        let (ev_cancel, _) = decode_xinput(0, xinput_bits::B, 0, 0, None, false);
        assert_eq!(ev_cancel, vec![PopupInput::Cancel]);

        // Start submits when ready, A activates current focus.
        let (ev_a, _) = decode_xinput(0, xinput_bits::A, 0, 0, None, true);
        assert_eq!(ev_a, vec![PopupInput::Activate]);
        let (ev_start, _) = decode_xinput(0, xinput_bits::START, 0, 0, None, true);
        assert_eq!(ev_start, vec![PopupInput::Submit]);
    }
}
