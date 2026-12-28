// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

#![allow(dead_code)]

//! Firmware-type abstraction layer and per-firmware capability gating.

pub mod applets;
pub mod picofido;
pub mod rskey;

pub use picofido::*;
pub use rskey::*;

use crate::hal::common::FirmwareVersion;
use crate::hal::types::*;

/// Dispatch enum wrapping a concrete firmware implementation.
#[derive(Debug, Clone)]
pub enum AnyFirmware {
    PicoFido(PicoFidoFirmware),
    RSKey(RSKeyFirmware),
    #[doc = "A Rescue device without a FIDO transport."]
    SmartCard(FirmwareType, FirmwareVersion),
    #[doc = "Unidentified devices have no vendor capabilities."]
    Unknown(FirmwareVersion),
}

/// Capability gating per firmware variant.
pub trait FirmwareTrait {
    fn firmware_type(&self) -> FirmwareType;
    fn version(&self) -> &FirmwareVersion;
    fn major_minor(&self) -> (u16, u16) {
        (self.version().major, self.version().minor)
    }
    fn version_str(&self) -> &str {
        &self.version().raw
    }

    /// Whether the firmware accepts legacy FIDO hardware-config commands.
    fn supports_legacy_fido_hardware_config(&self) -> bool;
    /// Whether the firmware accepts FIDO config writes.
    fn supports_fido_config_write(&self) -> bool;
    /// Whether RS-Key-specific vendor commands are available.
    fn supports_rs_key_vendor_command(&self) -> bool;
    /// Whether the PC/SC rescue channel can be activated.
    fn supports_rescue_channel(&self) -> bool;
}

impl AnyFirmware {
    /// Detect firmware type from the authenticator's AAGUID hex string.
    pub fn detect_by_aaguid(aaguid: &str) -> FirmwareType {
        if aaguid == crate::hal::types::RSKEY_AAGUID {
            FirmwareType::RSKey
        } else if aaguid == crate::hal::types::PICOFIDO_AAGUID
            || aaguid == crate::hal::types::LKONE_AAGUID
        {
            FirmwareType::PicoFido
        } else {
            FirmwareType::Unknown
        }
    }

    /// Construct an `AnyFirmware` from a known firmware type and version string.
    pub fn new(firmware_variant: FirmwareType, version: &str) -> Self {
        Self::new_with_legacy(firmware_variant, version, false)
    }

    /// Construct an `AnyFirmware` with an explicit legacy-vendor flag for pico-fido.
    pub fn new_with_legacy(
        firmware_variant: FirmwareType,
        version: &str,
        has_legacy_vendor: bool,
    ) -> Self {
        let firmware_version = FirmwareVersion::parse(version).unwrap_or_default();
        match firmware_variant {
            FirmwareType::PicoFido | FirmwareType::LkOne => Self::PicoFido(
                PicoFidoFirmware::new(firmware_version).with_legacy_vendor(has_legacy_vendor),
            ),
            FirmwareType::RSKey => Self::RSKey(RSKeyFirmware::new(firmware_version)),
            FirmwareType::PicoHsm | FirmwareType::PicoOpenPgp => {
                Self::SmartCard(firmware_variant, firmware_version)
            }
            FirmwareType::Unknown => Self::Unknown(firmware_version),
        }
    }

    /// Delegate to the inner firmware's version.
    pub fn version(&self) -> &FirmwareVersion {
        match self {
            Self::PicoFido(fw) => fw.version(),
            Self::RSKey(fw) => fw.version(),
            Self::SmartCard(_, version) | Self::Unknown(version) => version,
        }
    }

    /// Return the concrete [`FirmwareType`] of the inner firmware.
    pub fn firmware_type(&self) -> FirmwareType {
        match self {
            Self::PicoFido(_) => FirmwareType::PicoFido,
            Self::RSKey(_) => FirmwareType::RSKey,
            Self::SmartCard(kind, _) => kind.clone(),
            Self::Unknown(_) => FirmwareType::Unknown,
        }
    }

    /// Whether the inner firmware supports legacy FIDO hardware-config commands.
    pub fn supports_legacy_fido_hardware_config(&self) -> bool {
        match self {
            Self::PicoFido(fw) => fw.supports_legacy_fido_hardware_config(),
            Self::RSKey(fw) => fw.supports_legacy_fido_hardware_config(),
            Self::SmartCard(..) | Self::Unknown(_) => false,
        }
    }

    /// Whether the inner firmware supports FIDO config writes.
    pub fn supports_fido_config_write(&self) -> bool {
        match self {
            Self::PicoFido(fw) => fw.supports_fido_config_write(),
            Self::RSKey(fw) => fw.supports_fido_config_write(),
            Self::SmartCard(..) | Self::Unknown(_) => false,
        }
    }

    /// Whether the inner firmware supports the new-style (post-v7.2) FIDO hardware config path.
    pub fn supports_new_fido_hardware_config(&self) -> bool {
        match self {
            Self::PicoFido(fw) => !fw.supports_legacy_fido_hardware_config(),
            _ => false,
        }
    }

    /// Whether RS-Key-specific vendor commands are available on the inner firmware.
    pub fn supports_rs_key_vendor_command(&self) -> bool {
        match self {
            Self::RSKey(fw) => fw.supports_rs_key_vendor_command(),
            _ => false,
        }
    }

    /// Whether the PC/SC rescue channel can be used with the inner firmware.
    pub fn supports_rescue_channel(&self) -> bool {
        !matches!(self, Self::Unknown(_))
    }
}
