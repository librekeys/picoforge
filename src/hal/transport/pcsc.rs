//! PC/SC transport for the Rescue applet.

use crate::error::PFError;
use crate::hal::{rescue::constants::*, types::FirmwareType};
use pcsc::{Context, Protocols, Scope, ShareMode};
use std::{
    ffi::CString,
    sync::{Mutex, MutexGuard, OnceLock, RwLock},
};

const RESCUE_PRODUCT_FIDO: u8 = 2;
/// Minimum Rescue SELECT payload: MCU, product, version major/minor, and 8-byte chip id; longer payloads are accepted.
const RESCUE_IDENTITY_LEN: usize = 12;
const RESCUE_MCU_CODES: [u8; 5] = [0, 1, 2, 3, 4];

static ACTIVE_DEVICE_SERIAL: OnceLock<RwLock<Option<String>>> = OnceLock::new();
static SESSION: Mutex<()> = Mutex::new(());

pub(crate) fn session_guard() -> MutexGuard<'static, ()> {
    SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Debug, Clone)]
pub(crate) struct PcscDeviceIdentity {
    pub serial: String,
    pub firmware_type: FirmwareType,
}

pub(crate) fn set_active_device_serial(serial: Option<String>) {
    let serial = serial.filter(|value| !value.is_empty() && value != "Unknown");
    *ACTIVE_DEVICE_SERIAL
        .get_or_init(|| RwLock::new(None))
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = serial;
}

pub(crate) fn active_device_serial() -> Option<String> {
    ACTIVE_DEVICE_SERIAL
        .get_or_init(|| RwLock::new(None))
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Probe the firmware-specific Rescue identity response on an already-open PC/SC card.
pub(crate) fn probe_device_identity(
    card: &pcsc::Card,
) -> Result<Option<PcscDeviceIdentity>, String> {
    let response = select_aid(card, RESCUE_AID)?;
    if response.len() < RESCUE_IDENTITY_LEN + 2 || !response.ends_with(&SW_SUCCESS) {
        return Ok(None);
    }
    let data = &response[..RESCUE_IDENTITY_LEN];
    if !RESCUE_MCU_CODES.contains(&data[0])
        || data[1] != RESCUE_PRODUCT_FIDO
        || data[2] == 0
        || data[4..12].iter().all(|byte| *byte == 0)
    {
        return Ok(None);
    }

    let serial = u32::from_be_bytes([data[4] & 0x03, data[5], data[6], data[7]]).to_string();
    // The Yubico-compatible Management AID exists on RS-Key, while PicoFido
    // exposes its management response over CTAPHID instead.
    let firmware_type = if select_aid(card, MANAGEMENT_AID)?.ends_with(&SW_SUCCESS) {
        FirmwareType::RSKey
    } else {
        FirmwareType::PicoFido
    };
    Ok(Some(PcscDeviceIdentity {
        serial,
        firmware_type,
    }))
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
        let expected_serial = active_device_serial();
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
            if expected_serial
                .as_deref()
                .is_some_and(|serial| serial != identity.serial)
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
                firmware_type: identity.firmware_type,
                select_resp: rx,
            });
        }

        let detail = last_error
            .map(|error| format!(" Last reader error: {error}."))
            .unwrap_or_default();
        Err(PFError::Device(format!(
            "No PicoFido or RS-Key reader exposes the requested applet.{detail}"
        )))
    }

    pub fn transmit<'a>(&self, apdu: &[u8], rx_buf: &'a mut [u8]) -> Result<&'a [u8], PFError> {
        self.card.transmit(apdu, rx_buf).map_err(PFError::Pcsc)
    }
}

/// Discover applet-capable keys without opening their FIDO HID interface.
pub(crate) fn discover_keys() -> Result<Vec<PcscDeviceIdentity>, PFError> {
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
pub(crate) fn open_rskey_card() -> Result<Option<(pcsc::Card, String)>, PFError> {
    let ctx = Context::establish(Scope::User)?;
    let expected = active_device_serial();
    for reader in ordered_readers(&ctx)? {
        let Ok(mut card) = ctx.connect(&reader, ShareMode::Shared, Protocols::ANY) else {
            continue;
        };
        let identity = match card.transaction() {
            Ok(transaction) => probe_device_identity(&transaction),
            Err(error) => Err(error.to_string()),
        };
        if let Ok(Some(identity)) = identity
            && identity.firmware_type == FirmwareType::RSKey
            && expected
                .as_deref()
                .is_none_or(|serial| serial == identity.serial)
        {
            // Older RS-Key firmware exposes Management but has no CCID FIDO AID.
            let available = {
                let transaction = card.transaction()?;
                super::ctap_ccid::select_fido(&transaction)?
            };
            if available {
                return Ok(Some((card, identity.serial)));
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
    use super::card_fingerprint;
    use pcsc::State;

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
