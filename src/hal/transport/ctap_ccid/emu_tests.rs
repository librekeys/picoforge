// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::hal::fido::{list_credentials, ops::FidoOperations};
use crate::hal::transport::{
    ctap::CtapIo,
    fido::{CTAPHID_CBOR, read_response},
};
use serde_cbor_2::{Value, to_vec};
use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};

struct Emulator {
    process: RefCell<Child>,
    stream: RefCell<TcpStream>,
    approvals: Cell<usize>,
    pin_requests: Cell<usize>,
    deny: Cell<bool>,
    delay: Cell<Duration>,
}

impl Drop for Emulator {
    fn drop(&mut self) {
        let child = self.process.get_mut();
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Emulator {
    fn start(port_flag: &str) -> Self {
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let mut child =
            Command::new(std::env::var_os("RSK_EMU").expect("set RSK_EMU to the rsk-emu binary"))
                .args([
                    "raw",
                    "--touch",
                    if port_flag == "--ccid-port" {
                        "--fido-port"
                    } else {
                        "--ccid-port"
                    },
                    "0",
                    port_flag,
                    &addr.port().to_string(),
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
        let mut log = BufReader::new(child.stderr.take().unwrap());
        let mut line = String::new();
        while !line.contains(&addr.to_string()) {
            assert_ne!(log.read_line(&mut line).unwrap(), 0, "{line}");
        }
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut log, &mut std::io::sink());
        });
        let stream = TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        Self {
            process: RefCell::new(child),
            stream: RefCell::new(stream),
            approvals: Cell::new(0),
            pin_requests: Cell::new(0),
            deny: Cell::new(false),
            delay: Cell::new(Duration::ZERO),
        }
    }

    fn ccid() -> Self {
        let emu = Self::start("--ccid-port");
        emu.exchange(0x62, &[]);
        assert!(
            select_fido_with(&FirmwareType::RSKey, |apdu| Ok(emu.exchange(0x6f, apdu))).unwrap()
        );
        emu
    }

    fn exchange(&self, kind: u8, apdu: &[u8]) -> Vec<u8> {
        let mut stream = self.stream.borrow_mut();
        let mut request = vec![0];
        request.extend((10 + apdu.len() as u32).to_be_bytes());
        request.push(kind);
        request.extend((apdu.len() as u32).to_le_bytes());
        request.extend([0; 5]);
        request.extend(apdu);
        stream.write_all(&request).unwrap();
        let mut answered = false;
        loop {
            let mut size = [0; 4];
            stream.read_exact(&mut size).unwrap();
            let size = u32::from_be_bytes(size) as usize;
            assert!((10..=RX_BUFFER + 10).contains(&size));
            let mut frame = vec![0; size];
            stream.read_exact(&mut frame).unwrap();
            if frame[7] & 0x80 == 0 {
                assert_eq!(frame[7], 0);
                return frame.split_off(10);
            }
            if !answered {
                answered = true;
                self.approvals.set(self.approvals.get() + 1);
                std::thread::sleep(self.delay.take());
                let mut child = self.process.borrow_mut();
                let input = child.stdin.as_mut().unwrap();
                input
                    .write_all(if self.deny.get() { b"d\n" } else { b"\n" })
                    .unwrap();
            }
        }
    }

    fn register(&self, site: &str) {
        use Value::{Array, Bool, Bytes, Integer, Map, Text};
        let request = Map([
            (Integer(1), Bytes(vec![1; 32])),
            (
                Integer(2),
                Map([(Text("id".into()), Text(site.into()))].into()),
            ),
            (
                Integer(3),
                Map([
                    (Text("id".into()), Bytes(vec![1])),
                    (Text("name".into()), Text("test".into())),
                ]
                .into()),
            ),
            (
                Integer(4),
                Array(vec![Map([
                    (Text("alg".into()), Integer(-7)),
                    (Text("type".into()), Text("public-key".into())),
                ]
                .into())]),
            ),
            (Integer(7), Map([(Text("rk".into()), Bool(true))].into())),
        ]
        .into());
        let mut payload = vec![1];
        payload.extend(to_vec(&request).unwrap());
        self.send_cbor(CTAPHID_CBOR, &payload).unwrap();
    }
}

impl CtapIo for Emulator {
    fn send_raw_with_timeout(
        &self,
        command: u8,
        payload: &[u8],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, PFError> {
        assert_eq!(command, CTAPHID_CBOR);
        if payload.first() == Some(&6) {
            self.pin_requests.set(self.pin_requests.get() + 1);
        }
        exchange_with(payload, timeout_ms, |apdu| Ok(self.exchange(0x6f, apdu)))
    }
}

#[test]
#[ignore = "needs RSK_EMU; runs an isolated, in-memory RS-Key over loopback"]
fn native_openpgp_restoration_clears_admin_verification() {
    use crate::hal::{applets::openpgp, rescue::constants::RESCUE_AID, transport::pcsc};

    let emu = Emulator::ccid();
    let select = |aid: &[u8]| {
        let command = Apdu::write(CLA_ISO, INS_SELECT, 4, 0, aid);
        emu.exchange(0x6f, &command.encode()).ends_with(&[0x90, 0])
    };
    let read = || {
        response_with(
            Apdu::read(CLA_ISO, 0xca, 0, 0x6e, &[]),
            Instant::now() + Duration::from_secs(2),
            |command| Ok(emu.exchange(0x6f, command)),
        )
    };
    assert!(select(openpgp::OPENPGP_AID));
    let initial = read().unwrap();
    assert!(initial.len() > 256);
    assert!(select(RESCUE_AID));
    assert!(read().is_err());
    assert!(pcsc::restore_applet(&FirmwareType::RSKey, false, select));
    assert_eq!(read().unwrap(), initial);

    let verify = |pin: &[u8]| {
        let command = Apdu::write(CLA_ISO, 0x20, 0, openpgp::PW3, pin);
        emu.exchange(0x6f, &command.encode())
    };
    assert_eq!(verify(openpgp::DEFAULT_PW3.as_bytes()), [0x90, 0]);
    assert!(select(openpgp::OPENPGP_AID));
    assert_eq!(verify(&[]), [0x90, 0]);
    assert!(pcsc::restore_applet(&FirmwareType::RSKey, true, select));
    assert_eq!(verify(&[]), [0x63, 0xc3]);
    assert_eq!(read().unwrap(), initial);
}

#[test]
#[ignore = "needs RSK_EMU; runs an isolated, in-memory RS-Key over loopback"]
fn native_ccid_consent() {
    let emu = Emulator::ccid();
    emu.register("first.example");
    emu.register("second.example");
    let pin = "Emu-test-5762";
    emu.set_pin(pin).unwrap();
    emu.pin_requests.set(0);
    assert!(matches!(
        crate::hal::fido::config_token(&emu, "invalid-test-pin"),
        Err(PFError::Ctap(0x31))
    ));
    assert_eq!(
        emu.pin_requests.get(),
        2,
        "one key agreement and one PIN request"
    );
    emu.deny.set(true);
    assert!(matches!(
        list_credentials(&emu, pin),
        Err(PFError::Ctap(0x27))
    ));
    emu.deny.set(false);
    emu.approvals.set(0);
    emu.pin_requests.set(0);
    emu.delay.set(Duration::from_millis(5100));
    let (sender, events) = async_channel::bounded(8);
    let credentials = ctap::with_progress(sender, ctap::Cancel::default(), || {
        list_credentials(&emu, pin)
    })
    .unwrap();
    let mut sites: Vec<_> = credentials.iter().map(|c| c.rp_id.as_str()).collect();
    sites.sort_unstable();
    assert_eq!(sites, ["first.example", "second.example"]);
    assert_eq!(emu.approvals.get(), 1);
    assert_eq!(emu.pin_requests.get(), 2);
    assert_eq!(events.try_recv().unwrap(), Progress::CheckDevice);
    assert_eq!(events.try_recv().unwrap(), Progress::Processing);
    let id = &credentials[0].credential_id;
    let descriptor = Value::Map(
        [
            (Value::Text("type".into()), Value::Text("public-key".into())),
            (
                Value::Text("id".into()),
                Value::Bytes(hex::decode(id).unwrap()),
            ),
        ]
        .into(),
    );
    emu.credential_management_delete_credential(pin, descriptor)
        .unwrap();
    assert_eq!(emu.pin_requests.get(), 4);
    let new_pin = "Emu-test-8129";
    emu.change_pin(pin, new_pin).unwrap();
    let remaining = list_credentials(&emu, new_pin).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_ne!(remaining[0].credential_id, *id);
}

#[test]
#[ignore = "needs RSK_EMU; uses the Native CTAPHID loopback endpoint"]
fn native_hid_cancel_and_timeout() {
    let emu = Emulator::start("--fido-port");
    let mut socket = &*emu.stream.borrow();
    let mut writer = socket;
    let mut send = |cid: u32, command: u8, payload: &[u8]| {
        let mut report = [0; 64];
        report[..4].copy_from_slice(&cid.to_be_bytes());
        report[4] = command;
        report[6] = payload.len() as u8;
        report[7..7 + payload.len()].copy_from_slice(payload);
        writer.write_all(&report).unwrap();
    };
    send(u32::MAX, 0x86, b"testinit");
    let mut init = [0; 64];
    socket.read_exact(&mut init).unwrap();
    assert_eq!(&init[7..15], b"testinit");
    let cid = u32::from_be_bytes(init[15..19].try_into().unwrap());
    send(cid, CTAPHID_CBOR, &[0x0b]);
    let (sender, events) = async_channel::bounded(8);
    let cancel = ctap::Cancel::default();
    let mut cancels = 0;
    let result = ctap::with_progress(sender, cancel.clone(), || {
        read_response(
            cid,
            CTAPHID_CBOR,
            5000,
            |report, _| {
                if events.try_recv() == Ok(Progress::TouchRequired) {
                    cancel.request();
                }
                socket.read_exact(report).unwrap();
                Ok(report.len())
            },
            || {
                cancels += 1;
                send(cid, 0x91, &[]);
                Ok(())
            },
        )
    })
    .unwrap();
    assert_eq!(cancels, 1);
    assert_eq!(result, [0x2d]);
    drop(emu.process.borrow_mut().stdin.take());
    send(cid, CTAPHID_CBOR, &[0x0b]);
    let timeout = read_response(
        cid,
        CTAPHID_CBOR,
        5000,
        |report, _| {
            socket.read_exact(report).unwrap();
            Ok(report.len())
        },
        || unreachable!(),
    )
    .unwrap();
    assert_eq!(timeout, [0x2f]);
}
