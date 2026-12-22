//! Optional host-side keyboard key or chord binding (`guide_button_hotkey`) that presses
//! and releases the virtual controller's Guide/Home button (`0x0400`), letting keyboard and
//! HTPC users open Steam Overlay or Big Picture without a physical controller.

use butterpollo_config::config::Config;
use std::fmt;

/// Moonlight `SPECIAL_FLAG` / Xbox Guide / PlayStation Home button bit.
pub const GUIDE_BUTTON_BIT: u32 = 0x0400;

/// Modifier bitmask matching Moonlight's keyboard packet modifiers.
pub const MOD_SHIFT: u8 = 0x01;
pub const MOD_CTRL: u8 = 0x02;
pub const MOD_ALT: u8 = 0x04;
pub const MOD_META: u8 = 0x08;
const MOD_MASK: u8 = MOD_SHIFT | MOD_CTRL | MOD_ALT | MOD_META;

/// A configured keyboard key or chord bound to the virtual controller's Guide button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuideHotkey {
    /// Windows virtual-key code (`0x01..=0xFE`), excluding modifier-only keys.
    pub key: u16,
    /// Required modifiers (`MOD_SHIFT | MOD_CTRL | MOD_ALT | MOD_META`). Zero means bare key.
    pub modifiers: u8,
}

impl GuideHotkey {
    /// Parses a user-configured binding such as `""` / `"off"` (disabled), `"F13"`,
    /// `"ScrollLock"`, `"Pause"`, `"Home"`, `"Ctrl+Alt+G"`, or `"0x7C"`.
    pub fn parse(raw: &str) -> Result<Option<Self>, String> {
        let trimmed = raw.trim();
        let lower = trimmed.to_ascii_lowercase();
        if matches!(lower.as_str(), "" | "0" | "none" | "off" | "disabled") {
            return Ok(None);
        }
        let mut modifiers = 0u8;
        let mut key: Option<u16> = None;
        for part in lower
            .split(|c: char| c == '+' || c.is_whitespace())
            .filter(|s| !s.is_empty())
        {
            match part {
                "ctrl" | "control" => modifiers |= MOD_CTRL,
                "alt" | "menu" => modifiers |= MOD_ALT,
                "shift" => modifiers |= MOD_SHIFT,
                "win" | "windows" | "meta" | "super" => modifiers |= MOD_META,
                token => {
                    if key.is_some() {
                        return Err(format!(
                            "multiple non-modifier keys in guide_button_hotkey: {trimmed}"
                        ));
                    }
                    let vk = parse_vk(token)
                        .ok_or_else(|| format!("unknown key '{token}' in guide_button_hotkey"))?;
                    if modifier_bit(vk) != 0 {
                        return Err(format!(
                            "modifier '{token}' cannot be the sole trigger key in guide_button_hotkey"
                        ));
                    }
                    key = Some(vk);
                }
            }
        }
        let Some(key) = key else {
            return Err(format!(
                "missing trigger key in guide_button_hotkey: {trimmed}"
            ));
        };
        Ok(Some(Self { key, modifiers }))
    }

    /// Reads `guide_button_hotkey` from `config`, logging invalid values and falling back to off.
    pub fn resolve(config: &Config) -> Option<Self> {
        let raw = config.get("guide_button_hotkey", "");
        match Self::parse(raw) {
            Ok(binding) => binding,
            Err(reason) => {
                butterpollo_config::config::refused("guide_button_hotkey", raw, &reason);
                None
            }
        }
    }
}

impl fmt::Display for GuideHotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.modifiers & MOD_CTRL != 0 {
            f.write_str("Ctrl+")?;
        }
        if self.modifiers & MOD_ALT != 0 {
            f.write_str("Alt+")?;
        }
        if self.modifiers & MOD_SHIFT != 0 {
            f.write_str("Shift+")?;
        }
        if self.modifiers & MOD_META != 0 {
            f.write_str("Win+")?;
        }
        match self.key {
            0x70..=0x87 => write!(f, "F{}", self.key - 0x70 + 1),
            0x41..=0x5A | 0x30..=0x39 => write!(f, "{}", (self.key as u8) as char),
            0x91 => f.write_str("ScrollLock"),
            0x13 => f.write_str("Pause"),
            0x24 => f.write_str("Home"),
            0x23 => f.write_str("End"),
            0x2D => f.write_str("Insert"),
            0x2E => f.write_str("Delete"),
            0x2C => f.write_str("PrintScreen"),
            0x08 => f.write_str("Backspace"),
            0x09 => f.write_str("Tab"),
            0x0D => f.write_str("Enter"),
            0x1B => f.write_str("Escape"),
            0x20 => f.write_str("Space"),
            vk => write!(f, "0x{vk:02X}"),
        }
    }
}

/// Action returned by [`GuideHotkeyState::on_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideAction {
    /// Forward the keyboard event normally.
    Pass,
    /// Suppress a repeat of the bound trigger key while Guide is already held.
    Swallow,
    /// Press the virtual controller Guide button and swallow the trigger key-down.
    PressGuide,
    /// Release the virtual controller Guide button and swallow the trigger key-up.
    ReleaseGuideSwallow,
    /// Release the virtual controller Guide button AND let the key-up pass through
    /// (used when a required modifier is released before the trigger key so Ctrl/Alt never stick).
    ReleaseGuideAndPass,
}

/// Per-stream tracker for `guide_button_hotkey`, guaranteeing the Guide button never sticks
/// across modifier-first releases, setting changes, or stream disconnects.
#[derive(Clone, Copy, Debug, Default)]
pub struct GuideHotkeyState {
    held_modifiers: u8,
    pressed: bool,
}

impl GuideHotkeyState {
    /// Processes one Moonlight keyboard event against the active `binding`.
    pub fn on_key(
        &mut self,
        binding: Option<GuideHotkey>,
        key: u16,
        modifiers: u8,
        down: bool,
    ) -> GuideAction {
        let vk = key & 0x00FF;
        let mod_bit = modifier_bit(vk);
        if mod_bit != 0 {
            if down {
                self.held_modifiers |= mod_bit;
            } else {
                self.held_modifiers &= !mod_bit;
            }
        }
        let Some(binding) = binding else {
            if self.pressed {
                self.pressed = false;
                return GuideAction::ReleaseGuideAndPass;
            }
            return GuideAction::Pass;
        };

        if down {
            if vk == binding.key {
                if self.pressed {
                    return GuideAction::Swallow;
                }
                let effective = (self.held_modifiers | modifiers) & MOD_MASK;
                let matched = if binding.modifiers == 0 {
                    // Bare key binding: require no modifier keys held so Ctrl+Home does not
                    // accidentally trigger a bare Home binding.
                    effective == 0
                } else {
                    effective == binding.modifiers
                };
                if matched {
                    self.pressed = true;
                    return GuideAction::PressGuide;
                }
            }
            GuideAction::Pass
        } else if self.pressed {
            if vk == binding.key {
                self.pressed = false;
                GuideAction::ReleaseGuideSwallow
            } else if mod_bit != 0 && (binding.modifiers & mod_bit) != 0 {
                // Modifier let go first: release Guide AND forward the modifier key-up so
                // Windows never sees a stuck Ctrl/Alt/Shift/Win key.
                self.pressed = false;
                GuideAction::ReleaseGuideAndPass
            } else {
                GuideAction::Pass
            }
        } else {
            GuideAction::Pass
        }
    }

    /// Whether the keyboard binding is currently holding Guide down.
    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Resets held state on disconnect / input release / policy change.
    /// Returns `true` if Guide was held and the caller must release it on the virtual controller.
    pub fn release(&mut self) -> bool {
        self.held_modifiers = 0;
        std::mem::take(&mut self.pressed)
    }
}

fn modifier_bit(vk: u16) -> u8 {
    match vk {
        0x10 | 0xA0 | 0xA1 => MOD_SHIFT,
        0x11 | 0xA2 | 0xA3 => MOD_CTRL,
        0x12 | 0xA4 | 0xA5 => MOD_ALT,
        0x5B | 0x5C => MOD_META,
        _ => 0,
    }
}

fn parse_vk(token: &str) -> Option<u16> {
    let t = token.strip_prefix("vk_").unwrap_or(token);
    if let Some(hex) = t.strip_prefix("0x") {
        let code = u16::from_str_radix(hex, 16).ok()?;
        return (1..=0xFE).contains(&code).then_some(code);
    }
    if let Some(num) = t.strip_prefix('f')
        && let Ok(n @ 1..=24) = num.parse::<u16>()
    {
        return Some(0x70 + n - 1);
    }
    if let [c] = t.as_bytes() {
        if c.is_ascii_lowercase() {
            return Some(u16::from(c.to_ascii_uppercase()));
        }
        if c.is_ascii_digit() {
            return Some(u16::from(*c));
        }
    }
    Some(match t {
        "scroll" | "scrolllock" | "scroll_lock" => 0x91,
        "pause" | "break" => 0x13,
        "home" => 0x24,
        "end" => 0x23,
        "insert" | "ins" => 0x2D,
        "delete" | "del" => 0x2E,
        "printscreen" | "print_screen" | "prtsc" | "snapshot" => 0x2C,
        "backspace" | "back" => 0x08,
        "tab" => 0x09,
        "enter" | "return" => 0x0D,
        "escape" | "esc" => 0x1B,
        "space" | "spacebar" => 0x20,
        "pageup" | "page_up" | "pgup" => 0x21,
        "pagedown" | "page_down" | "pgdn" => 0x22,
        "capslock" | "caps_lock" => 0x14,
        "numlock" | "num_lock" => 0x90,
        "apps" | "contextmenu" | "menu_key" => 0x5D,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_disabled_single_keys_chords_and_rejects_invalid() {
        for off in ["", "  ", "off", "None", "disabled", "0"] {
            assert_eq!(GuideHotkey::parse(off).unwrap(), None, "{off}");
        }
        assert_eq!(
            GuideHotkey::parse("F13").unwrap(),
            Some(GuideHotkey {
                key: 0x7C,
                modifiers: 0
            })
        );
        assert_eq!(
            GuideHotkey::parse("ScrollLock").unwrap(),
            Some(GuideHotkey {
                key: 0x91,
                modifiers: 0
            })
        );
        assert_eq!(
            GuideHotkey::parse("Ctrl+Alt+G").unwrap(),
            Some(GuideHotkey {
                key: u16::from(b'G'),
                modifiers: MOD_CTRL | MOD_ALT
            })
        );
        assert_eq!(
            GuideHotkey::parse("shift + f12").unwrap(),
            Some(GuideHotkey {
                key: 0x7B,
                modifiers: MOD_SHIFT
            })
        );
        assert_eq!(
            GuideHotkey::parse("0x7D").unwrap(),
            Some(GuideHotkey {
                key: 0x7D,
                modifiers: 0
            })
        );
        assert!(GuideHotkey::parse("Ctrl+Alt").is_err());
        assert!(GuideHotkey::parse("F25").is_err());
        assert!(GuideHotkey::parse("Ctrl+A+B").is_err());
        assert!(GuideHotkey::parse("nonsense").is_err());
    }

    #[test]
    fn bare_key_press_repeat_release_and_modifier_isolation() {
        let bind = GuideHotkey::parse("Home").unwrap();
        let mut st = GuideHotkeyState::default();

        // Ctrl+Home must NOT trigger a bare Home binding.
        assert_eq!(st.on_key(bind, 0xA2, MOD_CTRL, true), GuideAction::Pass);
        assert_eq!(st.on_key(bind, 0x24, MOD_CTRL, true), GuideAction::Pass);
        assert!(!st.is_pressed());
        assert_eq!(st.on_key(bind, 0x24, MOD_CTRL, false), GuideAction::Pass);
        assert_eq!(st.on_key(bind, 0xA2, 0, false), GuideAction::Pass);

        // Bare Home presses Guide, repeats swallow, release releases Guide.
        assert_eq!(st.on_key(bind, 0x24, 0, true), GuideAction::PressGuide);
        assert!(st.is_pressed());
        assert_eq!(st.on_key(bind, 0x24, 0, true), GuideAction::Swallow);
        assert_eq!(
            st.on_key(bind, 0x24, 0, false),
            GuideAction::ReleaseGuideSwallow
        );
        assert!(!st.is_pressed());
    }

    #[test]
    fn chord_modifier_first_release_passes_modifier_up_and_disconnect_releases_guide() {
        let bind = GuideHotkey::parse("Ctrl+Alt+G").unwrap();
        let mut st = GuideHotkeyState::default();

        assert_eq!(st.on_key(bind, 0xA2, MOD_CTRL, true), GuideAction::Pass);
        assert_eq!(
            st.on_key(bind, 0xA4, MOD_CTRL | MOD_ALT, true),
            GuideAction::Pass
        );
        assert_eq!(
            st.on_key(bind, u16::from(b'G'), MOD_CTRL | MOD_ALT, true),
            GuideAction::PressGuide
        );
        // Releasing Ctrl before G must release Guide AND pass Ctrl-up so Ctrl does not stick.
        assert_eq!(
            st.on_key(bind, 0xA2, MOD_ALT, false),
            GuideAction::ReleaseGuideAndPass
        );
        assert!(!st.is_pressed());
        assert_eq!(
            st.on_key(bind, u16::from(b'G'), MOD_ALT, false),
            GuideAction::Pass
        );
        assert_eq!(st.on_key(bind, 0xA4, 0, false), GuideAction::Pass);

        // Holding chord and disconnecting must return true from release() so Guide never sticks.
        assert_eq!(
            st.on_key(bind, u16::from(b'G'), MOD_CTRL | MOD_ALT, true),
            GuideAction::PressGuide
        );
        assert!(st.release());
        assert!(!st.is_pressed());
        assert!(!st.release());
    }

    #[test]
    fn resolve_defaults_off_and_ignores_invalid() {
        assert_eq!(GuideHotkey::resolve(&Config::default()), None);
        let cfg = Config::parse("guide_button_hotkey = Ctrl+Alt+G\n").unwrap();
        assert_eq!(
            GuideHotkey::resolve(&cfg),
            Some(GuideHotkey {
                key: u16::from(b'G'),
                modifiers: MOD_CTRL | MOD_ALT
            })
        );
        let bad = Config::parse("guide_button_hotkey = F99\n").unwrap();
        assert_eq!(GuideHotkey::resolve(&bad), None);
    }
}
