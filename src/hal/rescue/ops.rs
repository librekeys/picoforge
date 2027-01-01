// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
// SPDX-FileCopyrightText: 2026 Fabrice Bellamy
// SPDX-FileCopyrightText: 2026 Vaishakh S Nair
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Rescue applet operations for device details, configuration, LEDs, and reboot.

use crate::error::PFError;
use crate::hal::transport::pcsc::PcscTransport;
use crate::hal::{rescue::constants::*, types::*};
use byteorder::{BigEndian, ReadBytesExt, WriteBytesExt};

use std::io::Cursor;

/// APDU-level rescue operations implemented on the PC/SC transport.
pub trait RescueOperations {
    /// Read full device status (info, config, security flags) via the Rescue applet.
    fn read_device_details(&self) -> Result<FullDeviceStatus, PFError>;
    /// Write PHY configuration (VID/PID, LED, curves, etc.) via the Rescue applet.
    fn write_config(&self, config: AppConfigInput) -> Result<String, PFError>;
    /// Reboot the device — either normally or into BOOTSEL (firmware-update) mode.
    fn reboot_device(&self, to_bootsel: bool) -> Result<String, PFError>;
    /// Read LED status configuration from the vendor LED applet (RS-Key only).
    fn read_led_config(&self) -> Result<LedStatusConfig, PFError>;
    /// Write a single LED status (color + brightness) via the LED applet (RS-Key only).
    fn write_led_status(
        &self,
        status: u8,
        color: u8,
        brightness: u8,
        steady: bool,
    ) -> Result<String, PFError>;
    /// Read USB interface configuration from the Management applet (RS-Key only).
    fn read_management_config(&self) -> Result<ManagementAppConfig, PFError>;
    /// Write USB interface enable mask to the Management applet (RS-Key only).
    fn write_management_config(&self, enabled_mask: u16) -> Result<String, PFError>;
}

impl PcscTransport<'_> {
    fn firmware_report(
        &self,
        phy: &[u8],
    ) -> Result<super::super::rskey_version::FirmwareReport, PFError> {
        use crate::hal::rskey_version::{FirmwareReport, READ_VERSION};
        if self.firmware_type != FirmwareType::RSKey {
            return Err(PFError::Device("Reported version requires RS-Key".into()));
        }
        let mut buf = [0; 258];
        let response = self.transmit(
            &[
                APDU_CLA_PROPRIETARY,
                RescueInstruction::Read as u8,
                READ_VERSION,
                0,
                0,
            ],
            &mut buf,
        )?;
        let data = response
            .strip_suffix(&SW_SUCCESS)
            .ok_or_else(|| PFError::Device("RS-Key firmware diagnostic unavailable".into()))?;
        FirmwareReport::parse(data, phy)
    }
}

impl RescueOperations for PcscTransport<'_> {
    /// Reads comprehensive device details including identity, flash usage, secure boot status, and PHY configuration.
    fn read_device_details(&self) -> Result<FullDeviceStatus, PFError> {
        log::info!("Reading full device details");
        let select_resp = &self.select_resp;
        let fw_type = &self.firmware_type;

        log::info!("Select Response: {:?}", select_resp);

        // FIX: Relax the length check.
        // Minimum valid response is 4 bytes data + 2 bytes SW = 6 bytes.
        if select_resp.len() < 6 {
            log::error!("Invalid select response length: {}", select_resp.len());
            return Err(PFError::Device("Invalid select response".into()));
        }

        let version_major = select_resp[2];
        let version_minor = select_resp[3];

        let serial_str = self.serial.clone();

        log::info!("Device Version: {}.{}", version_major, version_minor);
        log::info!("Device Serial: {}", serial_str);

        // 2. Read Flash Info
        let mut rx_buf = [0; 256];
        let flash_response = self.transmit(
            &[
                APDU_CLA_PROPRIETARY,
                RescueInstruction::Read as u8,
                ReadParam::FlashInfo as u8,
                P2_UNUSED,
                0x00, // Le
            ],
            &mut rx_buf,
        )?;

        if !flash_response.ends_with(&SW_SUCCESS) {
            return Err(PFError::Device("Failed to read flash".into()));
        }

        // FlashInfo layout: free, used, total(=KV partition), nfiles, chip_size.
        let mut cursor = Cursor::new(&flash_response[..flash_response.len() - 2]);
        let _free = cursor.read_u32::<BigEndian>().unwrap_or(0);
        let used = cursor.read_u32::<BigEndian>().unwrap_or(0);
        let total = cursor.read_u32::<BigEndian>().unwrap_or(0);
        let nfiles = cursor.read_u32::<BigEndian>().unwrap_or(0);
        let chip_size = cursor.read_u32::<BigEndian>().unwrap_or(0);

        // --- Read Secure Boot Status ---
        let secure_response = self.transmit(
            &[
                APDU_CLA_PROPRIETARY,
                RescueInstruction::Read as u8,
                ReadParam::SecureBootStatus as u8,
                u8::from(*fw_type == FirmwareType::RSKey),
                0x00,
            ],
            &mut rx_buf,
        )?;

        let boot_known = secure_response.ends_with(&[0x90, 0]) && secure_response.len() >= 4;
        let extended = boot_known && secure_response.len() == 8 && *fw_type == FirmwareType::RSKey;
        let hardening = (extended && secure_response[5] <= 1).then(|| secure_response[5] == 1);
        let page_locks = (extended && secure_response[3..5].iter().all(|b| *b <= 1))
            .then(|| [secure_response[3] == 1, secure_response[4] == 1]);
        let (sb_enabled, sb_locked) = if boot_known {
            (secure_response[0] != 0, secure_response[1] != 0)
        } else {
            (false, false)
        }; // --- Read PHY Config ---
        let phy_response = self.transmit(
            &[
                APDU_CLA_PROPRIETARY,
                RescueInstruction::Read as u8,
                ReadParam::PhyConfig as u8,
                0x01,
                0x00,
            ],
            &mut rx_buf,
        )?;

        if !phy_response.ends_with(&[0x90, 0x00]) {
            return Err(PFError::Device("Failed to read config".into()));
        }

        // Parse TLV
        let usb = crate::hal::transport::usb::UsbDeviceInfo::read_pcsc(self.card);
        let mut config = AppConfig {
            vid: usb.vid.map(|vid| format!("{vid:04X}")).unwrap_or_default(),
            pid: usb.pid.map(|pid| format!("{pid:04X}")).unwrap_or_default(),
            product_name: usb.product_name,
            manufacturer_name: usb.manufacturer.clone().unwrap_or_default(),
            ..Default::default()
        };
        let data = &phy_response[..phy_response.len() - 2];
        if *fw_type == FirmwareType::RSKey {
            config.firmware_report = self.firmware_report(data).ok();
        }
        let mut offset = 0;
        while offset < data.len() {
            if offset + 2 > data.len() {
                break;
            }
            let tag_byte = data[offset];
            let field_len = data[offset + 1] as usize;
            offset += 2;
            if offset + field_len > data.len() {
                break;
            }
            let field_data = &data[offset..offset + field_len];

            if let Some(tag) = PhyTag::from_u8(tag_byte) {
                match tag {
                    PhyTag::VidPid => {
                        if field_data.len() == 4 {
                            let vid = u16::from_be_bytes([field_data[0], field_data[1]]);
                            let pid = u16::from_be_bytes([field_data[2], field_data[3]]);
                            config.vid = format!("{:04X}", vid);
                            config.pid = format!("{:04X}", pid);
                        }
                    }
                    PhyTag::LedGpio => {
                        if !field_data.is_empty() {
                            config.led_gpio = Some(field_data[0]);
                        }
                    }
                    PhyTag::LedBrightness => {
                        if !field_data.is_empty() {
                            config.led_brightness = Some(field_data[0]);
                        }
                    }
                    PhyTag::PresenceTimeout => {
                        if !field_data.is_empty() {
                            config.touch_timeout = Some(field_data[0]);
                        }
                    }
                    PhyTag::UsbProduct => {
                        let product_str = std::str::from_utf8(field_data)
                            .unwrap_or("")
                            .trim_matches(char::from(0));
                        config.product_name = product_str.to_string();
                    }
                    PhyTag::UsbManufacturer => {
                        let mfr = std::str::from_utf8(field_data)
                            .unwrap_or("")
                            .trim_matches(char::from(0));
                        config.manufacturer_name = mfr.to_string();
                    }
                    PhyTag::Opts => {
                        if field_data.len() >= 2 {
                            let options_raw = u16::from_be_bytes([field_data[0], field_data[1]]);
                            let opts = RescueOptions::from_bits_truncate(options_raw);

                            config.led_dimmable = opts.contains(RescueOptions::LED_DIMMABLE);
                            config.power_cycle_on_reset =
                                !opts.contains(RescueOptions::DISABLE_POWER_RESET);
                            config.led_steady = opts.contains(RescueOptions::LED_STEADY);
                        }
                    }
                    PhyTag::Curves => {
                        if field_data.len() == 4 {
                            let raw_curves_value = u32::from_be_bytes([
                                field_data[0],
                                field_data[1],
                                field_data[2],
                                field_data[3],
                            ]);
                            config.raw_curves_mask = Some(raw_curves_value);
                            let curves = RescueCurves::from_bits_truncate(raw_curves_value);
                            config.enable_secp256k1 = curves.contains(RescueCurves::SECP256K1);
                        }
                    }
                    PhyTag::LedDriver => {
                        if !field_data.is_empty() {
                            config.led_driver = Some(field_data[0]);
                            if *fw_type != FirmwareType::RSKey {
                                config.led_order = field_data.get(1).copied();
                            }
                        }
                    }
                    PhyTag::LedOrder => {
                        if !field_data.is_empty() {
                            config.led_order = Some(field_data[0]);
                        }
                    }
                    PhyTag::LedNum => {
                        if !field_data.is_empty() {
                            config.led_num = Some(field_data[0]);
                        }
                    }
                    PhyTag::EnabledUsbItf => {
                        if !field_data.is_empty() {
                            config.enabled_usb_itf = Some(field_data[0]);
                        }
                    }
                }
            }
            offset += field_len;
        }

        log::info!(
            "Successfully read device details - Serial: {}, Firmware: {}.{}",
            serial_str,
            version_major,
            version_minor
        );

        Ok(FullDeviceStatus {
            info: DeviceInfo {
                serial: serial_str,
                flash_used: Some(used / 1024),
                flash_total: Some(total / 1024),
                firmware_version: config
                    .firmware_report
                    .map(|report| crate::hal::rskey_version::display(report.active))
                    .unwrap_or_else(|| format!("{}.{}", version_major, version_minor)),
                bcd_device: config
                    .firmware_report
                    .map(|report| report.bcd_device)
                    .or(usb.release_number),
                manufacturer: usb.manufacturer,
                flash_files: Some(nfiles),
                // 0 = an older firmware that doesn't report the chip size.
                flash_chip_size: (chip_size > 0).then_some(chip_size),
            },
            config,
            secure_boot: sb_enabled,
            secure_lock: sb_locked,
            chip_id: (*fw_type == FirmwareType::RSKey && select_resp.len() == 14).then(|| {
                u64::from_le_bytes(select_resp[4..12].try_into().expect("Rescue chip ID"))
            }),
            hardening,
            page_locks,
            boot_known,
            method: DeviceMethod::Rescue,
            firmware_type: fw_type.clone(),
        })
    }

    /// Writes PHY configuration to the device via the Rescue Applet's WRITE command.
    fn write_config(&self, config: AppConfigInput) -> Result<String, PFError> {
        log::info!("Writing configuration to device");
        log::debug!("Config input: {:?}", config);

        // 1. Construct TLV Blob
        let mut tlv = Vec::new();

        // VID:PID (Tag 0x00)
        if let (Some(vid_str), Some(pid_str)) = (&config.vid, &config.pid) {
            let vid =
                u16::from_str_radix(vid_str, 16).map_err(|_| PFError::Io("Invalid VID".into()))?;
            let pid =
                u16::from_str_radix(pid_str, 16).map_err(|_| PFError::Io("Invalid PID".into()))?;

            tlv.push(PhyTag::VidPid as u8);
            tlv.push(0x04);
            tlv.write_u16::<BigEndian>(vid).unwrap();
            tlv.write_u16::<BigEndian>(pid).unwrap();
        }

        // LED GPIO (Tag 0x04)
        if let Some(val) = config.led_gpio {
            tlv.push(PhyTag::LedGpio as u8);
            tlv.push(0x01);
            tlv.push(val);
        }

        // LED Brightness (Tag 0x05)
        if let Some(val) = config.led_brightness {
            tlv.push(PhyTag::LedBrightness as u8);
            tlv.push(0x01);
            tlv.push(val);
        }

        // Touch Timeout (Tag 0x08)
        if let Some(val) = config.touch_timeout {
            tlv.push(PhyTag::PresenceTimeout as u8);
            tlv.push(0x01);
            tlv.push(val);
        }

        // Options
        if let (Some(dim), Some(cycle), Some(steady)) = (
            config.led_dimmable,
            config.power_cycle_on_reset,
            config.led_steady,
        ) {
            let mut opts = RescueOptions::empty();
            if dim {
                opts.insert(RescueOptions::LED_DIMMABLE);
            }
            if !cycle {
                opts.insert(RescueOptions::DISABLE_POWER_RESET);
            }
            if steady {
                opts.insert(RescueOptions::LED_STEADY);
            }

            tlv.push(PhyTag::Opts as u8);
            tlv.push(0x02);
            tlv.write_u16::<BigEndian>(opts.bits()).unwrap();
        }

        // Curves
        if config.enable_secp256k1.is_some() || config.raw_curves_mask.is_some() {
            let mut mask = config.raw_curves_mask.unwrap_or(0);
            if let Some(enabled) = config.enable_secp256k1 {
                if enabled {
                    mask |= RescueCurves::SECP256K1.bits();
                } else {
                    mask &= !RescueCurves::SECP256K1.bits();
                }
            }
            tlv.push(PhyTag::Curves as u8);
            tlv.push(0x04);
            tlv.write_u32::<BigEndian>(mask).unwrap();
        }

        // LED Driver (Tag 0x0C)
        if let Some(val) = config.led_driver {
            tlv.push(PhyTag::LedDriver as u8);
            tlv.push(0x01);
            tlv.push(val);
        }

        // Product Name (Tag 0x09)
        if let Some(name) = config.product_name.filter(|n| !n.is_empty()) {
            let name_bytes = name.as_bytes();
            let len = name_bytes.len() + 1;
            if len > 32 {
                return Err(PFError::Io("Product name too long".into()));
            }

            tlv.push(PhyTag::UsbProduct as u8);
            tlv.push(len as u8);
            tlv.extend_from_slice(name_bytes);
            tlv.push(0x00);
        }

        // Manufacturer Name (Tag 0x0F)
        if let Some(mfr) = config.manufacturer_name.filter(|n| !n.is_empty()) {
            let mfr_bytes = mfr.as_bytes();
            let len = mfr_bytes.len() + 1;
            if len > 32 {
                return Err(PFError::Io("Manufacturer name too long".into()));
            }
            tlv.push(PhyTag::UsbManufacturer as u8);
            tlv.push(len as u8);
            tlv.extend_from_slice(mfr_bytes);
            tlv.push(0x00);
        }

        // LED Order (Tag 0x0D) — RS-Key extension, silently preserved
        if let Some(val) = config.led_order {
            tlv.push(PhyTag::LedOrder as u8);
            tlv.push(0x01);
            tlv.push(val);
        }

        // Enabled USB Interfaces (Tag 0x0B)
        if let Some(val) = config.enabled_usb_itf {
            tlv.push(PhyTag::EnabledUsbItf as u8);
            tlv.push(0x01);
            // SAFETY: Never write a mask without CCID, otherwise Rescue applet is unreachable.
            tlv.push(val | UsbInterfaces::CCID.bits());
        }

        // LED count (Tag 0x0E) — RS-Key extension. The rescue WRITE 0x1C merges
        // (RS-Key bcd 0x083A+), so an omitted tag is preserved; emit it anyway to
        // faithfully round-trip the value the device reported.
        if let Some(val) = config.led_num {
            tlv.push(PhyTag::LedNum as u8);
            tlv.push(0x01);
            tlv.push(val);
        }

        if let Some(version) = config.reported_version {
            self.firmware_report(&[])?;
            version.append(&mut tlv);
        }
        // 2. Connect and Send
        if tlv.is_empty() {
            log::warn!("No configuration changes to apply");
            return Ok("No changes to apply".into());
        }

        if self.firmware_type != FirmwareType::RSKey {
            let mut response = [0; 256];
            let raw = self.transmit(
                &[
                    APDU_CLA_PROPRIETARY,
                    RescueInstruction::Read as u8,
                    ReadParam::PhyConfig as u8,
                    1,
                    0,
                ],
                &mut response,
            )?;
            let current = raw
                .strip_suffix(&SW_SUCCESS)
                .ok_or_else(|| PFError::Device("Could not read current PHY settings".into()))?;
            tlv = super::phy::sdk_config(current, &tlv)?;
        }
        let length = u8::try_from(tlv.len())
            .map_err(|_| PFError::Io("PHY configuration too large".into()))?;

        // APDU: 80 1C 01 00 [Lc] [Data]
        let mut apdu = vec![
            APDU_CLA_PROPRIETARY,
            RescueInstruction::Write as u8,
            WriteParam::PhyConfig as u8,
            P2_UNUSED,
            length,
        ];
        apdu.extend_from_slice(&tlv);

        let mut rx_buf = [0; 256];
        let rx = self.transmit(&apdu, &mut rx_buf)?;

        if rx.ends_with(&[0x90, 0x00]) {
            if let Some(version) = config.reported_version {
                let mut buf = [0; 258];
                let reply = self.transmit(
                    &[
                        APDU_CLA_PROPRIETARY,
                        RescueInstruction::Read as u8,
                        ReadParam::PhyConfig as u8,
                        0,
                        0,
                    ],
                    &mut buf,
                )?;
                version.verify(reply.strip_suffix(&SW_SUCCESS).ok_or_else(|| {
                    PFError::Device("Could not verify the saved RS-Key version".into())
                })?)?;
            }
            log::info!("Configuration applied successfully");
            Ok("Configuration Applied Successfully".into())
        } else {
            log::error!("Configuration write failed: {:02X?}", rx);
            Err(PFError::Device(format!("Write failed: {:02X?}", rx)))
        }
    }

    /// Reboots the device, optionally entering BOOTSEL (mass storage) mode for firmware updates.
    fn reboot_device(&self, to_bootsel: bool) -> Result<String, PFError> {
        let param = if to_bootsel {
            RebootParam::Bootsel
        } else {
            RebootParam::Normal
        };

        let apdu = [
            APDU_CLA_PROPRIETARY,
            RescueInstruction::Reboot as u8,
            param as u8,
            P2_UNUSED,
            0x00,
        ];

        let mut rx_buf = [0; 256];
        let rx = self.transmit(&apdu, &mut rx_buf)?;

        if rx.ends_with(&SW_SUCCESS) {
            Ok("Reboot command sent".into())
        } else {
            Err(PFError::Device(format!("Reboot failed: {:02X?}", rx)))
        }
    }

    // --- Vendor/LED Applet (RS-Key) ---

    /// Reads the customized LED status configurations from the Vendor/LED applet.
    fn read_led_config(&self) -> Result<LedStatusConfig, PFError> {
        log::info!("Reading LED status config from Vendor/LED applet");

        let apdu = [
            APDU_CLA_ISO,
            VendorLedInstruction::GetLed as u8,
            0x00,
            0x00,
            0x00,
        ];
        let mut rx_buf = [0; 256];
        let rx = self.transmit(&apdu, &mut rx_buf)?;

        if !rx.ends_with(&SW_SUCCESS) {
            return Err(PFError::Device("Failed to read LED config".into()));
        }

        // The applet returns the raw `EF_LED_CONF` block (17 bytes on current
        // firmware); `parse_led_block` reads colour/brightness at the right
        // stride instead of assuming the legacy 9-byte layout.
        let data = &rx[..rx.len() - 2];
        let (steady, statuses) = crate::hal::common::parse_led_block(data)
            .ok_or_else(|| PFError::Device("LED config response too short".into()))?;

        log::info!("LED config: steady={}, statuses={:?}", steady, statuses);
        Ok(LedStatusConfig { steady, statuses })
    }

    /// Applies an individual LED status update to the Vendor/LED applet.
    fn write_led_status(
        &self,
        status: u8,
        color: u8,
        brightness: u8,
        steady: bool,
    ) -> Result<String, PFError> {
        log::info!(
            "Setting LED: status={}, color={}, brightness={}, steady={}",
            status,
            color,
            brightness,
            steady
        );
        // Assuming transport is already connected to LED applet via open_with_aid

        let steady_bit: u8 = if steady { 0x08 } else { 0x00 };
        let p2 = (color & 0x07) | steady_bit | ((status & 0x03) << 4);

        let apdu = [
            APDU_CLA_ISO,
            VendorLedInstruction::SetLed as u8,
            brightness,
            p2,
        ];
        let mut rx_buf = [0; 256];
        let rx = self.transmit(&apdu, &mut rx_buf)?;

        if rx.ends_with(&SW_SUCCESS) {
            Ok("LED status updated".into())
        } else {
            Err(PFError::Device(format!("SET LED failed: {:02X?}", rx)))
        }
    }

    // --- Management Applet (RS-Key) ---

    /// Retrieves the device management configuration mapping from the Management applet.
    fn read_management_config(&self) -> Result<ManagementAppConfig, PFError> {
        log::info!("Reading management config from Management applet");

        let apdu = [
            APDU_CLA_ISO,
            ManagementInstruction::ReadConfig as u8,
            0x00,
            0x00,
            0x00,
        ];
        let mut rx_buf = [0; 256];
        let rx = self.transmit(&apdu, &mut rx_buf)?;

        if !rx.ends_with(&SW_SUCCESS) {
            return Err(PFError::Device("Failed to read management config".into()));
        }

        let data = &rx[..rx.len() - 2];
        if data.is_empty() {
            return Err(PFError::Device("Empty management config response".into()));
        }

        let overall_len = data[0] as usize;
        let tlv_data = if data.len() > 1 + overall_len {
            &data[1..1 + overall_len]
        } else {
            &data[1..]
        };

        let mut config = ManagementAppConfig::default();
        let mut enabled_seen = false;
        let mut offset = 0;
        while offset < tlv_data.len() {
            if offset + 2 > tlv_data.len() {
                break;
            }
            let tag = tlv_data[offset];
            let field_len = tlv_data[offset + 1] as usize;
            offset += 2;
            if offset + field_len > tlv_data.len() {
                break;
            }
            let field_data = &tlv_data[offset..offset + field_len];
            match tag {
                MGMT_TAG_USB_SUPPORTED => {
                    if field_data.len() >= 2 {
                        config.usb_supported = u16::from_be_bytes([field_data[0], field_data[1]]);
                    }
                }
                MGMT_TAG_USB_ENABLED => {
                    if field_data.len() >= 2 {
                        config.usb_enabled = u16::from_be_bytes([field_data[0], field_data[1]]);
                        enabled_seen = true;
                    }
                }
                _ => {
                    log::trace!("Management TLV tag 0x{:02X} skipped", tag);
                }
            }
            offset += field_len;
        }
        // An absent USB_ENABLED tag means "all supported apps enabled" (firmware
        // enabled_from_conf), not "all disabled" — else every applet false-gates.
        if !enabled_seen {
            config.usb_enabled = config.usb_supported;
        }

        log::info!(
            "Management config: supported=0x{:04X}, enabled=0x{:04X}",
            config.usb_supported,
            config.usb_enabled
        );
        Ok(config)
    }

    /// Persists updated management endpoint configurations to the device.
    fn write_management_config(&self, enabled_mask: u16) -> Result<String, PFError> {
        log::info!("Writing management config: enabled=0x{:04X}", enabled_mask);

        let inner = [
            MGMT_TAG_USB_ENABLED,
            0x02,
            (enabled_mask >> 8) as u8,
            (enabled_mask & 0xFF) as u8,
        ];

        let mut apdu = vec![
            APDU_CLA_ISO,
            ManagementInstruction::WriteConfig as u8,
            0x00,
            0x00,
            (inner.len() + 1) as u8,
            inner.len() as u8,
        ];
        apdu.extend_from_slice(&inner);

        let mut rx_buf = [0; 256];
        let rx = self.transmit(&apdu, &mut rx_buf)?;

        if rx.ends_with(&SW_SUCCESS) {
            Ok("USB applications updated".into())
        } else {
            Err(PFError::Device(format!(
                "Management write failed: {:02X?}",
                rx
            )))
        }
    }
}
