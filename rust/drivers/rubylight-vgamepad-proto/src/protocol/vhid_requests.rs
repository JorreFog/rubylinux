// Copyright (c) 2026 RamazanKara (https://github.com/RamazanKara/Rubylight)
// SPDX-License-Identifier: MIT

//! Fixed-size `METHOD_BUFFERED` IOCTL request and response wire structs for
//! Rubylight's first-party VHF virtual keyboard, mouse, and Precision Touchpad
//! endpoints (`0x820..=0x829`).

use super::RequestHeader;

/// Keyboard submission kind in [`VhidKeyboardSubmitRequest::kind`].
pub mod vhid_key_kind {
    /// Standard USB HID Keyboard/Keypad usage (`0x04..=0xE7`).
    pub const KEY: u8 = 0;
    /// Consumer control usage (`0x00E2`, `0x00E9`, `0x00EA`, `0x00CD`, `0x00B5`, `0x00B6`, `0x00B7`).
    pub const CONSUMER: u8 = 1;
    /// Releases every held key and consumer button immediately.
    pub const RELEASE_ALL: u8 = 2;
}

/// Mouse submission flags in [`VhidMouseSubmitRequest::flags`].
pub mod vhid_mouse_flags {
    /// Apply relative motion `(x, y)` in mickeys.
    pub const RELATIVE: u16 = 1 << 0;
    /// Apply absolute position `(x, y)` in `0..=32767`.
    pub const ABSOLUTE: u16 = 1 << 1;
    /// Apply a button edge (`button_bit` + `button_down`).
    pub const BUTTON: u16 = 1 << 2;
    /// Apply vertical wheel delta `wheel` in 1/120 notches.
    pub const WHEEL: u16 = 1 << 3;
    /// Apply horizontal pan delta `pan` in 1/120 notches.
    pub const PAN: u16 = 1 << 4;
    /// Queue two non-coalesced `(+1, 0)` and `(-1, 0)` reports to wake a suppressed OS cursor.
    pub const WAKE_CURSOR: u16 = 1 << 5;
    /// Release every held mouse button immediately.
    pub const RELEASE_ALL: u16 = 1 << 6;
}

/// Touchpad submission flags in [`VhidTouchpadSubmitRequest::flags`].
pub mod vhid_touchpad_flags {
    /// Lift all contacts and release the touchpad click button immediately.
    pub const RELEASE_ALL: u16 = 1 << 0;
}

/// Maximum simultaneous contacts in a Precision Touchpad report.
pub const VHID_MAX_TOUCHPAD_CONTACTS: usize = 5;

/// 8-byte open/close/query request for keyboard, mouse, or touchpad endpoints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VhidSimpleRequest {
    pub header: RequestHeader,
}

impl VhidSimpleRequest {
    pub const WIRE_SIZE: usize = 8;

    pub fn new() -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::WIRE_SIZE {
            return None;
        }
        let header = RequestHeader::from_bytes(bytes)?;
        header.is_valid(Self::WIRE_SIZE).then_some(Self { header })
    }

    pub fn to_bytes(&self) -> [u8; Self::WIRE_SIZE] {
        let mut out = [0u8; Self::WIRE_SIZE];
        self.header.write_to(&mut out);
        out
    }
}

/// 16-byte keyboard/consumer submission (`IOCTL_VHID_SUBMIT_KEYBOARD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VhidKeyboardSubmitRequest {
    pub header: RequestHeader,
    pub kind: u8,
    pub pressed: u8,
    pub usage: u16,
    pub reserved: u32,
}

impl VhidKeyboardSubmitRequest {
    pub const WIRE_SIZE: usize = 16;

    pub fn key(usage: u8, pressed: bool) -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            kind: vhid_key_kind::KEY,
            pressed: u8::from(pressed),
            usage: u16::from(usage),
            reserved: 0,
        }
    }

    pub fn consumer(usage: u16, pressed: bool) -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            kind: vhid_key_kind::CONSUMER,
            pressed: u8::from(pressed),
            usage,
            reserved: 0,
        }
    }

    pub fn release_all() -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            kind: vhid_key_kind::RELEASE_ALL,
            pressed: 0,
            usage: 0,
            reserved: 0,
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::WIRE_SIZE {
            return None;
        }
        let header = RequestHeader::from_bytes(bytes)?;
        if !header.is_valid(Self::WIRE_SIZE) {
            return None;
        }
        Some(Self {
            header,
            kind: bytes[8],
            pressed: bytes[9],
            usage: u16::from_le_bytes([bytes[10], bytes[11]]),
            reserved: u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
        })
    }

    pub fn to_bytes(&self) -> [u8; Self::WIRE_SIZE] {
        let mut out = [0u8; Self::WIRE_SIZE];
        self.header.write_to(&mut out[0..8]);
        out[8] = self.kind;
        out[9] = self.pressed;
        out[10..12].copy_from_slice(&self.usage.to_le_bytes());
        out[12..16].copy_from_slice(&self.reserved.to_le_bytes());
        out
    }
}

/// 24-byte virtual mouse submission (`IOCTL_VHID_SUBMIT_MOUSE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VhidMouseSubmitRequest {
    pub header: RequestHeader,
    pub flags: u16,
    pub button_bit: u8,
    pub button_down: u8,
    pub x: i32,
    pub y: i32,
    pub wheel: i16,
    pub pan: i16,
}

impl VhidMouseSubmitRequest {
    pub const WIRE_SIZE: usize = 24;

    pub fn relative(dx: i32, dy: i32) -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            flags: vhid_mouse_flags::RELATIVE,
            x: dx,
            y: dy,
            ..Default::default()
        }
    }

    pub fn absolute(x: u16, y: u16) -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            flags: vhid_mouse_flags::ABSOLUTE,
            x: i32::from(x),
            y: i32::from(y),
            ..Default::default()
        }
    }

    pub fn button(bit: u8, down: bool) -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            flags: vhid_mouse_flags::BUTTON,
            button_bit: bit,
            button_down: u8::from(down),
            ..Default::default()
        }
    }

    pub fn scroll(amount: i16, horizontal: bool) -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            flags: if horizontal {
                vhid_mouse_flags::PAN
            } else {
                vhid_mouse_flags::WHEEL
            },
            wheel: if horizontal { 0 } else { amount },
            pan: if horizontal { amount } else { 0 },
            ..Default::default()
        }
    }

    pub fn wake_cursor() -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            flags: vhid_mouse_flags::WAKE_CURSOR,
            ..Default::default()
        }
    }

    pub fn release_all() -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            flags: vhid_mouse_flags::RELEASE_ALL,
            ..Default::default()
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::WIRE_SIZE {
            return None;
        }
        let header = RequestHeader::from_bytes(bytes)?;
        if !header.is_valid(Self::WIRE_SIZE) {
            return None;
        }
        Some(Self {
            header,
            flags: u16::from_le_bytes([bytes[8], bytes[9]]),
            button_bit: bytes[10],
            button_down: bytes[11],
            x: i32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
            y: i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            wheel: i16::from_le_bytes([bytes[20], bytes[21]]),
            pan: i16::from_le_bytes([bytes[22], bytes[23]]),
        })
    }

    pub fn to_bytes(&self) -> [u8; Self::WIRE_SIZE] {
        let mut out = [0u8; Self::WIRE_SIZE];
        self.header.write_to(&mut out[0..8]);
        out[8..10].copy_from_slice(&self.flags.to_le_bytes());
        out[10] = self.button_bit;
        out[11] = self.button_down;
        out[12..16].copy_from_slice(&self.x.to_le_bytes());
        out[16..20].copy_from_slice(&self.y.to_le_bytes());
        out[20..22].copy_from_slice(&self.wheel.to_le_bytes());
        out[22..24].copy_from_slice(&self.pan.to_le_bytes());
        out
    }
}

/// 12-byte Precision Touchpad open request (`IOCTL_VHID_OPEN_TOUCHPAD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VhidOpenTouchpadRequest {
    pub header: RequestHeader,
    /// Physical surface width in millimetres (0 uses default 105 mm).
    pub width_mm: u16,
    /// Physical surface height in millimetres (0 uses default 70 mm).
    pub height_mm: u16,
}

impl VhidOpenTouchpadRequest {
    pub const WIRE_SIZE: usize = 12;

    pub fn new(width_mm: u16, height_mm: u16) -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            width_mm,
            height_mm,
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::WIRE_SIZE {
            return None;
        }
        let header = RequestHeader::from_bytes(bytes)?;
        if !header.is_valid(Self::WIRE_SIZE) {
            return None;
        }
        Some(Self {
            header,
            width_mm: u16::from_le_bytes([bytes[8], bytes[9]]),
            height_mm: u16::from_le_bytes([bytes[10], bytes[11]]),
        })
    }

    pub fn to_bytes(&self) -> [u8; Self::WIRE_SIZE] {
        let mut out = [0u8; Self::WIRE_SIZE];
        self.header.write_to(&mut out[0..8]);
        out[8..10].copy_from_slice(&self.width_mm.to_le_bytes());
        out[10..12].copy_from_slice(&self.height_mm.to_le_bytes());
        out
    }
}

/// Single Precision Touchpad contact entry (12 bytes) inside [`VhidTouchpadSubmitRequest`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VhidTouchpadContact {
    pub id: u32,
    /// Moonlight contact event (`1=down, 2=up, 3=move, 4=cancel, 7=cancel_all`).
    pub event: u8,
    pub reserved: [u8; 3],
    /// Normalized X position scaled to `0..=65535` (maps to `0.0..=1.0`).
    pub x: u16,
    /// Normalized Y position scaled to `0..=65535` (maps to `0.0..=1.0`).
    pub y: u16,
}

impl VhidTouchpadContact {
    pub const WIRE_SIZE: usize = 12;

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < Self::WIRE_SIZE {
            return None;
        }
        Some(Self {
            id: u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            event: bytes[4],
            reserved: [bytes[5], bytes[6], bytes[7]],
            x: u16::from_le_bytes([bytes[8], bytes[9]]),
            y: u16::from_le_bytes([bytes[10], bytes[11]]),
        })
    }

    pub fn write_to(&self, out: &mut [u8]) {
        out[0..4].copy_from_slice(&self.id.to_le_bytes());
        out[4] = self.event;
        out[5..8].copy_from_slice(&self.reserved);
        out[8..10].copy_from_slice(&self.x.to_le_bytes());
        out[10..12].copy_from_slice(&self.y.to_le_bytes());
    }
}

/// 76-byte Precision Touchpad frame submission (`IOCTL_VHID_SUBMIT_TOUCHPAD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VhidTouchpadSubmitRequest {
    pub header: RequestHeader,
    pub buttons: u8,
    pub contact_count: u8,
    pub flags: u16,
    /// Scan time in 100 us ticks (wrapping `u16`).
    pub scan_time: u16,
    pub reserved: u16,
    pub contacts: [VhidTouchpadContact; VHID_MAX_TOUCHPAD_CONTACTS],
}

impl VhidTouchpadSubmitRequest {
    pub const WIRE_SIZE: usize = 16 + VHID_MAX_TOUCHPAD_CONTACTS * VhidTouchpadContact::WIRE_SIZE;

    pub fn release_all(scan_time: u16) -> Self {
        Self {
            header: RequestHeader::new(Self::WIRE_SIZE as u32),
            buttons: 0,
            contact_count: 0,
            flags: vhid_touchpad_flags::RELEASE_ALL,
            scan_time,
            reserved: 0,
            contacts: [VhidTouchpadContact::default(); VHID_MAX_TOUCHPAD_CONTACTS],
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::WIRE_SIZE {
            return None;
        }
        let header = RequestHeader::from_bytes(bytes)?;
        if !header.is_valid(Self::WIRE_SIZE) {
            return None;
        }
        let mut contacts = [VhidTouchpadContact::default(); VHID_MAX_TOUCHPAD_CONTACTS];
        for (i, slot) in contacts.iter_mut().enumerate() {
            let off = 16 + i * VhidTouchpadContact::WIRE_SIZE;
            *slot =
                VhidTouchpadContact::from_bytes(&bytes[off..off + VhidTouchpadContact::WIRE_SIZE])?;
        }
        Some(Self {
            header,
            buttons: bytes[8],
            contact_count: bytes[9],
            flags: u16::from_le_bytes([bytes[10], bytes[11]]),
            scan_time: u16::from_le_bytes([bytes[12], bytes[13]]),
            reserved: u16::from_le_bytes([bytes[14], bytes[15]]),
            contacts,
        })
    }

    pub fn to_bytes(&self) -> [u8; Self::WIRE_SIZE] {
        let mut out = [0u8; Self::WIRE_SIZE];
        self.header.write_to(&mut out[0..8]);
        out[8] = self.buttons;
        out[9] = self.contact_count;
        out[10..12].copy_from_slice(&self.flags.to_le_bytes());
        out[12..14].copy_from_slice(&self.scan_time.to_le_bytes());
        out[14..16].copy_from_slice(&self.reserved.to_le_bytes());
        for (i, contact) in self.contacts.iter().enumerate() {
            let off = 16 + i * VhidTouchpadContact::WIRE_SIZE;
            contact.write_to(&mut out[off..off + VhidTouchpadContact::WIRE_SIZE]);
        }
        out
    }
}

/// 16-byte Precision Touchpad configuration status (`IOCTL_VHID_QUERY_TOUCHPAD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct VhidTouchpadStatusResponse {
    pub header: RequestHeader,
    pub input_mode: u8,
    pub surface: u8,
    pub buttons: u8,
    pub active: u8,
    pub early_contacts: u32,
}

impl VhidTouchpadStatusResponse {
    pub const WIRE_SIZE: usize = 16;

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < Self::WIRE_SIZE {
            return None;
        }
        Some(Self {
            header: RequestHeader::from_bytes(&bytes[0..8])?,
            input_mode: bytes[8],
            surface: bytes[9],
            buttons: bytes[10],
            active: bytes[11],
            early_contacts: u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
        })
    }

    pub fn to_bytes(&self) -> [u8; Self::WIRE_SIZE] {
        let mut out = [0u8; Self::WIRE_SIZE];
        self.header.write_to(&mut out[0..8]);
        out[8] = self.input_mode;
        out[9] = self.surface;
        out[10] = self.buttons;
        out[11] = self.active;
        out[12..16].copy_from_slice(&self.early_contacts.to_le_bytes());
        out
    }
}
