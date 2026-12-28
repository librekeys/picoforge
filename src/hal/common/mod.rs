// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Shared COSE constants, firmware-version parsing, and LED-status helpers.

pub mod cose;
pub mod led;
pub mod version;

pub use led::parse_led_block;
pub use version::FirmwareVersion;
