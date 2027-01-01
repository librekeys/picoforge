// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Hardware abstraction layer for FIDO HID, Rescue APDUs, and CCID applets.

pub mod apdu;
pub mod applets;
pub mod common;
pub mod fido;
pub mod firmware;
pub mod firmwares;
pub mod io;
pub mod offboard;
pub mod rescue;
pub mod rskey_version;
pub mod transport;
pub mod types;
