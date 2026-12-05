// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 PicoForge contributors

//! CTAP operations shared by USB HID and RS-Key's USB CCID binding.

use std::time::{Duration, Instant};

use super::{
    ctap_ccid,
    fido::{CTAPHID_CBOR, HidTransport},
    pcsc as reader,
};
use crate::error::PFError;
use crate::hal::{
    apdu::{Apdu, CLA_ISO, INS_SELECT},
    rescue::constants::ManagementInstruction,
};

const DEFAULT_TIMEOUT_MS: i32 = 5000;

/// A CTAP exchange, independent of the USB transport's framing.
pub(crate) trait CtapIo {
    fn send_raw_with_timeout(
        &self,
        command: u8,
        payload: &[u8],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, PFError>;

    fn send_raw(&self, command: u8, payload: &[u8]) -> Result<Vec<u8>, PFError> {
        self.send_raw_with_timeout(command, payload, DEFAULT_TIMEOUT_MS)
    }

    fn send_cbor(&self, command: u8, payload: &[u8]) -> Result<Vec<u8>, PFError> {
        self.send_cbor_with_timeout(command, payload, DEFAULT_TIMEOUT_MS)
    }

    fn send_cbor_with_timeout(
        &self,
        command: u8,
        payload: &[u8],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, PFError> {
        let raw = self.send_raw_with_timeout(command, payload, timeout_ms)?;
        let Some((&status, body)) = raw.split_first() else {
            return Err(PFError::Device("Empty CTAP response".into()));
        };
        if status != 0 {
            return Err(PFError::Device(format!(
                "FIDO Operation Failed with Status: 0x{status:02X}"
            )));
        }
        Ok(body.to_vec())
    }

    fn reset(&self) -> Result<(), PFError> {
        self.send_cbor_with_timeout(CTAPHID_CBOR, &[7], 30_000)
            .map(|_| ())
    }
}

impl CtapIo for HidTransport {
    fn send_raw_with_timeout(
        &self,
        command: u8,
        payload: &[u8],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, PFError> {
        HidTransport::send_raw_with_timeout(self, command, payload, timeout_ms)
    }
}

pub(crate) enum CtapTransport<'a> {
    Hid(HidTransport),
    Ccid {
        card: &'a pcsc::Card,
        management: Vec<u8>,
    },
}

impl CtapTransport<'_> {
    /// Choose once, before authentication; never replay an operation on another transport.
    pub(crate) fn with<T>(run: impl FnOnce(&CtapTransport<'_>) -> T) -> Result<T, PFError> {
        let _guard = reader::session_guard();
        match reader::open_rskey_card() {
            Ok(Some(mut card)) => {
                let result = (|| {
                    let transaction = card.transaction()?;
                    // Cache DeviceInfo before SELECT FIDO, so reading it cannot
                    // deselect an applet during PIN/MSE authentication.
                    card_response(
                        &transaction,
                        Apdu::read(
                            CLA_ISO,
                            INS_SELECT,
                            4,
                            0,
                            crate::hal::rescue::constants::MANAGEMENT_AID,
                        ),
                    )?;
                    let management = card_response(
                        &transaction,
                        Apdu::read(0, ManagementInstruction::ReadConfig as u8, 0, 0, &[]),
                    )?;
                    if !ctap_ccid::select_fido(&transaction)? {
                        return Err(PFError::Device("FIDO applet is not available".into()));
                    }
                    log::info!("Using CTAP over CCID");
                    Ok(run(&CtapTransport::Ccid {
                        card: &transaction,
                        management,
                    }))
                })();
                if let Err((_, error)) = card.disconnect(pcsc::Disposition::LeaveCard) {
                    log::debug!("CCID disconnect: {error}");
                }
                result
            }
            Err(error @ PFError::Device(_)) => Err(error),
            ccid => {
                if let Err(error) = &ccid {
                    log::debug!("CCID unavailable: {error}");
                }
                let hid =
                    HidTransport::open().map_err(|hid_error| ccid.err().unwrap_or(hid_error))?;
                Ok(run(&CtapTransport::Hid(hid)))
            }
        }
    }

    pub(crate) fn read_usb_info(&self) -> super::usb::UsbDeviceInfo {
        match self {
            Self::Hid(hid) => super::usb::UsbDeviceInfo {
                vid: Some(hid.vid),
                pid: Some(hid.pid),
                product_name: hid.product_name.clone(),
                manufacturer: hid.manufacturer.clone(),
                release_number: Some(hid.release_number),
            },
            Self::Ccid { card, .. } => super::usb::UsbDeviceInfo::read_pcsc(card),
        }
    }
}

fn card_response(card: &pcsc::Card, command: Apdu) -> Result<Vec<u8>, PFError> {
    ctap_ccid::response_with(
        command,
        Instant::now() + Duration::from_millis(DEFAULT_TIMEOUT_MS as u64),
        |command| ctap_ccid::transmit(card, command),
    )
}

impl CtapIo for CtapTransport<'_> {
    fn send_raw_with_timeout(
        &self,
        command: u8,
        payload: &[u8],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, PFError> {
        match self {
            Self::Hid(hid) => hid.send_raw_with_timeout(command, payload, timeout_ms),
            Self::Ccid { card, .. } if command == CTAPHID_CBOR => {
                ctap_ccid::exchange(card, payload, timeout_ms)
            }
            Self::Ccid { management, .. }
                if command == crate::hal::fido::constants::CTAP_VENDOR_CONFIG_CMD
                    && payload.is_empty() =>
            {
                Ok(management.clone())
            }
            Self::Ccid { .. } => Err(PFError::Device(format!(
                "HID command 0x{command:02X} has no CCID binding"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hal::fido::ops::FidoOperations;
    use std::cell::RefCell;

    struct CcidTranscript {
        commands: RefCell<Vec<Vec<u8>>>,
        replies: RefCell<std::collections::VecDeque<Vec<u8>>>,
    }

    impl CtapIo for CcidTranscript {
        fn send_raw_with_timeout(
            &self,
            command: u8,
            payload: &[u8],
            timeout_ms: i32,
        ) -> Result<Vec<u8>, PFError> {
            assert_eq!(command, CTAPHID_CBOR);
            ctap_ccid::exchange_with(payload, timeout_ms, |apdu| {
                self.commands.borrow_mut().push(apdu.to_vec());
                Ok(self
                    .replies
                    .borrow_mut()
                    .pop_front()
                    .expect("unexpected APDU"))
            })
        }
    }

    #[test]
    fn shared_rskey_config_operation_runs_through_ccid_including_large_reply() {
        let blob = vec![0x42; 600];
        let map = serde_cbor_2::Value::Map(std::collections::BTreeMap::from([(
            serde_cbor_2::Value::Integer(1),
            serde_cbor_2::Value::Bytes(blob.clone()),
        )]));
        let mut wire = vec![0];
        wire.extend(serde_cbor_2::to_vec(&map).unwrap());
        let mut first = wire[..256].to_vec();
        first.extend([0x61, 0]);
        let remaining = u8::try_from(wire.len() - 512).unwrap();
        let mut middle = wire[256..512].to_vec();
        middle.extend([0x61, remaining]);
        let mut rest = wire[512..].to_vec();
        rest.extend([0x90, 0]);
        let transport = CcidTranscript {
            commands: RefCell::new(Vec::new()),
            replies: RefCell::new([first, middle, rest].into()),
        };
        assert_eq!(transport.rs_key_config_read(1).unwrap().0, blob);
        let commands = transport.commands.borrow();
        assert_eq!(&commands[0][..6], &[0x80, 0x10, 0, 0, 8, 0x41]);
        assert_eq!(commands[1], [0, 0xC0, 0, 0, 0]);
        assert_eq!(commands[2], [0, 0xC0, 0, 0, remaining]);
    }

    #[test]
    fn pin_failure_is_reported_once_and_never_replayed() {
        let transport = CcidTranscript {
            commands: RefCell::new(Vec::new()),
            replies: RefCell::new([vec![0x31, 0x90, 0]].into()),
        };
        let error = transport.send_cbor(CTAPHID_CBOR, &[6]).unwrap_err();
        assert!(error.to_string().contains("0x31"));
        assert_eq!(transport.commands.borrow().len(), 1);
    }
}
