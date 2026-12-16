//! USB HID transport for CTAPHID/CTAP2 communication.

use rand::RngExt;
use std::time::Duration;

use crate::error::PFError;

/// Size of a single USB HID report in bytes (CTAP2 §11.2 mandates 64-byte reports).
const HID_REPORT_SIZE: usize = 64;

/// FIDO Alliance HID Usage Page identifier.
const HID_USAGE_PAGE_FIDO: u16 = 0xF1D0;

/// Broadcast Channel ID used for the initial CTAPHID_INIT handshake.
const CTAPHID_CID_BROADCAST: u32 = 0xFFFFFFFF;

/// CTAPHID INIT command byte (0x86).
const CTAPHID_INIT: u8 = 0x86;

/// CTAPHID CBOR command byte (0x90).
pub const CTAPHID_CBOR: u8 = 0x90;

/// CTAPHID ERROR response byte (0xBF).
const CTAPHID_ERROR: u8 = 0xBF;

/// CTAPHID KEEPALIVE status byte (0xBB).
const CTAPHID_KEEPALIVE: u8 = 0xBB;

/// Default timeout in milliseconds for draining stale HID packets.
const HID_READ_TIMEOUT_MS: i32 = 10;

/// Timeout in milliseconds for reading the CTAPHID_INIT response during channel negotiation.
const HID_INIT_READ_TIMEOUT_MS: i32 = 100;

/// Timeout in milliseconds for reading a single HID response packet (excluding keepalives).
const HID_RESP_READ_TIMEOUT_MS: i32 = 2000;

/// Timeout in milliseconds for reading CTAPHID continuation packets.
const HID_CONT_READ_TIMEOUT_MS: i32 = 500;

/// USB HID transport for CTAP2/FIDO2 communication.
#[derive(Debug)]
pub struct HidTransport {
    device: hidapi::HidDevice,
    cid: u32,
    pub vid: u16,
    pub pid: u16,
    pub product_name: String,
    /// USB iManufacturer string, derived by RS-Key from the effective VID and therefore display-only.
    pub manufacturer: Option<String>,
    /// USB bcdDevice from the device descriptor; RS-Key stores its real build id here.
    pub release_number: u16,
}

impl HidTransport {
    /// Open the active FIDO HID device and negotiate a Channel ID.
    pub fn open() -> Result<Self, PFError> {
        let expected_serial = super::pcsc::active_device_serial();
        Self::open_for_serial(expected_serial.as_deref())
    }

    pub(super) fn open_for_serial(expected_serial: Option<&str>) -> Result<Self, PFError> {
        log::info!("Attempting to open HID transport for FIDO device...");
        let transports = Self::open_all()?;
        for transport in transports {
            let Some(expected_serial) = expected_serial else {
                return Ok(transport);
            };
            let actual_serial = crate::hal::fido::read_rskey_management_info(&transport)
                .ok()
                .and_then(|identity| identity.serial);
            if actual_serial.as_deref() == Some(expected_serial) {
                return Ok(transport);
            }
            log::debug!(
                "Skipping FIDO interface with serial {:?}; active key serial is {}",
                actual_serial,
                expected_serial
            );
        }
        if let Some(serial) = expected_serial {
            return Err(PFError::Device(format!(
                "The selected FIDO key (serial {serial}) is not available"
            )));
        }
        Err(PFError::Device(
            "Could not establish a FIDO HID connection".to_string(),
        ))
    }

    /// Open every enumerated FIDO HID interface in stable path order.
    pub fn open_all() -> Result<Vec<Self>, PFError> {
        #[cfg(target_os = "macos")]
        {
            super::hid_worker::run(Self::open_all_inner)
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self::open_all_inner()
        }
    }

    fn open_all_inner() -> Result<Vec<Self>, PFError> {
        let api = hidapi::HidApi::new().map_err(|e| {
            log::error!("Failed to initialize HidApi: {}", e);
            PFError::Device(format!("Failed to initialize HidApi: {}", e))
        })?;

        let mut infos: Vec<_> = api
            .device_list()
            .filter(|info| info.usage_page() == HID_USAGE_PAGE_FIDO)
            .collect();
        infos.sort_by_key(|info| info.path().to_string_lossy().into_owned());
        if infos.is_empty() {
            log::warn!("No FIDO device found with Usage Page 0xF1D0.");
            return Err(PFError::NoDevice);
        }

        let mut transports = Vec::with_capacity(infos.len());
        let mut last_error = None;
        for info in infos {
            match Self::open_info(&api, info) {
                Ok(transport) => transports.push(transport),
                Err(error) => last_error = Some(error.to_string()),
            }
        }

        if transports.is_empty() {
            Err(PFError::Device(last_error.unwrap_or_else(|| {
                "Could not establish a FIDO HID connection".to_string()
            })))
        } else {
            Ok(transports)
        }
    }

    fn open_info(api: &hidapi::HidApi, info: &hidapi::DeviceInfo) -> Result<Self, PFError> {
        let device = info
            .open_device(api)
            .map_err(|e| PFError::Device(format!("Failed to open HID device: {e}")))?;
        let cid = Self::init_channel(&device)
            .map_err(|e| PFError::Device(format!("Failed to negotiate Channel ID: {e}")))?;
        Ok(Self {
            device,
            cid,
            vid: info.vendor_id(),
            pid: info.product_id(),
            product_name: info
                .product_string()
                .unwrap_or("Unknown FIDO Device")
                .to_string(),
            manufacturer: info.manufacturer_string().map(|s| s.to_string()),
            release_number: info.release_number(),
        })
    }

    /// Cheap, non-intrusive presence fingerprint of the attached FIDO HID device.
    pub fn fingerprint() -> Option<String> {
        #[cfg(target_os = "macos")]
        {
            super::hid_worker::run(|| Ok(Self::fingerprint_inner())).unwrap_or_else(|error| {
                log::debug!("HID presence unavailable: {error}");
                None
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self::fingerprint_inner()
        }
    }

    fn fingerprint_inner() -> Option<String> {
        let api = hidapi::HidApi::new().ok()?;
        let mut devices: Vec<String> = api
            .device_list()
            .filter(|info| info.usage_page() == HID_USAGE_PAGE_FIDO)
            .map(|info| {
                format!(
                    "{:04x}:{:04x}:{}:{}",
                    info.vendor_id(),
                    info.product_id(),
                    info.serial_number().unwrap_or(""),
                    info.path().to_string_lossy()
                )
            })
            .collect();
        if devices.is_empty() {
            return None;
        }
        devices.sort();
        Some(devices.join("\n"))
    }

    /// Negotiate a CTAPHID Channel ID via CTAPHID_INIT.
    fn init_channel(device: &hidapi::HidDevice) -> Result<u32, PFError> {
        log::debug!("Initializing CTAPHID channel...");

        let mut stale_packet_buffer = [0u8; HID_REPORT_SIZE];
        while let Ok(n) = device.read_timeout(&mut stale_packet_buffer[..], HID_READ_TIMEOUT_MS) {
            if n == 0 {
                break;
            }
            log::trace!(
                "Drained stale HID packet: {:02X?}",
                &stale_packet_buffer[0..16]
            );
        }

        let mut nonce = [0u8; 8];
        rand::rng().fill(&mut nonce);

        // Construct Init Packet: [CID(4) | CMD(1) | LEN(2) | NONCE(8)]
        let mut report = [0u8; HID_REPORT_SIZE + 1]; // +1 for Report ID (always 0)
        report[1..5].copy_from_slice(&CTAPHID_CID_BROADCAST.to_be_bytes());
        report[5] = CTAPHID_INIT;
        report[6] = 0; // Len MSB
        report[7] = 8; // Len LSB
        report[8..16].copy_from_slice(&nonce);

        log::trace!("Sending CTAPHID_INIT broadcast with nonce: {:02X?}", nonce);
        device.write(&report[..]).map_err(|e| {
            log::error!("Failed to write INIT packet: {}", e);
            PFError::Io(format!("Failed to write INIT packet: {}", e))
        })?;

        // Read Response until we find our nonce
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            let mut init_buf = [0u8; HID_REPORT_SIZE];
            if device
                .read_timeout(&mut init_buf[..], HID_INIT_READ_TIMEOUT_MS)
                .is_ok()
            {
                // Check if response matches our broadcast and nonce
                if init_buf[0..4] == CTAPHID_CID_BROADCAST.to_be_bytes()
                    && init_buf[4] == CTAPHID_INIT
                    && init_buf[7..15] == nonce
                {
                    // New CID is at bytes 16..20
                    let new_cid = u32::from_be_bytes([
                        init_buf[15],
                        init_buf[16],
                        init_buf[17],
                        init_buf[18],
                    ]);
                    log::debug!("Channel negotiation successful. New CID: 0x{:08X}", new_cid);
                    return Ok(new_cid);
                } else {
                    log::trace!(
                        "Received ignoreable HID packet during CID negotiation: {:02X?}",
                        &init_buf[0..16]
                    );
                }
            }
        }
        log::error!("Timeout waiting for CTAPHID_INIT response.");
        Err(PFError::Device(
            "Timeout waiting for FIDO Init response".into(),
        ))
    }

    /// Exchange HID frames with a caller-chosen deadline for touch-gated commands.
    pub fn send_raw_with_timeout(
        &self,
        cmd: u8,
        payload: &[u8],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, PFError> {
        self.write_cbor_request(cmd, payload)?;
        self.read_hid_response(cmd, timeout_ms)
    }

    fn write_cbor_request(&self, cmd: u8, payload: &[u8]) -> Result<(), PFError> {
        log::debug!(
            "Sending CBOR Command: 0x{:02X}, Payload Size: {} bytes",
            cmd,
            payload.len()
        );

        let total_len = payload.len();
        let mut sent = 0;
        let mut sequence = 0u8;

        // 1. Init Packet
        let mut report = [0u8; HID_REPORT_SIZE + 1];
        report[1..5].copy_from_slice(&self.cid.to_be_bytes());
        report[5] = cmd;
        report[6] = (total_len >> 8) as u8;
        report[7] = (total_len & 0xFF) as u8;

        let to_copy = std::cmp::min(total_len, HID_REPORT_SIZE - 7);
        report[8..8 + to_copy].copy_from_slice(&payload[0..to_copy]);
        sent += to_copy;

        // log::trace!("Writing Init Packet (Sent: {}/{})", sent, total_len);
        if let Err(e) = self.device.write(&report[..]) {
            log::error!("Failed to write initial HID packet: {}", e);
            return Err(PFError::Io(format!(
                "Failed to write initial HID packet: {}",
                e,
            )));
        } else {
            log::trace!("Successfully sent initial HID packet");
        }

        // 2. Continuation Packets
        while sent < total_len {
            let mut report = [0u8; HID_REPORT_SIZE + 1];
            report[1..5].copy_from_slice(&self.cid.to_be_bytes());
            report[5] = 0x7F & sequence; // SEQ
            sequence += 1;

            let to_copy = std::cmp::min(total_len - sent, HID_REPORT_SIZE - 5);
            report[6..6 + to_copy].copy_from_slice(&payload[sent..sent + to_copy]);
            sent += to_copy;

            // log::trace!("Writing Cont Packet Seq {} (Sent: {}/{})", sequence - 1, sent, total_len);
            if let Err(e) = self.device.write(&report[..]) {
                log::error!(
                    "Failed to write continuation HID packet (Seq {}): {}",
                    sequence - 1,
                    e
                );
                return Err(PFError::Io(format!(
                    "Failed to write continuation HID packet: {}",
                    e,
                )));
            } else {
                log::trace!(
                    "Successfully sent continuation HID packet (Seq {})",
                    sequence - 1
                );
            }
        }

        Ok(())
    }

    /// Read and reassemble a CTAPHID response from the device.
    fn read_hid_response(&self, cmd: u8, timeout_ms: i32) -> Result<Vec<u8>, PFError> {
        log::debug!("Waiting for response...");

        let mut packet_buf = [0u8; HID_REPORT_SIZE];
        let mut response_data = Vec::new();
        let expected_len: usize;
        let mut read_len = 0;
        let mut last_seq = 0;

        let deadline_start = std::time::Instant::now();
        let timeout_duration = std::time::Duration::from_millis(timeout_ms as u64);

        // 1. Read First Packet (Keepalive Loop)
        loop {
            if deadline_start.elapsed() > timeout_duration {
                log::error!("Timeout waiting for device response (Keepalive limit exceeded)");
                return Err(PFError::Device(
                    "Timeout waiting for device response (Keepalive limit exceeded)".into(),
                ));
            }

            if let Err(e) = self
                .device
                .read_timeout(&mut packet_buf[..], HID_RESP_READ_TIMEOUT_MS)
            {
                log::error!("Timeout reading response packet: {}", e);
                return Err(PFError::Io(format!(
                    "Timeout reading response packet: {}",
                    e
                )));
            }

            // Check CID mismatch
            if u32::from_be_bytes([packet_buf[0], packet_buf[1], packet_buf[2], packet_buf[3]])
                != self.cid
            {
                log::warn!("Received packet from different CID, ignoring...");
                continue;
            }

            // Check for KEEPALIVE (0xBB)
            if packet_buf[4] == CTAPHID_KEEPALIVE {
                let keepalive_status = packet_buf[5];
                log::debug!(
                    "Device sent KEEPALIVE (Status: 0x{:02X}), waiting...",
                    keepalive_status
                );
                continue;
            }

            // If we are here, it's a real response
            break;
        }

        if packet_buf[4] == CTAPHID_ERROR {
            log::error!("Device returned CTAP Error code: 0x{:02X}", packet_buf[5]);
            return Err(PFError::Device(format!(
                "Device returned CTAP Error: 0x{:02X}",
                packet_buf[5],
            )));
        } else {
            log::trace!("Packet received is not a CTAP Error");
        }

        if packet_buf[4] == cmd {
            expected_len = u16::from_be_bytes([packet_buf[5], packet_buf[6]]) as usize;
            let in_pkt = std::cmp::min(expected_len, HID_REPORT_SIZE - 7);
            response_data.extend_from_slice(&packet_buf[7..7 + in_pkt]);
            read_len += in_pkt;
            // log::trace!("Received Init Response. Expecting {} bytes total.", expected_len);
        } else {
            log::error!(
                "Unexpected command response: 0x{:02X} (Expected 0x{:02X})",
                packet_buf[4],
                cmd
            );
            return Err(PFError::Device(format!(
                "Unexpected command response: 0x{:02X} (Expected 0x{:02X})",
                packet_buf[4], cmd
            )));
        }

        // 2. Read Continuation Packets
        while read_len < expected_len {
            if let Err(e) = self
                .device
                .read_timeout(&mut packet_buf[..], HID_CONT_READ_TIMEOUT_MS)
            {
                log::error!("Timeout reading continuation packet: {}", e);
                return Err(PFError::Io(format!(
                    "Timeout reading continuation packet: {}",
                    e
                )));
            }

            if u32::from_be_bytes([packet_buf[0], packet_buf[1], packet_buf[2], packet_buf[3]])
                != self.cid
            {
                continue; // Ignore packets from other channels
            }

            let seq = packet_buf[4];
            if seq != last_seq {
                log::error!(
                    "Sequence mismatch in response. Expected {}, got {}",
                    last_seq,
                    seq
                );
                return Err(PFError::Device("Sequence mismatch".into()));
            }
            last_seq += 1;

            let in_pkt = std::cmp::min(expected_len - read_len, HID_REPORT_SIZE - 5);
            response_data.extend_from_slice(&packet_buf[5..5 + in_pkt]);
            read_len += in_pkt;
        }

        Ok(response_data)
    }
}
