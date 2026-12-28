// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
// SPDX-FileCopyrightText: 2026 Fabrice Bellamy
//
// SPDX-License-Identifier: AGPL-3.0-only

//! USB HID transport for CTAPHID/CTAP2 communication.

use rand::RngExt;
use std::time::Duration;

use super::ctap::{self, Progress};
use crate::error::PFError;
use crate::hal::types::{FirmwareType, KeyIdentity};

/// Size of a single USB HID report in bytes (CTAP2 §11.2 mandates 64-byte reports).
const HID_REPORT_SIZE: usize = 64;
const MAX_MESSAGE: usize = HID_REPORT_SIZE - 7 + 128 * (HID_REPORT_SIZE - 5);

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
const CTAPHID_CANCEL: u8 = 0x91;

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

fn collect_interfaces<T>(
    interfaces: impl Iterator<Item = Result<T, PFError>>,
) -> Result<Vec<T>, PFError> {
    let mut opened = Vec::new();
    let mut failure = PFError::NoDevice;
    for interface in interfaces {
        match interface {
            Ok(transport) => opened.push(transport),
            Err(error) if !matches!(failure, PFError::HidAccessDenied) => failure = error,
            Err(_) => {}
        }
    }
    if opened.is_empty() {
        Err(failure)
    } else {
        Ok(opened)
    }
}

fn windows_access_denied(error: &hidapi::HidError) -> bool {
    match error {
        hidapi::HidError::IoError { error } => error.raw_os_error() == Some(5),
        hidapi::HidError::HidApiError { message } => message.contains(": (0x00000005)"),
        _ => false,
    }
}

fn hid_error(error: hidapi::HidError, context: &str) -> PFError {
    if cfg!(windows) && windows_access_denied(&error) {
        PFError::HidAccessDenied
    } else {
        PFError::Io(format!("{context}: {error}"))
    }
}

impl HidTransport {
    /// Open the active FIDO HID device and negotiate a Channel ID.
    pub fn open() -> Result<Self, PFError> {
        Self::open_for_key(super::pcsc::active_device().as_ref()).map(|(hid, _)| hid)
    }

    pub(super) fn open_for_key(
        expected: Option<&KeyIdentity>,
    ) -> Result<(Self, FirmwareType), PFError> {
        if expected.is_some_and(|key| !key.firmware_type.supports_fido()) {
            return Err(PFError::NoDevice);
        }
        log::info!("Attempting to open HID transport for FIDO device...");
        let transports = Self::open_all()?;
        for transport in transports {
            match crate::hal::fido::verify_identity(&transport, expected) {
                Ok(firmware) => return Ok((transport, firmware)),
                Err(PFError::HidAccessDenied) => return Err(PFError::HidAccessDenied),
                Err(error) => log::debug!("Skipping FIDO interface: {error}"),
            }
        }
        Err(PFError::NoDevice)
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

        collect_interfaces(infos.into_iter().map(|info| Self::open_info(&api, info)))
    }

    fn open_info(api: &hidapi::HidApi, info: &hidapi::DeviceInfo) -> Result<Self, PFError> {
        let device = info.open_device(api).map_err(|e| {
            if cfg!(windows) && windows_access_denied(&e) {
                PFError::HidAccessDenied
            } else {
                PFError::Device(format!("Failed to open HID device: {e}"))
            }
        })?;
        let cid = Self::init_channel(&device).map_err(|e| match e {
            PFError::HidAccessDenied => e,
            _ => PFError::Device(format!("Failed to negotiate Channel ID: {e}")),
        })?;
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
        let drain_start = std::time::Instant::now();
        while drain_start.elapsed() < Duration::from_millis(100) {
            if device
                .read_timeout(&mut stale_packet_buffer, HID_READ_TIMEOUT_MS)
                .map_err(|e| hid_error(e, "Draining stale HID reports"))?
                == 0
            {
                break;
            }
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
            hid_error(e, "Failed to write INIT packet")
        })?;

        // Read Response until we find our nonce
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            let mut init_buf = [0u8; HID_REPORT_SIZE];
            let n = match device.read_timeout(&mut init_buf[..], HID_INIT_READ_TIMEOUT_MS) {
                Err(e) if cfg!(windows) && windows_access_denied(&e) => {
                    return Err(PFError::HidAccessDenied);
                }
                Err(_) | Ok(0) => continue,
                Ok(n) if n < 24 => continue,
                Ok(n) => n,
            };
            let length = usize::from(u16::from_be_bytes([init_buf[5], init_buf[6]]));
            if init_buf[0..4] == CTAPHID_CID_BROADCAST.to_be_bytes()
                && init_buf[4] == CTAPHID_INIT
                && (17..=n - 7).contains(&length)
                && init_buf[7..15] == nonce
            {
                let new_cid =
                    u32::from_be_bytes([init_buf[15], init_buf[16], init_buf[17], init_buf[18]]);
                if matches!(new_cid, 0 | CTAPHID_CID_BROADCAST) {
                    continue;
                }
                log::debug!("Channel negotiation successful. New CID: 0x{:08X}", new_cid);
                return Ok(new_cid);
            }
            log::trace!("Ignoring unrelated HID packet during CID negotiation");
        }
        log::error!("Timeout waiting for CTAPHID_INIT response.");
        Err(PFError::DeviceTimeout)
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
        if total_len > MAX_MESSAGE {
            return Err(PFError::Io(format!(
                "HID request exceeds {MAX_MESSAGE} bytes"
            )));
        }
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
            return Err(hid_error(e, "Failed to write initial HID packet"));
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
                return Err(hid_error(e, "Failed to write continuation HID packet"));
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
        read_response(
            self.cid,
            cmd,
            timeout_ms,
            |buf, timeout| {
                self.device
                    .read_timeout(buf, timeout)
                    .map_err(|e| hid_error(e, "Reading HID response"))
            },
            || self.write_cbor_request(CTAPHID_CANCEL, &[]),
        )
    }
}

pub(super) fn read_response(
    cid: u32,
    command: u8,
    timeout_ms: i32,
    mut read: impl FnMut(&mut [u8], i32) -> Result<usize, PFError>,
    mut cancel: impl FnMut() -> Result<(), PFError>,
) -> Result<Vec<u8>, PFError> {
    let start = std::time::Instant::now();
    let mut limit = timeout_ms.max(0);
    let mut progress = Progress::Processing;
    let mut cancel_sent = false;
    let mut response = Vec::new();
    let mut expected = None;
    let mut sequence = 0;
    let mut packet = [0; HID_REPORT_SIZE];
    loop {
        let remaining = limit - start.elapsed().as_millis() as i32;
        if remaining <= 0 {
            if command == CTAPHID_CBOR && !cancel_sent {
                let _ = cancel();
            }
            return Err(if progress == Progress::TouchRequired {
                PFError::ConfirmationTimeout
            } else {
                PFError::DeviceTimeout
            });
        }
        if command == CTAPHID_CBOR && !cancel_sent && ctap::cancelled() {
            cancel()?;
            cancel_sent = true;
        }
        let timeout = if expected.is_some() {
            HID_CONT_READ_TIMEOUT_MS
        } else {
            HID_RESP_READ_TIMEOUT_MS
        };
        let n = read(&mut packet, remaining.min(timeout))?;
        if n == 0 {
            continue;
        }
        if n < 5 {
            return Err(PFError::Io("Truncated HID header".into()));
        }
        if packet[..4] != cid.to_be_bytes() {
            continue;
        }
        let (offset, length) = if let Some(length) = expected {
            if packet[4] != sequence {
                return Err(PFError::Io("HID continuation sequence mismatch".into()));
            }
            sequence += 1;
            (5, length)
        } else {
            if n < 7 {
                return Err(PFError::Io("Truncated HID response".into()));
            }
            let length = u16::from_be_bytes([packet[5], packet[6]]) as usize;
            match packet[4] {
                CTAPHID_KEEPALIVE | CTAPHID_ERROR if length != 1 || n < 8 => {
                    return Err(PFError::Io("Invalid HID status packet".into()));
                }
                CTAPHID_ERROR => return Err(PFError::CtapHid(packet[7])),
                CTAPHID_KEEPALIVE => {
                    let status = match packet[7] {
                        1 => Progress::Processing,
                        2 => {
                            limit = limit.max(ctap::INTERACTIVE_TIMEOUT_MS);
                            Progress::TouchRequired
                        }
                        _ => continue,
                    };
                    if progress != status {
                        progress = status;
                        ctap::report(progress);
                    }
                    continue;
                }
                cmd if cmd != command || length > MAX_MESSAGE => {
                    return Err(PFError::Io(format!(
                        "Invalid HID response 0x{cmd:02X} ({length} bytes)"
                    )));
                }
                _ => {}
            }
            if progress == Progress::TouchRequired {
                progress = Progress::Processing;
                ctap::report(progress);
            }
            expected = Some(length);
            (7, length)
        };
        let end = offset + (length - response.len()).min(HID_REPORT_SIZE - offset);
        if n < end {
            return Err(PFError::Io("Truncated HID payload".into()));
        }
        response.extend_from_slice(&packet[offset..end]);
        if response.len() == length {
            return Ok(response);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript(frames: &[&[u8]]) -> Result<Vec<u8>, PFError> {
        let mut frames = frames.iter();
        read_response(
            1,
            CTAPHID_CBOR,
            5000,
            |buf, _| {
                let frame = frames.next().expect("unexpected extra read");
                buf[..frame.len()].copy_from_slice(frame);
                Ok(frame.len())
            },
            || unreachable!(),
        )
    }

    #[test]
    fn keepalive_uses_payload_and_only_reports_transitions() {
        let touch = [0, 0, 0, 1, 0xbb, 0, 1, 2];
        let busy = [0, 0, 0, 1, 0xbb, 0, 1, 1];
        let other = [0, 0, 0, 2, 0xbb, 0, 1, 2];
        let done = [0, 0, 0, 1, 0x90, 0, 1, 0];
        let (sender, events) = async_channel::bounded(8);
        let reply = ctap::with_progress(sender, ctap::Cancel::default(), || {
            transcript(&[&other, &busy, &touch, &[], &touch, &busy, &touch, &done])
        });
        assert_eq!(reply.unwrap(), [0]);
        for status in [
            Progress::TouchRequired,
            Progress::Processing,
            Progress::TouchRequired,
            Progress::Processing,
        ] {
            assert_eq!(events.try_recv().unwrap(), status);
        }
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn truncated_frames_and_invalid_lengths_are_rejected() {
        for bad in [
            &[0, 0, 0][..],
            &[0, 0, 0, 1, 0xbb, 0, 1],
            &[0, 0, 0, 1, 0xbb, 0, 2, 2, 2],
            &[0, 0, 0, 1, 0xbf, 0, 0, 4],
            &[0, 0, 0, 1, 0x90, 0, 2, 0],
            &[0, 0, 0, 1, 0x90, 0xff, 0xff],
        ] {
            assert!(matches!(transcript(&[bad]), Err(PFError::Io(_))));
        }
        assert!(matches!(
            transcript(&[&[0, 0, 0, 1, 0xbf, 0, 1, 6]]),
            Err(PFError::CtapHid(6))
        ));
    }

    #[test]
    fn continuation_skips_empty_reads_and_validates_sequence() {
        let mut first = [0; 64];
        first[..7].copy_from_slice(&[0, 0, 0, 1, 0x90, 0, 58]);
        let last = [0, 0, 0, 1, 0, 42];
        let result = transcript(&[&first, &[], &last]).unwrap();
        assert_eq!(result.len(), 58);
        assert_eq!(result[57], 42);
        assert!(transcript(&[&first, &last[..5]]).is_err());
        assert!(transcript(&[&first, &[0, 0, 0, 1, 1, 42]]).is_err());
        assert!(matches!(
            read_response(1, CTAPHID_CBOR, 0, |_, _| unreachable!(), || Ok(())),
            Err(PFError::DeviceTimeout)
        ));
    }

    #[test]
    fn windows_denial_is_identified_by_code_across_locales() {
        for (message, denied) in [
            ("open_device: (0x00000005) Access is denied.", true),
            ("WriteFile: (0x00000005) Zugriff verweigert.", true),
            ("ReadFile: (0x00000020) Sharing violation.", false),
            ("Timeout waiting for FIDO Init response", false),
        ] {
            let error = hidapi::HidError::HidApiError {
                message: message.into(),
            };
            assert_eq!(windows_access_denied(&error), denied);
            assert_eq!(
                matches!(hid_error(error, "INIT"), PFError::HidAccessDenied),
                cfg!(windows) && denied
            );
        }
    }

    #[test]
    fn usable_hid_interfaces_survive_other_denials_in_order() {
        let interfaces = [Ok(1), Err(PFError::HidAccessDenied), Ok(2)];
        assert_eq!(collect_interfaces(interfaces.into_iter()).unwrap(), [1, 2]);
    }

    #[test]
    fn denial_survives_later_failures_only_when_no_interface_opens() {
        let failures = [
            Err(PFError::HidAccessDenied),
            Err(PFError::Io("timeout".into())),
        ];
        assert!(matches!(
            collect_interfaces::<()>(failures.into_iter()),
            Err(PFError::HidAccessDenied)
        ));
        assert!(matches!(
            collect_interfaces::<()>(std::iter::empty()),
            Err(PFError::NoDevice)
        ));
    }
}
