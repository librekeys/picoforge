// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
// SPDX-FileCopyrightText: 2026 Fabrice Bellamy
// SPDX-FileCopyrightText: 2026 Dylan Duan
// SPDX-FileCopyrightText: 2026 adept-consult
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Shared PC/SC connections and the Rescue transport.

use crate::error::PFError;
use crate::hal::{
    applets::openpgp::OPENPGP_AID,
    rescue::constants::*,
    types::{FirmwareType, KeyIdentity},
};
use pcsc::{Card, Context, Disposition, Protocols, Scope, ShareMode, Transaction};
use std::{
    ffi::CString,
    sync::{Mutex, MutexGuard, RwLock},
};

const PRODUCT_HSM: u8 = 1;
const PRODUCT_FIDO: u8 = 2;
const PRODUCT_OPENPGP: u8 = 3;
const RSKEY_RESCUE_HEADER: [u8; 4] = [1, PRODUCT_FIDO, 8, 6];
/// Minimum Rescue SELECT payload: MCU, product, version major/minor, and 8-byte chip id; longer payloads are accepted.
const RESCUE_IDENTITY_LEN: usize = 12;
const RESCUE_MCU_CODES: [u8; 5] = [0, 1, 2, 3, 4];

static ACTIVE_DEVICE: RwLock<Option<KeyIdentity>> = RwLock::new(None);
static SESSION: Mutex<()> = Mutex::new(());

pub(crate) fn session_guard() -> MutexGuard<'static, ()> {
    SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn set_active_device(device: Option<KeyIdentity>) {
    *ACTIVE_DEVICE
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        device.filter(|key| !key.serial.is_empty() && key.serial != "Unknown");
}

pub(crate) fn active_device() -> Option<KeyIdentity> {
    ACTIVE_DEVICE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

impl KeyIdentity {
    fn from_legacy_rescue(header: &[u8], response: &[u8]) -> Option<Self> {
        let data = response.strip_suffix(&SW_SUCCESS)?;
        if data.len() != usize::from(*data.first()?) + 1 {
            return None;
        }
        let info = crate::hal::fido::parse_management_info(data).ok()?;
        let caps = info.usb_supported?;
        let serial = info.serial?;
        if serial == "0" {
            return None;
        }
        let firmware_type = match header {
            [_, PRODUCT_FIDO, 7, 0]
                if caps & USB_CAP_FIDO2 != 0 && info.firmware_version.as_deref() == Some("7.0") =>
            {
                FirmwareType::PicoFido
            }
            [_, PRODUCT_OPENPGP, 4, 0] if caps & USB_CAP_OPENPGP != 0 => FirmwareType::PicoOpenPgp,
            _ => return None,
        };
        Some(Self {
            serial,
            firmware_type,
        })
    }

    fn from_rescue(response: &[u8], management: &[u8]) -> Option<Self> {
        let body = response.strip_suffix(&SW_SUCCESS)?;
        let data = if body.first() == Some(&3) && body.len() == 20 {
            body
        } else {
            body.get(..RESCUE_IDENTITY_LEN)?
        };
        if !RESCUE_MCU_CODES.contains(&data[0]) || data[2] == 0 || data[4..].iter().all(|&b| b == 0)
        {
            return None;
        }
        let firmware_type = match data[1] {
            PRODUCT_HSM => FirmwareType::PicoHsm,
            PRODUCT_OPENPGP => FirmwareType::PicoOpenPgp,
            PRODUCT_FIDO if data.starts_with(&RSKEY_RESCUE_HEADER) => {
                let version = management.strip_suffix(&SW_SUCCESS)?;
                if version == b"8.6.0" {
                    return None;
                }
                let version = version
                    .strip_prefix(b"Virtual mgr - FW version ")
                    .unwrap_or(version);
                let mut parts = std::str::from_utf8(version).ok()?.split('.');
                for _ in 0..3 {
                    parts.next()?.parse::<u8>().ok()?;
                }
                if parts.next().is_some() {
                    return None;
                }
                FirmwareType::RSKey
            }
            PRODUCT_FIDO => FirmwareType::PicoFido,
            _ => return None,
        };
        let serial = if firmware_type.supports_fido() {
            u32::from_be_bytes([data[4] & 0x03, data[5], data[6], data[7]]).to_string()
        } else {
            hex::encode_upper(&data[4..])
        };
        Some(Self {
            serial,
            firmware_type,
        })
    }
}

/// Probe the firmware-specific Rescue identity response on an already-open PC/SC card.
fn probe_device_identity(card: &Card) -> Result<Option<KeyIdentity>, String> {
    let response = select_aid(card, RESCUE_AID)?;
    if let Some(header @ [mcu, PRODUCT_FIDO, 7, 0] | header @ [mcu, PRODUCT_OPENPGP, 4, 0]) =
        response.strip_suffix(&SW_SUCCESS)
        && RESCUE_MCU_CODES.contains(mcu)
    {
        if !select_aid(card, MANAGEMENT_AID)?.ends_with(&SW_SUCCESS) {
            return Ok(None);
        }
        let mut buffer = [0; 258];
        let config = card
            .transmit(
                &[
                    APDU_CLA_ISO,
                    ManagementInstruction::ReadConfig as u8,
                    0,
                    0,
                    0,
                ],
                &mut buffer,
            )
            .map_err(|error| error.to_string())?;
        return Ok(KeyIdentity::from_legacy_rescue(header, config));
    }
    let management =
        if response.starts_with(&RSKEY_RESCUE_HEADER) && response.ends_with(&SW_SUCCESS) {
            select_aid(card, MANAGEMENT_AID)?
        } else {
            Vec::new()
        };
    Ok(KeyIdentity::from_rescue(&response, &management))
}

fn select_aid(card: &pcsc::Card, aid: &[u8]) -> Result<Vec<u8>, String> {
    let mut apdu = vec![
        APDU_CLA_ISO,
        APDU_INS_SELECT,
        APDU_P1_SELECT_BY_DF_NAME,
        APDU_P2_RETURN_FCI,
        aid.len() as u8,
    ];
    apdu.extend_from_slice(aid);
    let mut response = [0u8; 256];
    card.transmit(&apdu, &mut response)
        .map(|response| response.to_vec())
        .map_err(|error| error.to_string())
}

/// Return available PC/SC readers, ordering PicoForge-compatible names first.
pub(crate) fn ordered_readers(ctx: &Context) -> Result<Vec<CString>, PFError> {
    let mut readers = ctx.list_readers_owned()?;
    readers.sort_by_key(|reader| {
        let name = reader.to_string_lossy().to_ascii_lowercase();
        let rank = if name.contains("rs-key") || name.contains("rskey") || name.contains("rsk") {
            0
        } else if name.contains("pico-fido")
            || name.contains("picofido")
            || name.contains("librekeys")
        {
            1
        } else {
            2
        };
        (rank, name)
    });
    Ok(readers)
}

/// A bare `pcsc::Card` resets the card for all clients on drop.
pub(super) struct SharedCard(Option<Card>);

impl Drop for SharedCard {
    fn drop(&mut self) {
        if let Some(card) = self.0.take()
            && let Err((card, error)) = card.disconnect(Disposition::LeaveCard)
        {
            log::debug!("PC/SC disconnect failed: {error}; retrying");
            if let Err((_, error)) = card.disconnect(Disposition::LeaveCard) {
                log::warn!(
                    "PC/SC disconnect failed twice, falling back to driver cleanup: {error}"
                );
            }
        }
    }
}

pub(super) fn cards() -> Result<impl Iterator<Item = SharedCard>, PFError> {
    let ctx = Context::establish(Scope::User)?;
    Ok(ordered_readers(&ctx)?
        .into_iter()
        .filter_map(
            move |reader| match ctx.connect(&reader, ShareMode::Shared, Protocols::ANY) {
                Ok(card) => Some(SharedCard(Some(card))),
                Err(error) => {
                    log::debug!("Cannot connect to {reader:?}: {error}");
                    None
                }
            },
        ))
}

/// Keep SELECT, all dependent commands and applet cleanup in one PC/SC transaction.
pub(super) struct KeySession<'a> {
    transaction: Option<Transaction<'a>>,
    pub identity: KeyIdentity,
    clear_applet: bool,
}

impl SharedCard {
    pub(super) fn identify(&mut self) -> Option<KeySession<'_>> {
        let transaction = self
            .0
            .as_mut()?
            .transaction()
            .inspect_err(|error| {
                log::debug!("Cannot start PC/SC transaction: {error}");
            })
            .ok()?;
        let identity = probe_device_identity(&transaction)
            .inspect_err(|error| {
                log::debug!("Cannot identify PC/SC card: {error}");
            })
            .ok()??;
        Some(KeySession {
            transaction: Some(transaction),
            identity,
            clear_applet: false,
        })
    }
}

impl KeySession<'_> {
    pub(super) fn card(&self) -> &Card {
        self.transaction
            .as_deref()
            .expect("transaction ends on drop")
    }

    pub(super) fn applet_card(&mut self) -> &Card {
        self.clear_applet = true;
        self.card()
    }
}

impl Drop for KeySession<'_> {
    fn drop(&mut self) {
        let Some(transaction) = self.transaction.take() else {
            return;
        };
        let clean = restore_applet(&self.identity.firmware_type, self.clear_applet, |aid| {
            select_aid(&transaction, aid).is_ok_and(|reply| reply.ends_with(&SW_SUCCESS))
        });
        if !clean {
            log::warn!("Cannot clear applet authorization; resetting the card");
            if let Err((_, error)) = transaction.end(Disposition::ResetCard) {
                log::error!("Failed to reset the card after applet cleanup failed: {error}");
            }
        }
    }
}

pub(super) fn restore_applet(
    firmware: &FirmwareType,
    clear_applet: bool,
    mut select: impl FnMut(&[u8]) -> bool,
) -> bool {
    // Re-selecting OpenPGP alone keeps PW3 verified on RS-Key. Switch away first.
    if clear_applet && !select(RESCUE_AID) {
        return false;
    }
    if matches!(firmware, FirmwareType::RSKey | FirmwareType::PicoOpenPgp) && !select(OPENPGP_AID) {
        log::debug!("OpenPGP unavailable after PC/SC operation");
    }
    true
}

pub struct PcscTransport<'a> {
    pub(crate) serial: String,
    /// The connected PC/SC card handle.
    pub card: &'a Card,
    /// Firmware type determined during the SELECT AID exchange.
    pub firmware_type: FirmwareType,
    /// Raw response bytes from the SELECT AID command.
    pub select_resp: Vec<u8>,
}

impl PcscTransport<'_> {
    pub(crate) fn with<T>(
        aid: &[u8],
        run: impl FnOnce(&PcscTransport<'_>) -> Result<T, PFError>,
    ) -> Result<T, PFError> {
        let _session = session_guard();
        let expected = active_device();
        let mut last_error = None;
        for mut card in cards()? {
            let Some(session) = card.identify() else {
                continue;
            };
            let identity = &session.identity;
            if expected.as_ref().is_some_and(|key| key != identity)
                || (aid != RESCUE_AID && identity.firmware_type != FirmwareType::RSKey)
            {
                continue;
            }

            let rx = match select_aid(session.card(), aid) {
                Ok(response) if response.ends_with(&SW_SUCCESS) => response,
                Ok(_) => continue,
                Err(error) => {
                    last_error = Some(error);
                    continue;
                }
            };
            return run(&PcscTransport {
                card: session.card(),
                serial: identity.serial.clone(),
                firmware_type: identity.firmware_type.clone(),
                select_resp: rx,
            });
        }

        match last_error {
            Some(error) => Err(PFError::Device(format!("Cannot select applet: {error}"))),
            None => Err(PFError::NoDevice),
        }
    }

    pub fn transmit<'a>(&self, apdu: &[u8], rx_buf: &'a mut [u8]) -> Result<&'a [u8], PFError> {
        self.card.transmit(apdu, rx_buf).map_err(PFError::Pcsc)
    }
}

/// Discover applet-capable keys without opening their FIDO HID interface.
pub(crate) fn discover_keys() -> Result<Vec<KeyIdentity>, PFError> {
    let _guard = session_guard();
    let cards = match cards() {
        Ok(cards) => cards,
        Err(error) => {
            log::debug!("PC/SC inventory unavailable: {error}");
            return Ok(Vec::new());
        }
    };
    let mut keys = Vec::new();
    for mut card in cards {
        if let Some(session) = card.identify() {
            keys.push(session.identity.clone());
        }
    }
    Ok(keys)
}

// Opening a session changes INUSE/EXCLUSIVE and the PC/SC event counter.
// Neither indicates a hot-plug. Keep the reader, presence and card identity.
fn card_fingerprint(name: &str, state: pcsc::State, atr: &[u8]) -> String {
    let presence = state & (pcsc::State::PRESENT | pcsc::State::EMPTY);
    format!("{name}:{:x}:{}", presence.bits(), hex::encode(atr))
}

/// Observe reader/card changes without SELECT or any other card command.
pub(crate) fn fingerprint() -> Option<String> {
    let ctx = Context::establish(Scope::User).ok()?;
    let readers = ordered_readers(&ctx).ok()?;
    if readers.is_empty() {
        return None;
    }
    let mut states: Vec<_> = readers
        .into_iter()
        .map(|name| pcsc::ReaderState::new(name, pcsc::State::UNAWARE))
        .collect();
    ctx.get_status_change(std::time::Duration::ZERO, &mut states)
        .ok()?;
    let entries: Vec<_> = states
        .iter()
        .map(|state| {
            card_fingerprint(
                &state.name().to_string_lossy(),
                state.event_state(),
                state.atr(),
            )
        })
        .collect();
    Some(entries.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::{FirmwareType, KeyIdentity, card_fingerprint};
    use pcsc::State;

    #[test]
    fn restore_only_on_openpgp_capable_firmware() {
        for firmware in [
            FirmwareType::Unknown,
            FirmwareType::PicoFido,
            FirmwareType::PicoHsm,
        ] {
            assert!(super::restore_applet(&firmware, false, |_| unreachable!()));
        }
        for firmware in [FirmwareType::RSKey, FirmwareType::PicoOpenPgp] {
            let mut selected = Vec::new();
            assert!(super::restore_applet(&firmware, true, |aid| {
                selected.push(aid.to_vec());
                true
            }));
            assert_eq!(selected, [super::RESCUE_AID, super::OPENPGP_AID]);
        }
    }

    #[test]
    fn only_failed_authorization_cleanup_requires_reset() {
        assert!(!super::restore_applet(&FirmwareType::RSKey, true, |aid| {
            assert_eq!(aid, super::RESCUE_AID);
            false
        }));
        assert!(super::restore_applet(&FirmwareType::RSKey, true, |aid| aid == super::RESCUE_AID));
        assert!(super::restore_applet(&FirmwareType::RSKey, false, |aid| {
            assert_eq!(aid, super::OPENPGP_AID);
            false
        }));
    }

    #[test]
    #[ignore = "set PICOFORGE_TEST_READER to the only reader on an isolated PC/SC service (fresh RS-Key emulator with default PW3)"]
    fn shared_openpgp_connection_survives_picoforge() {
        use crate::error::PFError;
        use crate::hal::{
            apdu::Apdu,
            applets::{openpgp, piv},
            io, rescue,
            transport::{
                ctap::{CtapIo, CtapTransport},
                ctap_ccid,
                fido::CTAPHID_CBOR,
            },
        };
        use pcsc::{Context, Disposition, Protocols, Scope, ShareMode};
        use std::time::{Duration, Instant};

        let expected = std::env::var("PICOFORGE_TEST_READER")
            .expect("set PICOFORGE_TEST_READER to the isolated emulator's reader name");
        let ctx = Context::establish(Scope::User).unwrap();
        let readers = ctx.list_readers_owned().unwrap();
        assert_eq!(readers.len(), 1, "isolate the emulator before testing");
        assert_eq!(readers[0].to_bytes(), expected.as_bytes());
        assert!(expected.to_ascii_lowercase().contains("emu"));
        let other = ctx
            .connect(&readers[0], ShareMode::Shared, Protocols::ANY)
            .unwrap();
        let read = || {
            ctap_ccid::response_with(
                Apdu::read(0, 0xca, 0, 0x6e, &[]),
                Instant::now() + Duration::from_secs(2),
                |command| ctap_ccid::transmit(&other, command),
            )
            .unwrap()
        };
        assert!(
            super::select_aid(&other, openpgp::OPENPGP_AID)
                .unwrap()
                .ends_with(&[0x90, 0])
        );
        let initial = read();
        assert!(
            initial.len() > 256,
            "expected chained OpenPGP application data"
        );
        rescue::read_management_config().unwrap();
        assert_eq!(read(), initial);
        rescue::read_device_details().unwrap();
        assert_eq!(read(), initial);
        let keys = super::discover_keys().unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(read(), initial);
        io::piv_read_info().unwrap();
        assert_eq!(read(), initial);
        io::oath_initial_accounts().unwrap();
        assert_eq!(read(), initial);
        io::otp_read_info().unwrap();
        assert_eq!(read(), initial);
        io::openpgp_read_info().unwrap();
        assert_eq!(read(), initial);
        let result = piv::with(|_| Err::<(), _>(PFError::Cancelled));
        assert!(matches!(result, Err(PFError::Cancelled)));
        assert_eq!(read(), initial);
        let status = Apdu::write(0, 0x20, 0, openpgp::PW3, &[]);
        let result = openpgp::with(|session| {
            openpgp::verify_pin(session, openpgp::PW3, openpgp::DEFAULT_PW3)?;
            assert!(session.transceive(&status)?.1.is_ok());
            Err::<(), _>(PFError::Cancelled)
        });
        assert!(matches!(result, Err(PFError::Cancelled)));
        assert_eq!(
            ctap_ccid::transmit(&other, &status.encode()).unwrap(),
            [0x63, 0xc3]
        );
        assert_eq!(read(), initial);
        CtapTransport::with(|transport| {
            assert!(matches!(transport, CtapTransport::Ccid { .. }));
            transport.send_cbor(CTAPHID_CBOR, &[4]).unwrap();
        })
        .unwrap();
        assert_eq!(read(), initial);
        other
            .disconnect(Disposition::LeaveCard)
            .map_err(|(_, e)| e)
            .unwrap();
    }

    fn rescue(header: [u8; 4]) -> Vec<u8> {
        [header.as_slice(), &[0x81, 2, 3, 4, 5, 6, 7, 8], &[0x90, 0]].concat()
    }

    #[test]
    fn short_rescue_requires_matching_management_capabilities_and_version() {
        let fido = [15, 1, 2, 2, 0x27, 2, 4, 1, 2, 3, 4, 5, 3, 7, 0, 0, 0x90, 0];
        let pgp = [14, 1, 1, 0x18, 2, 4, 0x81, 2, 3, 4, 5, 3, 5, 7, 0, 0x90, 0];
        let key = KeyIdentity::from_legacy_rescue(&[1, 2, 7, 0], &fido).unwrap();
        assert_eq!(key.serial, "16909060");
        let card = KeyIdentity::from_legacy_rescue(&[1, 3, 4, 0], &pgp).unwrap();
        assert_eq!(card.firmware_type, FirmwareType::PicoOpenPgp);
        assert_eq!(card.serial, 0x81020304u32.to_string());
        assert!(KeyIdentity::from_legacy_rescue(&[1, 2, 7, 0], &pgp).is_none());
        assert!(KeyIdentity::from_legacy_rescue(&[1, 1, 6, 0], &fido).is_none());
        let mut old_sdk = fido;
        old_sdk[13] = 6;
        assert!(KeyIdentity::from_legacy_rescue(&[1, 2, 7, 0], &old_sdk).is_none());
        assert!(KeyIdentity::from_legacy_rescue(&[1, 2, 7, 0], &fido[..15]).is_none());
    }

    #[test]
    fn management_success_alone_does_not_identify_rskey() {
        for (major, minor) in [(7, 2), (7, 4), (7, 6), (8, 0), (8, 2)] {
            let response = rescue([1, 2, major, minor]);
            let key = KeyIdentity::from_rescue(&response, b"8.0.0\x90\0").unwrap();
            assert_eq!(key.firmware_type, FirmwareType::PicoFido);
            assert_eq!(key.serial, "16909060");
        }
    }

    #[test]
    fn rskey_accepts_legacy_and_prefixed_management_versions() {
        let response = rescue([1, 2, 8, 6]);
        for version in ["5.7.4", "5.8.0", "Virtual mgr - FW version 5.8.0"] {
            let management = [version.as_bytes(), &[0x90, 0]].concat();
            let key = KeyIdentity::from_rescue(&response, &management).unwrap();
            assert_eq!(key.firmware_type, FirmwareType::RSKey);
        }
        for invalid in [&[0x6a, 0x82][..], b"\x90\0", b"other\x90\0", b"8.6.0\x90\0"] {
            assert!(KeyIdentity::from_rescue(&response, invalid).is_none());
        }
    }

    #[test]
    fn smart_cards_keep_their_chip_identity_and_do_not_use_fido() {
        let hsm = KeyIdentity::from_rescue(&rescue([0, 1, 6, 6]), &[]).unwrap();
        let pgp = KeyIdentity::from_rescue(&rescue([1, 3, 5, 0]), &[]).unwrap();
        assert_eq!(hsm.firmware_type, FirmwareType::PicoHsm);
        assert_eq!(pgp.firmware_type, FirmwareType::PicoOpenPgp);
        assert_eq!(pgp.serial, "8102030405060708");
        assert_ne!(hsm, pgp);
        assert!(!hsm.firmware_type.supports_fido());
        assert!(!pgp.firmware_type.supports_fido());
    }

    #[test]
    fn desktop_sdk_smart_card_keeps_all_sixteen_identity_bytes() {
        let mut response = rescue([3, 3, 5, 0]);
        response.splice(12..12, [9, 10, 11, 12, 13, 14, 15, 16]);
        let key = KeyIdentity::from_rescue(&response, &[]).unwrap();
        assert_eq!(key.serial, "8102030405060708090A0B0C0D0E0F10");
    }

    #[test]
    fn rejects_invalid_or_unknown_rescue_identities() {
        for header in [[1, 4, 8, 0], [9, 1, 6, 6], [1, 3, 0, 1]] {
            assert!(KeyIdentity::from_rescue(&rescue(header), &[]).is_none());
        }
        let mut response = rescue([1, 2, 8, 0]);
        assert!(KeyIdentity::from_rescue(&response[..11], &[]).is_none());
        response[4..12].fill(0);
        assert!(KeyIdentity::from_rescue(&response, &[]).is_none());
    }

    #[test]
    fn opening_a_session_does_not_signal_a_hotplug() {
        let idle = State::PRESENT;
        let busy = idle | State::CHANGED | State::INUSE | State::EXCLUSIVE;
        assert_eq!(
            card_fingerprint("key", idle, &[1]),
            card_fingerprint("key", busy, &[1])
        );
    }

    #[test]
    fn changes_to_presence_reader_or_atr_still_signal_a_hotplug() {
        let original = card_fingerprint("key", State::PRESENT, &[1]);
        assert_ne!(original, card_fingerprint("key", State::EMPTY, &[1]));
        assert_ne!(original, card_fingerprint("other", State::PRESENT, &[1]));
        assert_ne!(original, card_fingerprint("key", State::PRESENT, &[2]));
    }
}
