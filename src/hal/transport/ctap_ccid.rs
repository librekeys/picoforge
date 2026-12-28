// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

// Copyright (C) 2026 PicoForge contributors

//! CTAP's ISO 7816 binding over an already-selected PC/SC card.

use std::time::{Duration, Instant};

use super::ctap::{self, Progress};
use crate::error::PFError;
use crate::hal::apdu::{Apdu, CLA_CHAIN, CLA_ISO, INS_GET_RESPONSE, INS_SELECT, StatusWord};
use crate::hal::types::FirmwareType;

#[cfg(test)]
mod emu_tests;

// Windows reserves the FIDO AID and its longer prefixes for WebAuthn.
// This prefix selects the same applet unambiguously on an identified RS-Key.
const FIDO_AID_PREFIX: &[u8] = &[0xA0, 0, 0, 0x06];
const FIDO_AID: &[u8] = &[0xA0, 0, 0, 0x06, 0x47, 0x2F, 0, 1];
const CLA_CTAP: u8 = 0x80;
const INS_CTAP_MSG: u8 = 0x10;
const CHAIN_CHUNK: usize = 255;
// RS-Key builds the complete CTAP reply before ISO response chaining.
const MAX_MESSAGE: usize = 3072;
const RX_BUFFER: usize = 4096;

pub(super) fn select_fido(card: &pcsc::Card, firmware: &FirmwareType) -> Result<bool, PFError> {
    select_fido_with(firmware, |command| transmit(card, command))
}

fn select_fido_with(
    firmware: &FirmwareType,
    mut transmit: impl FnMut(&[u8]) -> Result<Vec<u8>, PFError>,
) -> Result<bool, PFError> {
    let aid = match firmware {
        FirmwareType::RSKey => FIDO_AID_PREFIX,
        FirmwareType::PicoFido => FIDO_AID,
        _ => return Ok(false),
    };
    let command = Apdu::read(CLA_ISO, INS_SELECT, 4, 0, aid);
    let response = transmit(&command.encode())?;
    if *firmware == FirmwareType::PicoFido && response == [0x90, 0] {
        return Ok(true);
    }
    select_supported(response)
}

fn select_supported(response: Vec<u8>) -> Result<bool, PFError> {
    let (body, status) = split_response(response)?;
    if status.0 == 0x6A82 {
        return Ok(false);
    }
    if !status.is_ok() {
        return Err(status.to_error());
    }
    if body != b"U2F_V2" && body != b"FIDO_2_0" {
        return Err(PFError::Device("Unexpected FIDO applet identity".into()));
    }
    Ok(true)
}

pub(super) fn exchange(
    card: &pcsc::Card,
    firmware: &FirmwareType,
    payload: &[u8],
    timeout_ms: i32,
) -> Result<Vec<u8>, PFError> {
    exchange_with(payload, timeout_ms, |command| {
        let response = transmit(card, command)?;
        Ok(ctap_response(firmware, response))
    })
}

fn ctap_response(firmware: &FirmwareType, response: Vec<u8>) -> Vec<u8> {
    match (firmware, response.as_slice()) {
        (FirmwareType::PicoFido, [0x64, code]) if *code != 0 => vec![*code, 0x90, 0],
        _ => response,
    }
}

pub(super) fn transmit(card: &pcsc::Card, command: &[u8]) -> Result<Vec<u8>, PFError> {
    let mut response = [0; RX_BUFFER];
    card.transmit(command, &mut response)
        .map(<[u8]>::to_vec)
        .map_err(|error| match error {
            pcsc::Error::Timeout => PFError::DeviceTimeout,
            pcsc::Error::Cancelled
            | pcsc::Error::CancelledByUser
            | pcsc::Error::SystemCancelled => PFError::Cancelled,
            pcsc::Error::NoSmartcard | pcsc::Error::RemovedCard => PFError::NoDevice,
            other => PFError::Pcsc(other),
        })
}

pub(super) fn exchange_with(
    payload: &[u8],
    timeout_ms: i32,
    mut transmit: impl FnMut(&[u8]) -> Result<Vec<u8>, PFError>,
) -> Result<Vec<u8>, PFError> {
    if payload.is_empty() || payload.len() > MAX_MESSAGE {
        return Err(PFError::Device(format!(
            "CTAP over CCID requires 1..={MAX_MESSAGE} bytes (got {})",
            payload.len()
        )));
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1) as u64);
    let interactive = timeout_ms == ctap::INTERACTIVE_TIMEOUT_MS;
    let mut chunks = payload.chunks(CHAIN_CHUNK).peekable();
    while let Some(chunk) = chunks.next() {
        if Instant::now() >= deadline {
            return Err(PFError::DeviceTimeout);
        }
        if chunks.peek().is_none() {
            if interactive {
                ctap::report(Progress::CheckDevice);
            }
            let result = response_with(
                Apdu::read(CLA_CTAP, INS_CTAP_MSG, 0, 0, chunk),
                deadline,
                transmit,
            );
            if interactive {
                ctap::report(Progress::Processing);
            }
            return result;
        }
        let command = Apdu::write(CLA_CTAP | CLA_CHAIN, INS_CTAP_MSG, 0, 0, chunk);
        let (body, status) = split_response(transmit(&command.encode())?)?;
        if !status.is_ok() {
            return Err(status.to_error());
        }
        if !body.is_empty() {
            return Err(PFError::Device(
                "Unexpected CTAP command-chain response".into(),
            ));
        }
    }
    unreachable!("a nonempty payload has at least one chunk")
}

pub(super) fn response_with(
    mut command: Apdu,
    deadline: Instant,
    mut transmit: impl FnMut(&[u8]) -> Result<Vec<u8>, PFError>,
) -> Result<Vec<u8>, PFError> {
    let mut result = Vec::new();
    let mut corrected_le = false;
    for _ in 0..=MAX_MESSAGE {
        if Instant::now() >= deadline {
            return Err(PFError::DeviceTimeout);
        }
        let (body, status) = split_response(transmit(&command.encode())?)?;
        if let Some(le) = status.wrong_le() {
            if corrected_le || !body.is_empty() {
                return Err(status.to_error());
            }
            corrected_le = true;
            command.le = Some(if le == 0 { 256 } else { u16::from(le) });
            continue;
        }
        if result.len() + body.len() > MAX_MESSAGE {
            return Err(PFError::Device(format!(
                "CTAP over CCID response exceeds {MAX_MESSAGE} bytes"
            )));
        }
        result.extend(body);
        if let Some(le) = status.more_data() {
            command = Apdu::read(0, INS_GET_RESPONSE, 0, 0, &[]);
            command.le = Some(if le == 0 { 256 } else { u16::from(le) });
            corrected_le = false;
        } else if status.is_ok() {
            return Ok(result);
        } else {
            return Err(status.to_error());
        }
    }
    Err(PFError::Device(
        "CTAP over CCID response did not terminate".into(),
    ))
}

fn split_response(mut response: Vec<u8>) -> Result<(Vec<u8>, StatusWord), PFError> {
    let Some(status_at) = response.len().checked_sub(2) else {
        return Err(PFError::Device("Truncated CCID response".into()));
    };
    let status = StatusWord(u16::from_be_bytes([
        response[status_at],
        response[status_at + 1],
    ]));
    response.truncate(status_at);
    Ok((response, status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pico_fido_requires_the_full_aid_and_returns_no_version_string() {
        let selected = select_fido_with(&FirmwareType::PicoFido, |command| {
            assert_eq!(&command[5..13], FIDO_AID);
            Ok(vec![0x90, 0])
        });
        assert!(selected.unwrap());
        assert!(select_fido_with(&FirmwareType::RSKey, |_| Ok(vec![0x90, 0])).is_err());
        for kind in [
            FirmwareType::PicoOpenPgp,
            FirmwareType::PicoHsm,
            FirmwareType::Unknown,
        ] {
            assert!(!select_fido_with(&kind, |_| panic!("unexpected FIDO command")).unwrap());
        }
    }

    #[test]
    fn pico_ctap_error_encoding_is_scoped_to_pico_fido() {
        assert_eq!(
            ctap_response(&FirmwareType::PicoFido, vec![0x64, 0x31]),
            [0x31, 0x90, 0]
        );
        assert_eq!(
            ctap_response(&FirmwareType::RSKey, vec![0x64, 0x31]),
            [0x64, 0x31]
        );
        assert_eq!(
            ctap_response(&FirmwareType::PicoFido, vec![0x64, 0]),
            [0x64, 0]
        );
    }

    #[test]
    fn fido_selection_works_when_windows_reserves_the_fido_aid() {
        let mut commands = Vec::new();
        let selected = select_fido_with(&FirmwareType::RSKey, |command| {
            commands.push(command.to_vec());
            let aid = &command[5..5 + usize::from(command[4])];
            if aid.starts_with(&[0xA0, 0, 0, 6, 0x47]) {
                return Err(PFError::Pcsc(pcsc::Error::NoAccess));
            }
            assert_eq!(aid, &[0xA0, 0, 0, 6]);
            Ok(b"U2F_V2\x90\x00".to_vec())
        });
        assert!(selected.unwrap());
        assert_eq!(commands, [vec![0, 0xA4, 4, 0, 4, 0xA0, 0, 0, 6, 0]]);
    }

    #[test]
    fn absent_fido_applet_allows_legacy_hid_but_security_errors_do_not() {
        assert!(!select_supported(vec![0x6A, 0x82]).unwrap());
        let mut selected = b"FIDO_2_0".to_vec();
        selected.extend([0x90, 0]);
        assert!(select_supported(selected).unwrap());
        assert!(matches!(
            select_supported(vec![0x69, 0x82]),
            Err(PFError::Device(_))
        ));
        assert!(select_supported(vec![0x90]).is_err());
    }

    #[test]
    fn get_info_uses_ctap_apdu_and_assembles_iso_response_pages() {
        let mut commands = Vec::new();
        let response = exchange_with(&[4], 5000, |command| {
            commands.push(command.to_vec());
            Ok(if commands.len() == 1 {
                vec![0, 0xA1, 0x61, 2]
            } else {
                vec![1, 2, 0x90, 0]
            })
        })
        .unwrap();
        assert_eq!(
            commands,
            [vec![0x80, 0x10, 0, 0, 1, 4, 0], vec![0, 0xC0, 0, 0, 2]]
        );
        assert_eq!(response, [0, 0xA1, 1, 2]);
    }

    #[test]
    fn attestation_import_chains_command_without_repeating_the_ctap_byte() {
        let mut payload = vec![0x55; 2200];
        payload[0] = 0x41;
        let mut fragments = Vec::new();
        exchange_with(&payload, 5000, |command| {
            fragments.push(command.to_vec());
            Ok(if command[0] & CLA_CHAIN != 0 {
                vec![0x90, 0]
            } else {
                vec![0, 0x90, 0]
            })
        })
        .unwrap();
        assert!(
            fragments[..fragments.len() - 1]
                .iter()
                .all(|c| c[0] == 0x90 && c.len() == 260)
        );
        assert_eq!(fragments.last().unwrap()[0], 0x80);
        let recovered: Vec<_> = fragments
            .iter()
            .flat_map(|c| c[5..5 + usize::from(c[4])].iter().copied())
            .collect();
        assert_eq!(recovered, payload);
    }

    #[test]
    fn ctap_errors_remain_distinct_from_iso_status_words() {
        assert_eq!(
            exchange_with(&[6], 5000, |_| Ok(vec![0x31, 0x90, 0])).unwrap(),
            [0x31]
        );
        let error = exchange_with(&[6], 5000, |_| Ok(vec![0x69, 0x85])).unwrap_err();
        assert!(error.to_string().contains("Conditions of use"));
    }

    #[test]
    fn failed_chain_stops_before_the_mutating_final_fragment() {
        let mut calls = 0;
        assert!(
            exchange_with(&vec![0x41; 600], 5000, |_| {
                calls += 1;
                Ok(vec![0x69, 0x82])
            })
            .is_err()
        );
        assert_eq!(calls, 1);
    }

    #[test]
    fn rejects_truncated_oversized_and_endless_responses() {
        assert!(exchange_with(&[4], 5000, |_| Ok(vec![0])).is_err());
        assert!(
            exchange_with(&vec![0; MAX_MESSAGE + 1], 5000, |_| panic!(
                "must not transmit"
            ))
            .is_err()
        );
        assert!(exchange_with(&[4], 5000, |_| Ok(vec![0x61, 0])).is_err());
        assert!(exchange_with(&[4], 5000, |_| Ok(vec![0x6C, 0])).is_err());
    }
}
