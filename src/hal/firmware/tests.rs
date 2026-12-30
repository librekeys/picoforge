// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::{picoboot::Bulk, *};
use std::{
    io::{Read, Write},
    net::TcpStream,
    path::PathBuf,
    time::Duration,
};

struct MismatchedFlash;

impl Bulk for MismatchedFlash {
    fn send(&mut self, bytes: &[u8]) -> Result<usize> {
        if bytes.len() == 32 {
            assert!(
                matches!(bytes[8], 1 | 6 | 0x84),
                "unexpected modifying command"
            );
        }
        Ok(bytes.len())
    }

    fn receive(&mut self, bytes: &mut [u8]) -> Result<usize> {
        Ok(if bytes.len() == 1 { 0 } else { bytes.len() })
    }
}

#[test]
fn readback_must_match_before_provisioning() {
    let image = Image::parse(String::new(), &image::fixture()).unwrap();
    let mut boot = Boot::connect(MismatchedFlash).unwrap();
    assert_eq!(boot.verify(&image), Err(Error::FlashMismatch(image::BASE)));
}

#[test]
fn release_requires_stable_immutable_metadata() {
    for (tag, immutable, allowed) in [
        ("v0.5.0", true, true),
        ("v0.5.0", false, false),
        ("v1.2.3/other", true, false),
    ] {
        let manifest = serde_json::json!({"tag_name":tag,"immutable":immutable,"draft":false,"prerelease":false,"assets":[]});
        let release: Release = serde_json::from_value(manifest).unwrap();
        assert_eq!(release.validate().is_ok(), allowed);
    }
}

struct Emulator {
    socket: TcpStream,
    sequence: u32,
}

impl Emulator {
    fn connect(port: u16) -> Self {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(12)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(12)))
            .unwrap();
        socket.set_nodelay(true).unwrap();
        let mut request = [0; 40];
        request[..4].copy_from_slice(&[1, 17, 128, 3]);
        request[8..15].copy_from_slice(b"rsk-emu");
        socket.write_all(&request).unwrap();
        let mut reply = [0; 320];
        socket.read_exact(&mut reply).unwrap();
        assert_eq!(&reply[..8], &[1, 17, 0, 3, 0, 0, 0, 0]);
        assert_eq!(&reply[264..272], b"rsk-emu\0");
        assert_eq!(&reply[308..312], &[0x2e, 0x8a, 0, 15]);
        let mut link = Self {
            socket,
            sequence: 0,
        };
        for setup in [[0, 9, 1, 0, 0, 0, 0, 0], [0x41, 0x41, 0, 0, 1, 0, 0, 0]] {
            link.submit(0, false, 0, setup, &[]).unwrap();
        }
        link
    }

    fn submit(
        &mut self,
        ep: u8,
        input: bool,
        len: usize,
        setup: [u8; 8],
        data: &[u8],
    ) -> Result<usize> {
        self.sequence += 1;
        let mut request = [0; 48];
        request[3] = 1;
        request[4..8].copy_from_slice(&self.sequence.to_be_bytes());
        request[15] = u8::from(input);
        request[19] = ep;
        request[24..28].copy_from_slice(&(len as u32).to_be_bytes());
        request[40..].copy_from_slice(&setup);
        self.socket.write_all(&request).unwrap();
        self.socket.write_all(data).unwrap();
        let mut reply = [0; 48];
        self.socket
            .read_exact(&mut reply)
            .map_err(|e| Error::Usb(format!("USB/IP {} ep {ep}: {e}", self.sequence)))?;
        let status = i32::from_be_bytes(reply[20..24].try_into().unwrap());
        if status != 0 {
            return Err(Error::Usb(format!(
                "USB/IP request {} ep {ep} failed: {status}",
                self.sequence
            )));
        }
        Ok(u32::from_be_bytes(reply[24..28].try_into().unwrap()) as usize)
    }
}

impl Bulk for Emulator {
    fn send(&mut self, bytes: &[u8]) -> Result<usize> {
        self.submit(3, false, bytes.len(), [0; 8], bytes)
    }

    fn receive(&mut self, bytes: &mut [u8]) -> Result<usize> {
        let len = self.submit(4, true, bytes.len(), [0; 8], &[])?;
        self.socket
            .read_exact(&mut bytes[..len])
            .map_err(|e| Error::Usb(e.to_string()))?;
        Ok(len)
    }
}

#[test]
fn picoem_provisioning() {
    let Ok(port) = std::env::var("PICOFORGE_DISPOSABLE_PICOEM_PORT") else {
        return;
    };
    let key = PathBuf::from(std::env::var_os("PICOFORGE_TEST_PEM").unwrap());
    let path = PathBuf::from(std::env::var_os("PICOFORGE_TEST_UF2").unwrap());
    let unsigned = Image::local(&path).unwrap();
    let image = unsigned.sign(&key, None).unwrap();
    let mut boot = Boot::connect(Emulator::connect(port.parse().unwrap())).unwrap();
    let state = boot.inspect().unwrap();
    assert_eq!(state.chip, 0x0100554d454b5352);
    state.check_image(&image).unwrap();
    let replay = std::env::var_os("PICOFORGE_TEST_JOURNAL").is_some();
    if let Some(path) = std::env::var_os("PICOFORGE_TEST_EXPORT") {
        image.save_signed(&PathBuf::from(path)).unwrap();
    }
    match std::env::var("PICOFORGE_EMULATOR_ACTION").as_deref() {
        Ok("flash") => {
            boot.flash(&image).unwrap();
            if replay {
                Checkpoint::save(state.chip, &image, state.stage(), true).unwrap();
            }
            boot.reboot().unwrap();
            eprintln!("Signed flash and readback passed");
        }
        Ok(action @ ("rejection-test" | "wrong-signer")) => {
            assert!(state.enabled());
            let unsigned = if action == "wrong-signer" {
                let other = k256::ecdsa::SigningKey::from_slice(&[3; 32]).unwrap();
                let mut wrong = unsigned;
                wrong.seal(&other, None).unwrap();
                wrong
            } else {
                unsigned
            };
            assert!(state.check_image(&unsigned).is_err());
            boot.flash(&unsigned).unwrap();
            boot.reboot().unwrap();
        }
        Ok(action @ ("trust" | "harden" | "enforce")) => {
            let installed = boot.installed_image().unwrap().unwrap();
            assert_eq!(installed.digest(), image.digest());
            if replay {
                let record = Checkpoint::load(state.chip).unwrap().unwrap();
                assert!(record.matches(&state, &installed));
                assert!(!record.matches(&state, &unsigned));
                let mut other = state.clone();
                other.chip ^= 1;
                assert!(!record.matches(&other, &installed));
            }
            let stage = match action {
                "trust" => Stage::Trust,
                "harden" => Stage::Harden,
                _ => Stage::Enforce,
            };
            let updated = boot.provision(&state, &image, stage).unwrap();
            if replay {
                Checkpoint::save(updated.chip, &image, updated.stage(), true).unwrap();
            }
            eprintln!("Verified {stage:?}");
        }
        Ok("check") => {
            assert!(state.enabled());
            if replay {
                assert!(
                    Checkpoint::load(state.chip)
                        .unwrap()
                        .unwrap()
                        .matches(&state, &boot.installed_image().unwrap().unwrap())
                );
            }
            let mut other = state.clone();
            other.chip ^= 1;
            assert!(boot.require(&other).is_err());
            boot.verify(&image).unwrap();
            assert!(state.check_image(&unsigned).is_err());
        }
        _ => eprintln!("{state:?}"),
    }
}

#[test]
fn signed_recovery_round_trip() {
    let key = k256::ecdsa::SigningKey::from_slice(&[2; 32]).unwrap();
    for rollback in [None, Some(1)] {
        let mut image = Image::parse(String::new(), &image::fixture()).unwrap();
        image.seal(&key, rollback).unwrap();
        let path = std::env::temp_dir().join(format!("pf-{}-{rollback:?}.uf2", std::process::id()));
        image.save_signed(&path).unwrap();
        let mut data = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let restored = Image::parse(String::new(), &data).unwrap();
        assert_eq!(restored.digest(), image.digest());
        assert_eq!(restored.signer(), image.signer());
        for pos in [
            32,
            100,
            512 + 32 + 132,
            1024 + 32 + 30,
            1024 + 32 + 120,
            1024 + 32 + 255,
        ] {
            data[pos] ^= 1;
            assert!(Image::parse(String::new(), &data).is_err());
            data[pos] ^= 1;
        }
    }
}

#[test]
fn release_download() {
    if std::env::var_os("PICOFORGE_TEST_RELEASE").is_none() {
        return;
    }
    let release = Release::latest().unwrap();
    for (variant, mb) in [("default", 4), ("2mb", 2), ("16mb", 16), ("romu", 2)] {
        let image = release.download(variant).unwrap();
        assert_eq!(image.capacity, mb << 20);
    }
}
