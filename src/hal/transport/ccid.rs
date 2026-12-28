// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Persistent PC/SC CCID session for smart-card applets.

// `send_chained` is consumed by the PIV/OpenPGP import stages, not by OATH.
#![allow(dead_code)]

use super::pcsc::{active_device, ordered_readers, probe_device_identity};
use crate::error::PFError;
use crate::hal::apdu::{
    Apdu, CLA_CHAIN, CLA_ISO, INS_GET_RESPONSE, INS_SELECT, INS_SEND_REMAINING, StatusWord,
};
use crate::hal::applets::{oath::OATH_AID, openpgp::OPENPGP_AID, otp::OTP_AID, piv::PIV_AID};
use crate::hal::types::FirmwareType;
use pcsc::{Context, Protocols, Scope, ShareMode};

/// Largest single PC/SC response chunk we read before assembling via GET RESPONSE.
const RX_BUF: usize = 4096;
/// Largest command-data fragment in a chained write (ISO short Lc max).
const CHAIN_CHUNK: usize = 255;

/// An open PC/SC card bound to one applet (selected by AID).
pub struct CcidSession {
    pub(crate) firmware_type: FirmwareType,
    card: pcsc::Card,
    /// The applet's `SELECT` response (FCI / version block), parsed per applet.
    pub select_resp: Vec<u8>,
    _session: std::sync::MutexGuard<'static, ()>,
}

impl CcidSession {
    fn supports_applet(firmware: &FirmwareType, aid: &[u8]) -> bool {
        match aid {
            OATH_AID | OTP_AID => firmware.supports_fido(),
            OPENPGP_AID | PIV_AID => {
                matches!(firmware, FirmwareType::RSKey | FirmwareType::PicoOpenPgp)
            }
            _ => false,
        }
    }

    pub fn open(aid: &[u8]) -> Result<Self, PFError> {
        let session_guard = super::pcsc::session_guard();
        let ctx = Context::establish(Scope::User).map_err(PFError::Pcsc)?;
        let readers = ordered_readers(&ctx)?;
        if readers.is_empty() {
            return Err(PFError::NoDevice);
        }

        let select = Apdu::read(CLA_ISO, INS_SELECT, 0x04, 0x00, aid);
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
                || !Self::supports_applet(&identity.firmware_type, aid)
            {
                continue;
            }

            let mut session = Self {
                firmware_type: identity.firmware_type.clone(),
                _session: session_guard,
                card,
                select_resp: Vec::new(),
            };
            match session.transceive_full(&select) {
                Ok(response) => {
                    session.select_resp = response;
                    log::info!(
                        "Opened {:?} applet on reader {reader_name}",
                        identity.firmware_type
                    );
                    return Ok(session);
                }
                Err(error) => {
                    log::debug!("Applet unavailable on reader {reader_name}: {error}");
                    return Err(error);
                }
            }
        }

        let detail = last_error
            .map(|error| format!(" ({error})"))
            .unwrap_or_default();
        Err(PFError::Device(format!(
            "Applet not available on the selected smart card.{detail}"
        )))
    }

    /// Send one APDU, returning `(response_data, status_word)`.
    pub fn transceive(&self, apdu: &Apdu) -> Result<(Vec<u8>, StatusWord), PFError> {
        let tx = apdu.encode();
        let mut rx = [0u8; RX_BUF];
        let resp = self.card.transmit(&tx, &mut rx).map_err(PFError::Pcsc)?;
        if resp.len() < 2 {
            return Err(PFError::Device("Truncated APDU response".into()));
        }
        let (data, sw) = resp.split_at(resp.len() - 2);
        Ok((
            data.to_vec(),
            StatusWord(u16::from_be_bytes([sw[0], sw[1]])),
        ))
    }

    /// Send an APDU and assemble a full response across `61xx` continuations (GET RESPONSE) with one `6Cxx` retry.
    pub fn transceive_full(&self, apdu: &Apdu) -> Result<Vec<u8>, PFError> {
        self.transceive_paged(apdu, INS_GET_RESPONSE)
    }

    /// Like [`transceive_full`](Self::transceive_full) but fetches `61xx` pages with YKOATH SEND REMAINING (`0xA5`) instead of GET RESPONSE.
    pub fn transceive_oath(&self, apdu: &Apdu) -> Result<Vec<u8>, PFError> {
        self.transceive_paged(apdu, INS_SEND_REMAINING)
    }

    fn transceive_paged(&self, apdu: &Apdu, continue_ins: u8) -> Result<Vec<u8>, PFError> {
        let mut cmd = apdu.clone();
        let mut out = Vec::new();
        loop {
            let (data, sw) = self.transceive(&cmd)?;
            if let Some(n) = sw.wrong_le() {
                // 6Cxx: resend the same command with the corrected Le, no data yet.
                cmd.le = Some(if n == 0 { 256 } else { n as u16 });
                continue;
            }
            out.extend_from_slice(&data);
            if let Some(n) = sw.more_data() {
                cmd = Apdu::read(CLA_ISO, continue_ins, 0, 0, &[]);
                cmd.le = Some(if n == 0 { 256 } else { n as u16 });
                continue;
            }
            if sw.is_ok() {
                return Ok(out);
            }
            return Err(sw.to_error());
        }
    }

    /// Send a command whose data exceeds 255 bytes using ISO command-chaining across APDU fragments.
    pub fn send_chained(&self, apdu: &Apdu) -> Result<Vec<u8>, PFError> {
        if apdu.data.len() <= CHAIN_CHUNK {
            return self.transceive_full(apdu);
        }
        let data = apdu.data.clone();
        let mut i = 0;
        while data.len() - i > CHAIN_CHUNK {
            let frag = Apdu::write(
                apdu.cla | CLA_CHAIN,
                apdu.ins,
                apdu.p1,
                apdu.p2,
                &data[i..i + CHAIN_CHUNK],
            );
            let (_, sw) = self.transceive(&frag)?;
            if !sw.is_ok() {
                return Err(sw.to_error());
            }
            i += CHAIN_CHUNK;
        }
        let last = Apdu {
            cla: apdu.cla,
            ins: apdu.ins,
            p1: apdu.p1,
            p2: apdu.p2,
            data: data[i..].to_vec(),
            le: apdu.le,
        };
        self.transceive_full(&last)
    }
}
