// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! RS-Key firmware capability profile.

use crate::hal::common::FirmwareVersion;
use crate::hal::firmwares::FirmwareTrait;
use crate::hal::types::FirmwareType;

#[derive(Debug, Clone)]
pub struct RSKeyFirmware {
    version: FirmwareVersion,
}

impl RSKeyFirmware {
    pub fn new(version: FirmwareVersion) -> Self {
        Self { version }
    }
}

impl FirmwareTrait for RSKeyFirmware {
    fn firmware_type(&self) -> FirmwareType {
        FirmwareType::RSKey
    }

    fn version(&self) -> &FirmwareVersion {
        &self.version
    }

    /// RS-Key does not accept PicoForge's legacy hardware-config command path.
    fn supports_legacy_fido_hardware_config(&self) -> bool {
        false
    }

    /// Probe CONFIG_READ over the vendor command selected by bcdDevice.
    fn supports_fido_config_write(&self) -> bool {
        true
    }

    fn supports_rs_key_vendor_command(&self) -> bool {
        true
    }

    fn supports_rescue_channel(&self) -> bool {
        true
    }
}
