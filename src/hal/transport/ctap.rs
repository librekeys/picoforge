// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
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
use crate::hal::fido::constants::{RSKEY_VENDOR, RSKEY_VENDOR_LEGACY, RSKEY_VENDOR_RELEASE};
use crate::hal::rskey_version::{FirmwareReport, READ_VERSION};
use crate::hal::{
    apdu::{Apdu, CLA_ISO, INS_SELECT},
    rescue::constants::ManagementInstruction,
    types::{FirmwareType, KeyIdentity},
};

const DEFAULT_TIMEOUT_MS: i32 = 5000;
pub(crate) const INTERACTIVE_TIMEOUT_MS: i32 = 65_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    Processing,
    CheckDevice,
    TouchRequired,
}

#[derive(Clone, Default)]
pub(crate) struct Cancel(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Cancel {
    pub(crate) fn request(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn requested(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}

struct Observer {
    sender: async_channel::Sender<Progress>,
    cancel: Cancel,
}

thread_local! {
    static PROGRESS: std::cell::RefCell<Option<Observer>> = const { std::cell::RefCell::new(None) };
}

/// Scope notifications to one synchronous HAL call, even when the pool reuses its thread.
pub(crate) fn with_progress<T>(
    sender: async_channel::Sender<Progress>,
    cancel: Cancel,
    run: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<Observer>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PROGRESS.replace(self.0.take());
        }
    }
    let _restore = Restore(PROGRESS.replace(Some(Observer { sender, cancel })));
    run()
}

pub(super) fn report(progress: Progress) {
    PROGRESS.with_borrow(|observer| {
        if let Some(observer) = observer {
            let _ = observer.sender.try_send(progress);
        }
    });
}

pub(super) fn cancelled() -> bool {
    PROGRESS.with_borrow(|observer| observer.as_ref().is_some_and(|o| o.cancel.requested()))
}

/// A CTAP exchange, independent of the USB transport's framing.
pub(crate) trait CtapIo {
    fn rskey_release(&self) -> Option<u16> {
        None
    }

    fn rskey_command(&self) -> Result<u8, PFError> {
        match self.rskey_release() {
            None | Some(0) => Err(PFError::Device("RS-Key USB bcdDevice unavailable".into())),
            Some(RSKEY_VENDOR_RELEASE..) => Ok(RSKEY_VENDOR),
            Some(_) => Ok(RSKEY_VENDOR_LEGACY),
        }
    }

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
        if cancelled() {
            return Err(PFError::Cancelled);
        }
        let raw = self.send_raw_with_timeout(command, payload, timeout_ms)?;
        let Some((&status, body)) = raw.split_first() else {
            return Err(PFError::Device("Empty CTAP response".into()));
        };
        if status != 0 {
            if status == 0x27 && cancelled() {
                return Err(PFError::Cancelled);
            }
            return Err(PFError::Ctap(status));
        }
        Ok(body.to_vec())
    }

    fn reset(&self) -> Result<(), PFError> {
        self.send_cbor_with_timeout(CTAPHID_CBOR, &[7], INTERACTIVE_TIMEOUT_MS)
            .map(|_| ())
    }
}

impl CtapIo for HidTransport {
    fn rskey_release(&self) -> Option<u16> {
        Some(self.release_number)
    }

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
    Hid(HidTransport, FirmwareType),
    Ccid {
        card: &'a pcsc::Card,
        identity: KeyIdentity,
        management: Vec<u8>,
        release: Option<u16>,
    },
}

pub(crate) enum CtapReadError {
    Operation(String),
    RetryOverHid(String),
}

impl CtapTransport<'_> {
    /// Choose a transport before authentication and keep the operation on it.
    pub(crate) fn with<T>(run: impl FnOnce(&CtapTransport<'_>) -> T) -> Result<T, PFError> {
        let _guard = reader::session_guard();
        Self::with_locked(run)
    }

    /// Retry a read that explicitly allows reopening the same key via HID.
    pub(crate) fn with_read_fallback<T>(
        mut read: impl FnMut(&CtapTransport<'_>) -> Result<T, CtapReadError>,
    ) -> Result<T, String> {
        let _guard = reader::session_guard();
        let (result, identity) = Self::with_locked(|transport| {
            let identity = match transport {
                CtapTransport::Ccid { identity, .. } => Some(identity.clone()),
                CtapTransport::Hid(..) => None,
            };
            (read(transport), identity)
        })
        .map_err(|error| error.to_string())?;

        finish_read(result, identity.as_ref(), |key| {
            let (hid, firmware) = HidTransport::open_for_key(Some(key))
                .map_err(|error| CtapReadError::Operation(error.to_string()))?;
            read(&Self::Hid(hid, firmware))
        })
    }

    fn with_locked<T>(run: impl FnOnce(&CtapTransport<'_>) -> T) -> Result<T, PFError> {
        Self::open(reader::active_device(), run)
    }

    pub(crate) fn for_key<T>(
        selected: Option<KeyIdentity>,
        run: impl FnOnce(&CtapTransport<'_>) -> Result<T, PFError>,
    ) -> Result<T, PFError> {
        let _guard = reader::session_guard();
        if selected.is_none() || selected != reader::active_device() {
            return Err(PFError::NoDevice);
        }
        Self::open(selected, run)?
    }

    fn open<T>(
        selected: Option<KeyIdentity>,
        run: impl FnOnce(&CtapTransport<'_>) -> T,
    ) -> Result<T, PFError> {
        let mut hid_failure = None;
        let firmware = match selected.as_ref().map(|key| &key.firmware_type) {
            Some(FirmwareType::PicoFido) => {
                match HidTransport::open_for_key(selected.as_ref()) {
                    Ok((hid, firmware)) => return Ok(run(&Self::Hid(hid, firmware))),
                    Err(error @ (PFError::HidAccessDenied | PFError::NoDevice)) => {
                        hid_failure = Some(error)
                    }
                    Err(error) => return Err(error),
                }
                FirmwareType::PicoFido
            }
            Some(FirmwareType::RSKey) | None => FirmwareType::RSKey,
            _ => return Err(PFError::NoDevice),
        };
        let ccid_error = 'probe: {
            let cards = match reader::cards() {
                Ok(cards) => cards,
                Err(error) => break 'probe Some(error),
            };
            for mut card in cards {
                let Some(session) = card.identify() else {
                    continue;
                };
                let identity = &session.identity;
                if identity.firmware_type != firmware
                    || selected.as_ref().is_some_and(|key| key != identity)
                {
                    continue;
                }
                let transaction = session.card();
                match ctap_ccid::select_fido(transaction, &firmware) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(error) => break 'probe Some(error),
                }
                let release = if firmware == FirmwareType::RSKey {
                    rskey_ccid_release(transaction, identity)
                } else {
                    None
                };
                // Cache DeviceInfo before SELECT FIDO, so reading it cannot
                // deselect an applet during PIN/MSE authentication.
                card_response(
                    transaction,
                    Apdu::read(
                        CLA_ISO,
                        INS_SELECT,
                        4,
                        0,
                        crate::hal::rescue::constants::MANAGEMENT_AID,
                    ),
                )?;
                let management = card_response(
                    transaction,
                    Apdu::read(0, ManagementInstruction::ReadConfig as u8, 0, 0, &[]),
                )?;
                if !ctap_ccid::select_fido(transaction, &firmware)? {
                    return Err(PFError::Device("FIDO applet is not available".into()));
                }
                let transport = CtapTransport::Ccid {
                    card: transaction,
                    identity: identity.clone(),
                    management,
                    release,
                };
                if identity.firmware_type == FirmwareType::PicoFido {
                    crate::hal::fido::verify_identity(&transport, Some(identity))?;
                }
                log::info!("Using CTAP over CCID");
                return Ok(run(&transport));
            }
            None
        };
        if let Some(error) = hid_failure {
            return Err(error);
        }
        if let Some(error @ PFError::Device(_)) = ccid_error {
            return Err(error);
        }
        if let Some(error) = &ccid_error {
            log::debug!("CCID unavailable: {error}");
        }
        let (hid, firmware) =
            HidTransport::open_for_key(selected.as_ref()).map_err(|error| match error {
                PFError::HidAccessDenied => error,
                _ => ccid_error.unwrap_or(error),
            })?;
        Ok(run(&CtapTransport::Hid(hid, firmware)))
    }

    pub(crate) fn read_usb_info(&self) -> super::usb::UsbDeviceInfo {
        match self {
            Self::Hid(hid, _) => super::usb::UsbDeviceInfo::from(hid),
            Self::Ccid { card, release, .. } => super::usb::UsbDeviceInfo {
                release_number: *release,
                ..super::usb::UsbDeviceInfo::read_pcsc(card)
            },
        }
    }
}

fn finish_read<T>(
    result: Result<T, CtapReadError>,
    ccid_key: Option<&KeyIdentity>,
    read_hid: impl FnOnce(&KeyIdentity) -> Result<T, CtapReadError>,
) -> Result<T, String> {
    // Issue #143: RS-Key 0.4.11 can read over CCID, but its response buffer
    // cannot hold a full audit journal. Reopen the same key over HID.
    match (result, ccid_key) {
        (Err(CtapReadError::RetryOverHid(ccid_error)), Some(key)) => {
            log::warn!("CTAP read over CCID failed: {ccid_error}; retrying over HID");
            match read_hid(key) {
                Ok(value) => {
                    log::info!("CTAP read succeeded over HID");
                    Ok(value)
                }
                Err(
                    CtapReadError::Operation(hid_error) | CtapReadError::RetryOverHid(hid_error),
                ) => {
                    log::warn!("CTAP read retry over HID failed: {hid_error}");
                    Err(format!("{ccid_error}; HID retry failed: {hid_error}"))
                }
            }
        }
        (Ok(value), _) => Ok(value),
        (Err(CtapReadError::Operation(error) | CtapReadError::RetryOverHid(error)), _) => {
            Err(error)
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

// PC/SC does not supply the USB device revision. Read it on the selected
// card before opening a PIN session. Legacy cards need a matching HID identity.
fn rskey_ccid_release(card: &pcsc::Card, identity: &KeyIdentity) -> Option<u16> {
    use crate::hal::rescue::constants::{APDU_CLA_PROPRIETARY, RESCUE_AID, RescueInstruction};
    card_response(card, Apdu::read(CLA_ISO, INS_SELECT, 4, 0, RESCUE_AID)).ok()?;
    let apdu = Apdu::read(
        APDU_CLA_PROPRIETARY,
        RescueInstruction::Read as u8,
        READ_VERSION,
        0,
        &[],
    );
    let reply = ctap_ccid::transmit(card, &apdu.encode()).ok()?;
    if reply == [0x6a, 0x86] {
        let (hid, _) = HidTransport::open_for_key(Some(identity)).ok()?;
        return Some(hid.release_number);
    }
    let report = FirmwareReport::parse(reply.strip_suffix(&[0x90, 0])?, &[]).ok()?;
    Some(report.bcd_device)
}

impl CtapIo for CtapTransport<'_> {
    fn rskey_release(&self) -> Option<u16> {
        match self {
            Self::Hid(hid, FirmwareType::RSKey) => Some(hid.release_number),
            Self::Ccid {
                identity, release, ..
            } if identity.firmware_type == FirmwareType::RSKey => *release,
            _ => None,
        }
    }

    fn send_raw_with_timeout(
        &self,
        command: u8,
        payload: &[u8],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, PFError> {
        if cancelled() {
            return Err(PFError::Cancelled);
        }
        let firmware = match self {
            Self::Hid(_, firmware) => firmware,
            Self::Ccid { identity, .. } => &identity.firmware_type,
        };
        if command == CTAPHID_CBOR
            && matches!(
                payload.first().copied(),
                Some(RSKEY_VENDOR | RSKEY_VENDOR_LEGACY)
            )
            && *firmware != FirmwareType::RSKey
        {
            return Err(PFError::Device(
                "This command requires RS-Key firmware".into(),
            ));
        }
        match self {
            Self::Hid(hid, _) => hid.send_raw_with_timeout(command, payload, timeout_ms),
            Self::Ccid { card, identity, .. } if command == CTAPHID_CBOR => {
                ctap_ccid::exchange(card, &identity.firmware_type, payload, timeout_ms)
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
        release: Option<u16>,
        commands: RefCell<Vec<Vec<u8>>>,
        replies: RefCell<std::collections::VecDeque<Vec<u8>>>,
    }

    impl CtapIo for CcidTranscript {
        fn rskey_release(&self) -> Option<u16> {
            self.release
        }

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
    fn version_setting_uses_the_usb_release_for_both_command_and_authorization() {
        use ring::hmac;
        use serde_cbor_2::Value;

        for (release, expected) in [(0x0c1a, 0x41), (0x0c1b, 0x52), (0xffff, 0x52)] {
            let transport = CcidTranscript {
                release: Some(release),
                commands: RefCell::new(Vec::new()),
                replies: RefCell::new([vec![0, 0x90, 0]].into()),
            };
            transport
                .rs_key_config_write(&[7; 32], 1, &[16, 3, 5, 8, 0])
                .unwrap();
            let commands = transport.commands.borrow();
            assert_eq!(commands.len(), 1);
            let apdu = &commands[0];
            assert_eq!(apdu[5], expected);
            let end = 5 + usize::from(apdu[4]);
            let Value::Map(map) = serde_cbor_2::from_slice::<Value>(&apdu[6..end]).unwrap() else {
                panic!()
            };
            let mut input = vec![0xff; 32];
            input.extend([expected, 12, 0xa2, 1, 1, 2, 0x45, 16, 3, 5, 8, 0]);
            let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &[7; 32]), &input);
            assert_eq!(
                map[&Value::Integer(4)],
                Value::Bytes(tag.as_ref()[..16].to_vec())
            );
            assert_eq!(
                transport.rs_key_vendor_request(5, None, None).unwrap(),
                [expected, 0xa1, 1, 5]
            );
        }
    }

    #[test]
    fn unresolved_release_rejects_before_any_pin_or_vendor_traffic() {
        for release in [None, Some(0)] {
            let transport = CcidTranscript {
                release,
                commands: RefCell::new(Vec::new()),
                replies: RefCell::default(),
            };
            assert!(
                transport
                    .rs_key_vendor_request(5, None, Some("123456"))
                    .is_err()
            );
            assert!(transport.rs_key_config_read(1).is_err());
            assert!(
                transport
                    .rs_key_config_write(&[5; 32], 1, &[16, 0])
                    .is_err()
            );
            assert!(transport.commands.borrow().is_empty());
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
            release: Some(0x0c1a),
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
    fn an_unidentified_key_cannot_receive_a_pin_or_reset() {
        let result = CtapTransport::for_key(None, |_| -> Result<(), PFError> { unreachable!() });
        assert!(matches!(result, Err(PFError::NoDevice)));
    }

    #[test]
    fn pin_failure_is_reported_once_and_never_replayed() {
        let transport = CcidTranscript {
            release: Some(0x0c1a),
            commands: RefCell::new(Vec::new()),
            replies: RefCell::new([vec![0x31, 0x90, 0]].into()),
        };
        let error = transport.send_cbor(CTAPHID_CBOR, &[6]).unwrap_err();
        assert!(matches!(error, PFError::Ctap(0x31)));
        assert_eq!(transport.commands.borrow().len(), 1);
    }

    #[test]
    fn empty_storage_is_distinct_from_invalid_or_interrupted_enumeration() {
        use serde_cbor_2::Value::{Bytes, Integer, Map, Text};
        let list = |replies: Vec<Vec<u8>>| {
            let transport = CcidTranscript {
                release: Some(0x0c1a),
                commands: RefCell::new(Vec::new()),
                replies: RefCell::new(replies.into()),
            };
            transport.credential_management_enumerate_rps(&[1; 32])
        };
        assert!(list(vec![vec![0x2e, 0x90, 0]]).unwrap().is_empty());
        assert!(list(vec![vec![0, 0xf6, 0x90, 0]]).is_err());
        let first = |total| {
            let mut reply = vec![0];
            reply.extend(
                serde_cbor_2::to_vec(&Map([
                    (
                        Integer(3),
                        Map([(Text("id".into()), Text("first.example".into()))].into()),
                    ),
                    (Integer(4), Bytes(vec![0; 32])),
                    (Integer(5), Integer(total)),
                ]
                .into()))
                .unwrap(),
            );
            reply.extend([0x90, 0]);
            reply
        };
        assert!(list(vec![first(-1)]).is_err());
        assert!(list(vec![first(2), vec![0, 0xf6, 0x90, 0]]).is_err());
        for status in [0x2e, 0x38] {
            assert!(
                matches!(list(vec![first(2), vec![status, 0x90, 0]]), Err(PFError::Ctap(code)) if code == status)
            );
        }
    }

    #[test]
    fn cancellation_stops_the_next_command_and_stays_scoped_to_its_request() {
        let transport = CcidTranscript {
            release: Some(0x0c1a),
            commands: RefCell::new(Vec::new()),
            replies: RefCell::new([vec![0, 0x90, 0]].into()),
        };
        let (sender, events) = async_channel::bounded(2);
        let cancel = Cancel::default();
        cancel.request();
        let result = with_progress(sender, cancel, || transport.reset());
        assert!(matches!(result, Err(PFError::Cancelled)));
        assert!(transport.commands.borrow().is_empty());
        transport.send_cbor(CTAPHID_CBOR, &[4]).unwrap();
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn invalid_pin_length_or_padding_is_rejected_before_transmission() {
        let transport = CcidTranscript {
            release: Some(0x0c1a),
            commands: RefCell::new(Vec::new()),
            replies: RefCell::default(),
        };
        for pin in ["🔑🔑", "abcd\0ef", &"é".repeat(32)] {
            assert!(matches!(transport.set_pin(pin), Err(PFError::Ctap(0x37))));
            assert!(matches!(
                transport.change_pin("oldpin", pin),
                Err(PFError::Ctap(0x37))
            ));
        }
        assert!(transport.commands.borrow().is_empty());
    }

    fn rskey() -> KeyIdentity {
        KeyIdentity {
            serial: "12345".into(),
            firmware_type: FirmwareType::RSKey,
        }
    }

    #[test]
    fn retryable_ccid_read_reopens_the_same_key() {
        let result = finish_read(
            Err(CtapReadError::RetryOverHid("status 0x7f".into())),
            Some(&rskey()),
            |key| {
                assert_eq!(key, &rskey());
                Ok("journal")
            },
        );
        assert_eq!(result.unwrap(), "journal");
    }

    #[test]
    fn failed_hid_retry_preserves_the_original_ccid_error() {
        let result = finish_read::<()>(
            Err(CtapReadError::RetryOverHid("status 0x7f".into())),
            Some(&rskey()),
            |_| Err(CtapReadError::Operation("selected key unavailable".into())),
        );
        assert_eq!(
            result.unwrap_err(),
            "status 0x7f; HID retry failed: selected key unavailable"
        );
    }

    #[test]
    fn read_failure_without_ccid_or_retry_permission_is_not_replayed() {
        let ccid = finish_read::<()>(
            Err(CtapReadError::Operation("PIN required".into())),
            Some(&rskey()),
            |_| panic!("must not retry an authentication error"),
        );
        let hid = finish_read::<()>(
            Err(CtapReadError::RetryOverHid("status 0x7f".into())),
            None,
            |_| panic!("must not retry an HID read"),
        );
        assert_eq!(ccid.unwrap_err(), "PIN required");
        assert_eq!(hid.unwrap_err(), "status 0x7f");
    }
}
