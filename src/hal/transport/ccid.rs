// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Persistent PC/SC CCID session for smart-card applets.

// `send_chained` is consumed by the PIV/OpenPGP import stages, not by OATH.
#![allow(dead_code)]

use super::pcsc::{active_device, cards, session_guard};
use crate::error::PFError;
use crate::hal::apdu::{
    Apdu, CLA_CHAIN, CLA_ISO, INS_GET_RESPONSE, INS_SELECT, INS_SEND_REMAINING, StatusWord,
};
use crate::hal::applets::{oath::OATH_AID, openpgp::OPENPGP_AID, otp::OTP_AID, piv::PIV_AID};
use crate::hal::types::FirmwareType;

/// Largest single PC/SC response chunk we read before assembling via GET RESPONSE.
const RX_BUF: usize = 4096;
/// Largest command-data fragment in a chained write (ISO short Lc max).
const CHAIN_CHUNK: usize = 255;

/// An open PC/SC card bound to one applet (selected by AID).
pub struct CcidSession<'a> {
    pub(crate) firmware_type: FirmwareType,
    card: &'a pcsc::Card,
    /// The applet's `SELECT` response (FCI / version block), parsed per applet.
    pub select_resp: Vec<u8>,
}

impl CcidSession<'_> {
    fn supports_applet(firmware: &FirmwareType, aid: &[u8]) -> bool {
        match aid {
            OATH_AID | OTP_AID => firmware.supports_fido(),
            OPENPGP_AID | PIV_AID => {
                matches!(firmware, FirmwareType::RSKey | FirmwareType::PicoOpenPgp)
            }
            _ => false,
        }
    }

    pub fn with<T>(
        aid: &[u8],
        run: impl FnOnce(&CcidSession<'_>) -> Result<T, PFError>,
    ) -> Result<T, PFError> {
        let _guard = session_guard();
        let select = Apdu::read(CLA_ISO, INS_SELECT, 0x04, 0x00, aid);
        let expected = active_device();
        for mut card in cards()? {
            let Some(mut key) = card.identify() else {
                continue;
            };
            let identity = &key.identity;
            if expected.as_ref().is_some_and(|key| key != identity)
                || !Self::supports_applet(&identity.firmware_type, aid)
            {
                continue;
            }

            let mut session = CcidSession {
                firmware_type: identity.firmware_type.clone(),
                card: key.applet_card(),
                select_resp: Vec::new(),
            };
            session.select_resp = session.transceive_full(&select)?;
            return run(&session);
        }
        Err(PFError::NoDevice)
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
