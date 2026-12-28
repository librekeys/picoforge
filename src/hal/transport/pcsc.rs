// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
// SPDX-FileCopyrightText: 2026 Fabrice Bellamy
// SPDX-FileCopyrightText: 2026 Dylan Duan
// SPDX-FileCopyrightText: 2026 adept-consult
//
// SPDX-License-Identifier: AGPL-3.0-only

//! PC/SC transport for the Rescue applet.

use crate::error::PFError;
use crate::hal::{
    rescue::constants::*,
    types::{FirmwareType, KeyIdentity},
};
use pcsc::{Context, Protocols, Scope, ShareMode};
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
pub(crate) fn probe_device_identity(card: &pcsc::Card) -> Result<Option<KeyIdentity>, String> {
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

/// PC/SC transport wrapping a connected ISO 7816-4 smart card.
pub struct PcscTransport {
    pub(crate) serial: String,
    /// The connected PC/SC card handle.
    pub card: pcsc::Card,
    /// Firmware type determined during the SELECT AID exchange.
    pub firmware_type: FirmwareType,
    /// Raw response bytes from the SELECT AID command.
    pub select_resp: Vec<u8>,
    _session: MutexGuard<'static, ()>,
}

impl PcscTransport {
    /// Open the rescue channel using the default Rescue AID.
    pub fn open() -> Result<Self, PFError> {
        Self::open_with_aid(RESCUE_AID)
    }

    /// Open the rescue channel using a custom AID.
    pub fn open_with_aid(aid: &[u8]) -> Result<Self, PFError> {
        let session = session_guard();
        let ctx = Context::establish(Scope::User).map_err(|e| {
            log::error!("Failed to establish PCSC context: {}", e);
            PFError::Pcsc(e)
        })?;

        let readers = ordered_readers(&ctx)?;
        if readers.is_empty() {
            log::info!("No Smart Card Reader found");
            return Err(PFError::NoDevice);
        }
        let expected = active_device();
        let mut last_error = None;
        for reader in readers {
            let reader_name = reader.to_string_lossy();
            let card = match ctx.connect(reader.as_c_str(), ShareMode::Shared, Protocols::ANY) {
                Ok(card) => card,
                Err(error) => {
                    last_error = Some(error.to_string());
                    continue;
                }
            };
            let identity = match probe_device_identity(&card) {
                Ok(Some(identity)) => identity,
                Ok(None) => continue,
                Err(error) => {
                    log::debug!("Could not identify PC/SC reader {reader_name}: {error}");
                    last_error = Some(error);
                    continue;
                }
            };
            if expected.as_ref().is_some_and(|key| key != &identity)
                || (aid != RESCUE_AID && identity.firmware_type != FirmwareType::RSKey)
            {
                continue;
            }

            let rx = match select_aid(&card, aid) {
                Ok(response) if response.ends_with(&SW_SUCCESS) => response,
                Ok(_) => continue,
                Err(error) => {
                    last_error = Some(error);
                    continue;
                }
            };
            log::info!(
                "Selected {:?} on PC/SC reader {reader_name}",
                identity.firmware_type
            );
            return Ok(Self {
                _session: session,
                card,
                serial: identity.serial,
                firmware_type: identity.firmware_type,
                select_resp: rx,
            });
        }

        let detail = last_error
            .map(|error| format!(" Last reader error: {error}."))
            .unwrap_or_default();
        Err(PFError::Device(format!(
            "No supported reader exposes the requested applet.{detail}"
        )))
    }

    pub fn transmit<'a>(&self, apdu: &[u8], rx_buf: &'a mut [u8]) -> Result<&'a [u8], PFError> {
        self.card.transmit(apdu, rx_buf).map_err(PFError::Pcsc)
    }
}

/// Discover applet-capable keys without opening their FIDO HID interface.
pub(crate) fn discover_keys() -> Result<Vec<KeyIdentity>, PFError> {
    let _guard = session_guard();
    let ctx = match Context::establish(Scope::User) {
        Ok(ctx) => ctx,
        Err(error) => {
            log::debug!("PC/SC inventory unavailable: {error}");
            return Ok(Vec::new());
        }
    };
    let mut keys = Vec::new();
    for reader in ordered_readers(&ctx)? {
        let Ok(mut card) = ctx.connect(&reader, ShareMode::Shared, Protocols::ANY) else {
            continue;
        };
        let identity = match card.transaction() {
            Ok(transaction) => probe_device_identity(&transaction),
            Err(error) => Err(error.to_string()),
        };
        if let Ok(Some(identity)) = identity {
            keys.push(identity);
        }
        if let Err((_, error)) = card.disconnect(pcsc::Disposition::LeaveCard) {
            log::debug!("Inventory disconnect: {error}");
        }
    }
    Ok(keys)
}

/// Caller owns the session guard until all PIN/MSE commands have finished.
pub(crate) fn open_ctap_card(
    firmware: &FirmwareType,
    expected: Option<&KeyIdentity>,
) -> Result<Option<(pcsc::Card, KeyIdentity)>, PFError> {
    let ctx = Context::establish(Scope::User)?;
    for reader in ordered_readers(&ctx)? {
        let Ok(mut card) = ctx.connect(&reader, ShareMode::Shared, Protocols::ANY) else {
            continue;
        };
        let identity = match card.transaction() {
            Ok(transaction) => probe_device_identity(&transaction),
            Err(error) => Err(error.to_string()),
        };
        if let Ok(Some(identity)) = identity
            && &identity.firmware_type == firmware
            && expected.is_none_or(|key| key == &identity)
        {
            // Older RS-Key firmware exposes Management but has no CCID FIDO AID.
            let available = {
                let transaction = card.transaction()?;
                super::ctap_ccid::select_fido(&transaction, firmware)?
            };
            if available {
                return Ok(Some((card, identity)));
            }
        }
        if let Err((_, error)) = card.disconnect(pcsc::Disposition::LeaveCard) {
            log::debug!("Discovery disconnect: {error}");
        }
    }
    Ok(None)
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
