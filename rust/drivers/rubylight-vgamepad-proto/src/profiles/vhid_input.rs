// Copyright (c) 2026 RamazanKara (https://github.com/RamazanKara/Rubylight)
// SPDX-License-Identifier: MIT
//
// Keyboard NKRO bitmap & consumer control descriptor structure adapted from
// Nonary/libvirtualgamepad (Copyright (c) 2026 Chase Payne, MIT).
// Precision Touchpad certification status blob from imbushuo's mac-precision-touchpad
// (`AmtPtpDeviceSpiKm/Hid.h`, MIT, Copyright 2018 Bingxing Wang).

//! Standard HID report descriptors, device identities, and constants for
//! Rubylight's first-party UMDF2 VHF virtual keyboard, mouse, and Windows
//! Precision Touchpad child devices.
//!
//! All three use standard Windows inbox HID class drivers (`kbdhid.sys`,
//! `mouhid.sys`, and the Windows Precision Touchpad HID stack) directly over
//! UMDF2 VHF without any unsigned kernel-mode driver.

use crate::protocol::CONTROLLER_CONTAINER_BASE;

/// pid.codes open-source vendor ID shared with Rubylight's virtual HID devices.
pub const VENDOR_ID: u16 = 0x1209;
pub const MOUSE_PRODUCT_ID: u16 = 0x52B1;
pub const TOUCHPAD_PRODUCT_ID: u16 = 0x52B2;
pub const KEYBOARD_PRODUCT_ID: u16 = 0x52B3;
pub const VERSION_NUMBER: u16 = 0x0100;

/// Unique ContainerIDs for the three input child devices (disjoint from gamepad slots `0..16`).
pub const KEYBOARD_CONTAINER_ID: u128 = CONTROLLER_CONTAINER_BASE | 0x80;
pub const MOUSE_CONTAINER_ID: u128 = CONTROLLER_CONTAINER_BASE | 0x81;
pub const TOUCHPAD_CONTAINER_ID: u128 = CONTROLLER_CONTAINER_BASE | 0x82;

macro_rules! utf16_slice {
    ($bytes:literal) => {{
        const LEN: usize = $bytes.len();
        const ARR: [u16; LEN] = {
            let mut out = [0u16; LEN];
            let mut i = 0;
            while i < LEN {
                out[i] = $bytes[i] as u16;
                i += 1;
            }
            out
        };
        &ARR
    }};
}

pub const KEYBOARD_HARDWARE_IDS_UTF16: &[u16] = utf16_slice!(b"HID\\VID_1209&PID_52B3\0\0");
pub const MOUSE_HARDWARE_IDS_UTF16: &[u16] = utf16_slice!(b"HID\\VID_1209&PID_52B1\0\0");
pub const TOUCHPAD_HARDWARE_IDS_UTF16: &[u16] = utf16_slice!(b"HID\\VID_1209&PID_52B2\0\0");

pub const KEYBOARD_INSTANCE_ID_UTF16: &[u16] = utf16_slice!(b"RubylightKeyboard\0");
pub const MOUSE_INSTANCE_ID_UTF16: &[u16] = utf16_slice!(b"RubylightMouse\0");
pub const TOUCHPAD_INSTANCE_ID_UTF16: &[u16] = utf16_slice!(b"RubylightTouchpad\0");

// ── Keyboard & Consumer Controls ─────────────────────────────────────────────

pub const KEYBOARD_REPORT_ID: u8 = 1;
pub const CONSUMER_REPORT_ID: u8 = 2;
/// 232 keys (`0x00..=0xE7`) packed into 29 bitmap bytes.
pub const KEYBOARD_BITMAP_BYTES: usize = 29;
/// Report ID (1) + 29 bitmap bytes = 30 bytes.
pub const KEYBOARD_REPORT_BYTES: usize = 1 + KEYBOARD_BITMAP_BYTES;
/// Report ID (2) + 1 byte (7 consumer keys + 1 padding bit) = 2 bytes.
pub const CONSUMER_REPORT_BYTES: usize = 2;

/// NKRO HID Keyboard (232-bit bitmap + 5-bit LED output report) and Consumer Control
/// (Mute, Vol+, Vol-, Play/Pause, Next, Prev, Stop).
pub const KEYBOARD_REPORT_DESCRIPTOR: &[u8] = &[
    // Collection 1: Standard NKRO Keyboard (Usage Page 0x01, Usage 0x06)
    0x05,
    0x01, // Usage Page (Generic Desktop)
    0x09,
    0x06, // Usage (Keyboard)
    0xA1,
    0x01, // Collection (Application)
    0x85,
    KEYBOARD_REPORT_ID, // Report ID (1)
    0x05,
    0x07, //   Usage Page (Keyboard/Keypad)
    0x19,
    0x00, //   Usage Minimum (0x00)
    0x29,
    0xE7, //   Usage Maximum (0xE7)
    0x15,
    0x00, //   Logical Minimum (0)
    0x25,
    0x01, //   Logical Maximum (1)
    0x75,
    0x01, //   Report Size (1)
    0x95,
    0xE8, //   Report Count (232 = 29 bytes)
    0x81,
    0x02, //   Input (Data, Var, Abs)
    // 5 keyboard indicator LEDs + 3 constant bits (Output report ID 1)
    0x05,
    0x08, //   Usage Page (LEDs)
    0x19,
    0x01, //   Usage Minimum (Num Lock)
    0x29,
    0x05, //   Usage Maximum (Kana)
    0x75,
    0x01, //   Report Size (1)
    0x95,
    0x05, //   Report Count (5)
    0x91,
    0x02, //   Output (Data, Var, Abs)
    0x75,
    0x03, //   Report Size (3)
    0x95,
    0x01, //   Report Count (1)
    0x91,
    0x01, //   Output (Const)
    0xC0, // End Collection
    // Collection 2: Consumer Controls (Usage Page 0x0C, Usage 0x01)
    0x05,
    0x0C, // Usage Page (Consumer)
    0x09,
    0x01, // Usage (Consumer Control)
    0xA1,
    0x01, // Collection (Application)
    0x85,
    CONSUMER_REPORT_ID, // Report ID (2)
    0x09,
    0xE2, //   Usage (Mute)
    0x09,
    0xE9, //   Usage (Volume Increment)
    0x09,
    0xEA, //   Usage (Volume Decrement)
    0x09,
    0xCD, //   Usage (Play/Pause)
    0x09,
    0xB5, //   Usage (Scan Next Track)
    0x09,
    0xB6, //   Usage (Scan Previous Track)
    0x09,
    0xB7, //   Usage (Stop)
    0x15,
    0x00, //   Logical Minimum (0)
    0x25,
    0x01, //   Logical Maximum (1)
    0x75,
    0x01, //   Report Size (1)
    0x95,
    0x07, //   Report Count (7)
    0x81,
    0x02, //   Input (Data, Var, Abs)
    0x75,
    0x01, //   Report Size (1)
    0x95,
    0x01, //   Report Count (1)
    0x81,
    0x03, //   Input (Const, Var, Abs)
    0xC0, // End Collection
];

/// Maps a Consumer Control usage ID (`0x00E2`, `0x00E9`, etc.) to its bit mask in Report ID 2.
pub const fn consumer_usage_bit(usage: u16) -> Option<u8> {
    match usage {
        0x00E2 => Some(1 << 0), // Mute
        0x00E9 => Some(1 << 1), // Volume Up
        0x00EA => Some(1 << 2), // Volume Down
        0x00CD => Some(1 << 3), // Play/Pause
        0x00B5 => Some(1 << 4), // Scan Next Track
        0x00B6 => Some(1 << 5), // Scan Previous Track
        0x00B7 => Some(1 << 6), // Stop
        _ => None,
    }
}

// ── Relative + Absolute Mouse ────────────────────────────────────────────────

pub const MOUSE_RELATIVE_REPORT_ID: u8 = 1;
pub const MOUSE_ABSOLUTE_REPORT_ID: u8 = 2;
pub const MOUSE_MULTIPLIER_FEATURE_ID: u8 = 3;
pub const MOUSE_WHEEL_MULTIPLIER: i32 = 8;
pub const MOUSE_ABSOLUTE_MAX: u16 = 32767;
pub const MOUSE_NOTCH: i32 = 120;
pub const MOUSE_RELATIVE_REPORT_BYTES: usize = 8;
pub const MOUSE_ABSOLUTE_REPORT_BYTES: usize = 6;

/// Relative mouse (5 buttons, 16-bit X/Y, wheel + AC pan with 8x resolution multipliers)
/// plus absolute pointer collection (0..32767). Byte-for-byte identical to
/// `butterpollo_input_policy::virtual_hid::MOUSE_REPORT_DESCRIPTOR`.
pub const MOUSE_REPORT_DESCRIPTOR: &[u8] = &[
    0x05,
    0x01, // Usage Page (Generic Desktop)
    0x09,
    0x02, // Usage (Mouse)
    0xA1,
    0x01, // Collection (Application)
    0x85,
    MOUSE_RELATIVE_REPORT_ID, //   Report ID (1)
    0x09,
    0x01, //   Usage (Pointer)
    0xA1,
    0x00, //   Collection (Physical)
    0x05,
    0x09, //     Usage Page (Button)
    0x19,
    0x01, //     Usage Minimum (1)
    0x29,
    0x05, //     Usage Maximum (5)
    0x15,
    0x00, //     Logical Minimum (0)
    0x25,
    0x01, //     Logical Maximum (1)
    0x75,
    0x01, //     Report Size (1)
    0x95,
    0x05, //     Report Count (5)
    0x81,
    0x02, //     Input (Data, Var, Abs)
    0x75,
    0x03, //     Report Size (3)
    0x95,
    0x01, //     Report Count (1)
    0x81,
    0x01, //     Input (Const)
    0x05,
    0x01, //     Usage Page (Generic Desktop)
    0x09,
    0x30, //     Usage (X)
    0x09,
    0x31, //     Usage (Y)
    0x16,
    0x01,
    0x80, //     Logical Minimum (-32767)
    0x26,
    0xFF,
    0x7F, //     Logical Maximum (32767)
    0x75,
    0x10, //     Report Size (16)
    0x95,
    0x02, //     Report Count (2)
    0x81,
    0x06, //     Input (Data, Var, Rel)
    0xA1,
    0x02, //     Collection (Logical)
    0x85,
    MOUSE_MULTIPLIER_FEATURE_ID, //       Report ID (3)
    0x09,
    0x48, //       Usage (Resolution Multiplier)
    0x15,
    0x00, //       Logical Minimum (0)
    0x25,
    0x01, //       Logical Maximum (1)
    0x35,
    0x01, //       Physical Minimum (1)
    0x45,
    MOUSE_WHEEL_MULTIPLIER as u8, //       Physical Maximum (8)
    0x75,
    0x02, //       Report Size (2)
    0x95,
    0x01, //       Report Count (1)
    0xB1,
    0x02, //       Feature (Data, Var, Abs)
    0x85,
    MOUSE_RELATIVE_REPORT_ID, //       Report ID (1)
    0x35,
    0x00, //       Physical Minimum (0)
    0x45,
    0x00, //       Physical Maximum (0)
    0x09,
    0x38, //       Usage (Wheel)
    0x15,
    0x81, //       Logical Minimum (-127)
    0x25,
    0x7F, //       Logical Maximum (127)
    0x75,
    0x08, //       Report Size (8)
    0x95,
    0x01, //       Report Count (1)
    0x81,
    0x06, //       Input (Data, Var, Rel)
    0xC0, //     End Collection
    0xA1,
    0x02, //     Collection (Logical)
    0x85,
    MOUSE_MULTIPLIER_FEATURE_ID, //       Report ID (3)
    0x09,
    0x48, //       Usage (Resolution Multiplier)
    0x15,
    0x00, //       Logical Minimum (0)
    0x25,
    0x01, //       Logical Maximum (1)
    0x35,
    0x01, //       Physical Minimum (1)
    0x45,
    MOUSE_WHEEL_MULTIPLIER as u8, //       Physical Maximum (8)
    0x75,
    0x02, //       Report Size (2)
    0x95,
    0x01, //       Report Count (1)
    0xB1,
    0x02, //       Feature (Data, Var, Abs)
    0x35,
    0x00, //       Physical Minimum (0)
    0x45,
    0x00, //       Physical Maximum (0)
    0x75,
    0x04, //       Report Size (4)
    0xB1,
    0x01, //       Feature (Const)
    0x85,
    MOUSE_RELATIVE_REPORT_ID, //       Report ID (1)
    0x05,
    0x0C, //       Usage Page (Consumer)
    0x0A,
    0x38,
    0x02, //       Usage (AC Pan)
    0x15,
    0x81, //       Logical Minimum (-127)
    0x25,
    0x7F, //       Logical Maximum (127)
    0x75,
    0x08, //       Report Size (8)
    0x95,
    0x01, //       Report Count (1)
    0x81,
    0x06, //       Input (Data, Var, Rel)
    0xC0, //     End Collection
    0xC0, //   End Collection
    0xC0, // End Collection
    0x05,
    0x01, // Usage Page (Generic Desktop)
    0x09,
    0x02, // Usage (Mouse)
    0xA1,
    0x01, // Collection (Application)
    0x85,
    MOUSE_ABSOLUTE_REPORT_ID, //   Report ID (2)
    0x09,
    0x01, //   Usage (Pointer)
    0xA1,
    0x00, //   Collection (Physical)
    0x05,
    0x09, //     Usage Page (Button)
    0x19,
    0x01, //     Usage Minimum (1)
    0x29,
    0x05, //     Usage Maximum (5)
    0x15,
    0x00, //     Logical Minimum (0)
    0x25,
    0x01, //     Logical Maximum (1)
    0x75,
    0x01, //     Report Size (1)
    0x95,
    0x05, //     Report Count (5)
    0x81,
    0x02, //     Input (Data, Var, Abs)
    0x75,
    0x03, //     Report Size (3)
    0x95,
    0x01, //     Report Count (1)
    0x81,
    0x01, //     Input (Const)
    0x05,
    0x01, //     Usage Page (Generic Desktop)
    0x09,
    0x30, //     Usage (X)
    0x09,
    0x31, //     Usage (Y)
    0x15,
    0x00, //     Logical Minimum (0)
    0x26,
    0xFF,
    0x7F, //     Logical Maximum (32767)
    0x75,
    0x10, //     Report Size (16)
    0x95,
    0x02, //     Report Count (2)
    0x81,
    0x02, //     Input (Data, Var, Abs)
    0xC0, //   End Collection
    0xC0, // End Collection
];

// ── Windows Precision Touchpad ───────────────────────────────────────────────

pub const PTP_MAX_CONTACTS: usize = 5;
pub const PTP_DEFAULT_SIZE_MM: (u16, u16) = (105, 70);
pub const PTP_INPUT_MODE_ID: u8 = 3;
pub const PTP_TOUCH_ID: u8 = 4;
pub const PTP_CAPABILITIES_ID: u8 = 5;
pub const PTP_CERTIFICATION_ID: u8 = 6;
pub const PTP_FUNCTION_SWITCH_ID: u8 = 7;
pub const PTP_INPUT_MODE_TOUCHPAD: u8 = 3;
pub const PTP_TOUCH_REPORT_BYTES: usize = 1 + PTP_MAX_CONTACTS * 5 + 2 + 1 + 1;

const PTP_HEADER_LEN: usize = 8;
const PTP_FINGER_LEN: usize = 73;
const PTP_TRAILER_LEN: usize = 138;
pub const PTP_DESCRIPTOR_LEN: usize =
    PTP_HEADER_LEN + PTP_MAX_CONTACTS * PTP_FINGER_LEN + PTP_TRAILER_LEN;

/// The Precision Touchpad certification status blob (Usage 0xC5 of page 0xFF00),
/// from imbushuo's mac-precision-touchpad (MIT, Copyright 2018 Bingxing Wang).
pub const PTP_CERTIFICATION_BLOB: [u8; 256] = [
    0xfc, 0x28, 0xfe, 0x84, 0x40, 0xcb, 0x9a, 0x87, 0x0d, 0xbe, 0x57, 0x3c, 0xb6, 0x70, 0x09, 0x88,
    0x07, 0x97, 0x2d, 0x2b, 0xe3, 0x38, 0x34, 0xb6, 0x6c, 0xed, 0xb0, 0xf7, 0xe5, 0x9c, 0xf6, 0xc2,
    0x2e, 0x84, 0x1b, 0xe8, 0xb4, 0x51, 0x78, 0x43, 0x1f, 0x28, 0x4b, 0x7c, 0x2d, 0x53, 0xaf, 0xfc,
    0x47, 0x70, 0x1b, 0x59, 0x6f, 0x74, 0x43, 0xc4, 0xf3, 0x47, 0x18, 0x53, 0x1a, 0xa2, 0xa1, 0x71,
    0xc7, 0x95, 0x0e, 0x31, 0x55, 0x21, 0xd3, 0xb5, 0x1e, 0xe9, 0x0c, 0xba, 0xec, 0xb8, 0x89, 0x19,
    0x3e, 0xb3, 0xaf, 0x75, 0x81, 0x9d, 0x53, 0xb9, 0x41, 0x57, 0xf4, 0x6d, 0x39, 0x25, 0x29, 0x7c,
    0x87, 0xd9, 0xb4, 0x98, 0x45, 0x7d, 0xa7, 0x26, 0x9c, 0x65, 0x3b, 0x85, 0x68, 0x89, 0xd7, 0x3b,
    0xbd, 0xff, 0x14, 0x67, 0xf2, 0x2b, 0xf0, 0x2a, 0x41, 0x54, 0xf0, 0xfd, 0x2c, 0x66, 0x7c, 0xf8,
    0xc0, 0x8f, 0x33, 0x13, 0x03, 0xf1, 0xd3, 0xc1, 0x0b, 0x89, 0xd9, 0x1b, 0x62, 0xcd, 0x51, 0xb7,
    0x80, 0xb8, 0xaf, 0x3a, 0x10, 0xc1, 0x8a, 0x5b, 0xe8, 0x8a, 0x56, 0xf0, 0x8c, 0xaa, 0xfa, 0x35,
    0xe9, 0x42, 0xc4, 0xd8, 0x55, 0xc3, 0x38, 0xcc, 0x2b, 0x53, 0x5c, 0x69, 0x52, 0xd5, 0xc8, 0x73,
    0x02, 0x38, 0x7c, 0x73, 0xb6, 0x41, 0xe7, 0xff, 0x05, 0xd8, 0x2b, 0x79, 0x9a, 0xe2, 0x34, 0x60,
    0x8f, 0xa3, 0x32, 0x1f, 0x09, 0x78, 0x62, 0xbc, 0x80, 0xe3, 0x0f, 0xbd, 0x65, 0x20, 0x08, 0x13,
    0xc1, 0xe2, 0xee, 0x53, 0x2d, 0x86, 0x7e, 0xa7, 0x5a, 0xc5, 0xd3, 0x7d, 0x98, 0xbe, 0x31, 0x48,
    0x1f, 0xfb, 0xda, 0xaf, 0xa2, 0xa8, 0x6a, 0x89, 0xd6, 0xbf, 0xf2, 0xd3, 0x32, 0x2a, 0x9a, 0xe4,
    0xcf, 0x17, 0xb7, 0xb8, 0xf4, 0xe1, 0x33, 0x08, 0x24, 0x8b, 0xc4, 0x43, 0xa5, 0xe5, 0x24, 0xc2,
];

/// Computes the logical/physical maximum of each axis in 0.1 mm units (capped at 3 m).
pub const fn touchpad_extent(width_mm: u16, height_mm: u16) -> (u16, u16) {
    let (w, h) = if width_mm == 0 || height_mm == 0 {
        PTP_DEFAULT_SIZE_MM
    } else {
        (width_mm, height_mm)
    };
    let cw = if w < 1 {
        1
    } else if w > 3000 {
        3000
    } else {
        w
    };
    let ch = if h < 1 {
        1
    } else if h > 3000 {
        3000
    } else {
        h
    };
    (cw * 10, ch * 10)
}

/// Builds the fixed-size Windows Precision Touchpad HID report descriptor for a
/// `width_mm` x `height_mm` surface without heap allocation (`#![no_std]`).
/// Byte-for-byte identical to `butterpollo_input_policy::virtual_hid::touchpad_report_descriptor`.
pub const fn ptp_report_descriptor(width_mm: u16, height_mm: u16) -> [u8; PTP_DESCRIPTOR_LEN] {
    let (x, y) = touchpad_extent(width_mm, height_mm);
    let [xl, xh] = x.to_le_bytes();
    let [yl, yh] = y.to_le_bytes();

    let header: [u8; PTP_HEADER_LEN] = [
        0x05,
        0x0d, // Usage Page (Digitizer)
        0x09,
        0x05, // Usage (Touch Pad)
        0xa1,
        0x01, // Collection (Application)
        0x85,
        PTP_TOUCH_ID, //   Report ID (4)
    ];

    let finger: [u8; PTP_FINGER_LEN] = [
        0x05, 0x0d, //   Usage Page (Digitizer)
        0x09, 0x22, //   Usage (Finger)
        0xa1, 0x02, //   Collection (Logical)
        0x15, 0x00, //     Logical Minimum (0)
        0x25, 0x01, //     Logical Maximum (1)
        0x75, 0x01, //     Report Size (1)
        0x95, 0x01, //     Report Count (1)
        0x09, 0x47, //     Usage (Confidence)
        0x81, 0x02, //     Input (Data, Var, Abs)
        0x09, 0x42, //     Usage (Tip Switch)
        0x81, 0x02, //     Input (Data, Var, Abs)
        0x25, 0x07, //     Logical Maximum (7)
        0x75, 0x03, //     Report Size (3)
        0x09, 0x51, //     Usage (Contact Identifier)
        0x81, 0x02, //     Input (Data, Var, Abs)
        0x81, 0x03, //     Input (Const): 3 bits
        0x05, 0x01, //     Usage Page (Generic Desktop)
        0x15, 0x00, //     Logical Minimum (0)
        0x26, xl, xh, //     Logical Maximum (width in 0.1 mm)
        0x75, 0x10, //     Report Size (16)
        0x55, 0x0e, //     Unit Exponent (-2)
        0x65, 0x11, //     Unit (SI Linear: centimetre)
        0x09, 0x30, //     Usage (X)
        0x35, 0x00, //     Physical Minimum (0)
        0x46, xl, xh, //     Physical Maximum (width)
        0x95, 0x01, //     Report Count (1)
        0x81, 0x02, //     Input (Data, Var, Abs)
        0x26, yl, yh, //     Logical Maximum (height in 0.1 mm)
        0x46, yl, yh, //     Physical Maximum (height)
        0x09, 0x31, //     Usage (Y)
        0x81, 0x02, //     Input (Data, Var, Abs)
        0x45, 0x00, //     Physical Maximum (0)
        0x55, 0x00, //     Unit Exponent (0)
        0x65, 0x00, //     Unit (None)
        0xc0, //   End Collection
    ];

    let trailer: [u8; PTP_TRAILER_LEN] = [
        0x05,
        0x0d, //   Usage Page (Digitizer)
        0x55,
        0x0c, //   Unit Exponent (-4)
        0x66,
        0x01,
        0x10, //   Unit (SI Linear: second)
        0x47,
        0xff,
        0xff,
        0x00,
        0x00, //   Physical Maximum (65535)
        0x27,
        0xff,
        0xff,
        0x00,
        0x00, //   Logical Maximum (65535)
        0x75,
        0x10, //   Report Size (16)
        0x95,
        0x01, //   Report Count (1)
        0x09,
        0x56, //   Usage (Scan Time)
        0x81,
        0x02, //   Input (Data, Var, Abs)
        0x45,
        0x00, //   Physical Maximum (0)
        0x55,
        0x00, //   Unit Exponent (0)
        0x65,
        0x00, //   Unit (None)
        0x09,
        0x54, //   Usage (Contact Count)
        0x25,
        0x7f, //   Logical Maximum (127)
        0x75,
        0x08, //   Report Size (8)
        0x81,
        0x02, //   Input (Data, Var, Abs)
        0x05,
        0x09, //   Usage Page (Button)
        0x09,
        0x01, //   Usage (Button 1)
        0x25,
        0x01, //   Logical Maximum (1)
        0x75,
        0x01, //   Report Size (1)
        0x81,
        0x02, //   Input (Data, Var, Abs)
        0x95,
        0x07, //   Report Count (7)
        0x81,
        0x03, //   Input (Const)
        0x05,
        0x0d, //   Usage Page (Digitizer)
        0x85,
        PTP_CAPABILITIES_ID, //   Report ID (5)
        0x09,
        0x55, //   Usage (Contact Count Maximum)
        0x09,
        0x59, //   Usage (Pad Type)
        0x25,
        0x0f, //   Logical Maximum (15)
        0x75,
        0x04, //   Report Size (4)
        0x95,
        0x02, //   Report Count (2)
        0xb1,
        0x02, //   Feature (Data, Var, Abs)
        0x06,
        0x00,
        0xff, //   Usage Page (Vendor 0xFF00)
        0x85,
        PTP_CERTIFICATION_ID, //   Report ID (6)
        0x09,
        0xc5, //   Usage (Certification Status)
        0x15,
        0x00, //   Logical Minimum (0)
        0x26,
        0xff,
        0x00, //   Logical Maximum (255)
        0x75,
        0x08, //   Report Size (8)
        0x96,
        0x00,
        0x01, //   Report Count (256)
        0xb1,
        0x02, //   Feature (Data, Var, Abs)
        0xc0, // End Collection
        0x05,
        0x0d, // Usage Page (Digitizer)
        0x09,
        0x0e, // Usage (Device Configuration)
        0xa1,
        0x01, // Collection (Application)
        0x85,
        PTP_INPUT_MODE_ID, //   Report ID (3)
        0x09,
        0x22, //   Usage (Finger)
        0xa1,
        0x02, //   Collection (Logical)
        0x09,
        0x52, //     Usage (Input Mode)
        0x15,
        0x00, //     Logical Minimum (0)
        0x25,
        0x0a, //     Logical Maximum (10)
        0x75,
        0x08, //     Report Size (8)
        0x95,
        0x01, //     Report Count (1)
        0xb1,
        0x02, //     Feature (Data, Var, Abs)
        0xc0, //   End Collection
        0x09,
        0x22, //   Usage (Finger)
        0xa1,
        0x00, //   Collection (Physical)
        0x85,
        PTP_FUNCTION_SWITCH_ID, //     Report ID (7)
        0x09,
        0x57, //     Usage (Surface Switch)
        0x09,
        0x58, //     Usage (Button Switch)
        0x25,
        0x01, //     Logical Maximum (1)
        0x75,
        0x01, //     Report Size (1)
        0x95,
        0x02, //     Report Count (2)
        0xb1,
        0x02, //     Feature (Data, Var, Abs)
        0x95,
        0x06, //     Report Count (6)
        0xb1,
        0x03, //     Feature (Const)
        0xc0, //   End Collection
        0xc0, // End Collection
    ];

    let mut out = [0u8; PTP_DESCRIPTOR_LEN];
    let mut pos = 0;
    let mut i = 0;
    while i < header.len() {
        out[pos] = header[i];
        pos += 1;
        i += 1;
    }
    let mut f = 0;
    while f < PTP_MAX_CONTACTS {
        let mut j = 0;
        while j < finger.len() {
            out[pos] = finger[j];
            pos += 1;
            j += 1;
        }
        f += 1;
    }
    let mut t = 0;
    while t < trailer.len() {
        out[pos] = trailer[t];
        pos += 1;
        t += 1;
    }
    out
}
