// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Rescue applet client for hardware configuration, status, and device control.

pub mod constants;
pub mod ops;

use crate::error::PFError;
use crate::hal::transport::pcsc::PcscTransport;
use crate::hal::types::*;
use ops::RescueOperations;
mod phy;

/// Read full device status via the Rescue applet (PC/SC transport).
pub fn read_device_details() -> Result<FullDeviceStatus, PFError> {
    PcscTransport::with(constants::RESCUE_AID, |card| card.read_device_details())
}

/// Write PHY configuration to the device via the Rescue applet.
pub fn write_config(config: AppConfigInput) -> Result<String, PFError> {
    PcscTransport::with(constants::RESCUE_AID, |card| card.write_config(config))
}

/// Reboot the device (normal or BOOTSEL mode) via the Rescue applet.
pub fn reboot_device(to_bootsel: bool) -> Result<String, PFError> {
    PcscTransport::with(constants::RESCUE_AID, |card| card.reboot_device(to_bootsel))
}

/// Enable or lock secure boot via the Rescue applet.
pub fn enable_secure_boot(lock: bool) -> Result<String, PFError> {
    PcscTransport::with(constants::RESCUE_AID, |card| card.enable_secure_boot(lock))
}

/// Read LED status configuration from the vendor LED applet (RS-Key only).
pub fn read_led_config() -> Result<LedStatusConfig, PFError> {
    PcscTransport::with(constants::VENDOR_LED_AID, |card| card.read_led_config())
}

/// Write a single LED status (color + brightness) via the vendor LED applet (RS-Key only).
pub fn write_led_status(
    status: u8,
    color: u8,
    brightness: u8,
    steady: bool,
) -> Result<String, PFError> {
    PcscTransport::with(constants::VENDOR_LED_AID, |card| {
        card.write_led_status(status, color, brightness, steady)
    })
}

/// Read USB interface configuration from the Management applet (RS-Key only).
pub fn read_management_config() -> Result<ManagementAppConfig, PFError> {
    PcscTransport::with(constants::MANAGEMENT_AID, |card| {
        card.read_management_config()
    })
}

/// Write USB interface enable mask to the Management applet (RS-Key only).
pub fn write_management_config(enabled_mask: u16) -> Result<String, PFError> {
    PcscTransport::with(constants::MANAGEMENT_AID, |card| {
        card.write_management_config(enabled_mask)
    })
}
