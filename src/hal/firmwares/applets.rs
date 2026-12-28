// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Per-firmware capability profiles for the CCID applets.

use crate::hal::applets::{OathFeatures, OpenPgpFeatures, OtpFeatures, PivFeatures};
use crate::hal::firmwares::{AnyFirmware, PicoFidoFirmware, RSKeyFirmware};
use crate::hal::types::FirmwareType;

/// Feature answers per applet; `None` means the firmware does not expose the applet and screens show an empty state.
pub trait AppletProfile {
    fn oath(&self) -> Option<OathFeatures> {
        None
    }
    fn otp(&self) -> Option<OtpFeatures> {
        None
    }
    fn piv(&self) -> Option<PivFeatures> {
        None
    }
    fn openpgp(&self) -> Option<OpenPgpFeatures> {
        None
    }
}

impl AppletProfile for RSKeyFirmware {
    fn oath(&self) -> Option<OathFeatures> {
        // From the RS-Key rsk-oath wire audit: full Yubico-Authenticator parity.
        Some(OathFeatures {
            rename: true,
            touch: true,
            sha512: true,
            password: true,
        })
    }

    fn otp(&self) -> Option<OtpFeatures> {
        // rsk-otp implements all four slot types over four slots (3/4 = extension).
        Some(OtpFeatures {
            slots: 4,
            chalresp: true,
            hotp: true,
            static_pw: true,
            yubiotp: true,
            swap: true,
        })
    }

    fn piv(&self) -> Option<PivFeatures> {
        Some(PivFeatures {
            generate: true,
            import_cert: true,
            attestation: true,
            retired_slots: true,
        })
    }

    fn openpgp(&self) -> Option<OpenPgpFeatures> {
        // rsk-openpgp implements OpenPGP Card 3.4 with RSA + the full EC set
        // (Weierstrass / Ed25519 / X25519), per-key touch, and reset code.
        Some(OpenPgpFeatures {
            generate: true,
            touch: true,
            reset_code: true,
            ecc: true,
        })
    }
}

impl AppletProfile for PicoFidoFirmware {
    fn oath(&self) -> Option<OathFeatures> {
        Some(OathFeatures {
            rename: true,
            touch: true,
            sha512: true,
            password: true,
        })
    }

    fn otp(&self) -> Option<OtpFeatures> {
        Some(OtpFeatures {
            slots: 4,
            chalresp: true,
            hotp: true,
            static_pw: true,
            yubiotp: true,
            swap: true,
        })
    }
}

impl AnyFirmware {
    /// OATH feature profile for the inner firmware.
    pub fn oath_features(&self) -> Option<OathFeatures> {
        match self {
            Self::PicoFido(fw) => fw.oath(),
            Self::RSKey(fw) => fw.oath(),
            _ => None,
        }
    }

    /// OTP feature profile for the inner firmware.
    pub fn otp_features(&self) -> Option<OtpFeatures> {
        match self {
            Self::PicoFido(fw) => fw.otp(),
            Self::RSKey(fw) => fw.otp(),
            _ => None,
        }
    }

    /// PIV feature profile for the inner firmware.
    pub fn piv_features(&self) -> Option<PivFeatures> {
        match self {
            Self::PicoFido(fw) => fw.piv(),
            Self::RSKey(fw) => fw.piv(),
            Self::SmartCard(FirmwareType::PicoOpenPgp, _) => Some(PivFeatures {
                generate: true,
                import_cert: true,
                attestation: true,
                retired_slots: true,
            }),
            _ => None,
        }
    }

    /// OpenPGP feature profile for the inner firmware.
    pub fn openpgp_features(&self) -> Option<OpenPgpFeatures> {
        match self {
            Self::PicoFido(fw) => fw.openpgp(),
            Self::RSKey(fw) => fw.openpgp(),
            Self::SmartCard(FirmwareType::PicoOpenPgp, _) => Some(OpenPgpFeatures {
                generate: true,
                touch: true,
                reset_code: true,
                ecc: true,
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applets_are_scoped_to_their_firmware() {
        for (kind, version, expected) in [
            (FirmwareType::RSKey, "5.8.0", [true; 4]),
            (FirmwareType::PicoFido, "8.0", [true, true, false, false]),
            (FirmwareType::PicoOpenPgp, "5.0", [false, false, true, true]),
            (FirmwareType::PicoHsm, "6.6", [false; 4]),
            (FirmwareType::Unknown, "0.0", [false; 4]),
        ] {
            let firmware = AnyFirmware::new(kind.clone(), version);
            assert_eq!(firmware.firmware_type(), kind);
            assert_eq!(
                firmware.supports_rs_key_vendor_command(),
                kind == FirmwareType::RSKey
            );
            assert_eq!(
                [
                    firmware.oath_features().is_some(),
                    firmware.otp_features().is_some(),
                    firmware.piv_features().is_some(),
                    firmware.openpgp_features().is_some(),
                ],
                expected,
                "{kind}"
            );
        }
    }
}
