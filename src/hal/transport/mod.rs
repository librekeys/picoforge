// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Device discovery and USB/CCID transport implementations.

#[cfg(any(target_os = "macos", test))]
mod hid_worker;

pub mod ccid;
pub(crate) mod ctap;
mod ctap_ccid;
pub mod fido;
pub mod pcsc;
pub(crate) mod usb;
