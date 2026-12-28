// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Firmware-agnostic CCID applet clients (OATH, OTP, PIV, OpenPGP).

pub mod oath;
pub mod openpgp;
pub mod otp;
pub mod piv;

/// OATH applet features exposed by the firmware, used to show or disable Accounts screen controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OathFeatures {
    /// RENAME (`0x05`) — YubiKey 5.3+ / RS-Key.
    pub rename: bool,
    /// Require-touch property on credentials.
    pub touch: bool,
    /// SHA-512 credentials (accepted on the wire; some hosts hide it).
    pub sha512: bool,
    /// Access-code (password) protection.
    pub password: bool,
}

/// PIV applet features a firmware exposes, read by the PIV screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PivFeatures {
    /// On-device key generation.
    pub generate: bool,
    /// Certificate import (PUT DATA).
    pub import_cert: bool,
    /// Attestation of generated keys.
    pub attestation: bool,
    /// The 20 retired key slots (82..95).
    pub retired_slots: bool,
}

/// OpenPGP applet features a firmware exposes, read by the OpenPGP screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenPgpFeatures {
    /// On-device key generation.
    pub generate: bool,
    /// Per-key touch (UIF) policy.
    pub touch: bool,
    /// Resetting-code — unblock PW1 without the admin PIN.
    pub reset_code: bool,
    /// Elliptic-curve keys (ECDSA / EdDSA / ECDH) beyond RSA.
    pub ecc: bool,
}

/// OTP applet features a firmware exposes, read by the Slots screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OtpFeatures {
    /// Number of programmable slots exposed by this firmware's profile.
    pub slots: u8,
    /// HMAC-SHA1 challenge-response programming.
    pub chalresp: bool,
    /// OATH-HOTP programming.
    pub hotp: bool,
    /// Static-password programming.
    pub static_pw: bool,
    /// Yubico-OTP programming.
    pub yubiotp: bool,
    /// Swap slots 1↔2.
    pub swap: bool,
}
