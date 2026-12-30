// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::{Error, Image, Result, image::BASE};
use rusb::{DeviceHandle, GlobalContext, TransferType};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(10);
const SECTOR: usize = 4096;

pub(super) trait Bulk {
    fn send(&mut self, bytes: &[u8]) -> Result<usize>;
    fn receive(&mut self, bytes: &mut [u8]) -> Result<usize>;
}

pub(super) struct Usb {
    handle: DeviceHandle<GlobalContext>,
    input: u8,
    output: u8,
}

fn usb_error(e: rusb::Error) -> Error {
    Error::Usb(e.to_string())
}

impl Usb {
    pub fn open() -> Result<Self> {
        let devices = rusb::devices().map_err(usb_error)?;
        let mut matches = devices.iter().filter(|d| {
            d.device_descriptor()
                .is_ok_and(|desc| (desc.vendor_id(), desc.product_id()) == (0x2e8a, 0x000f))
        });
        let device = matches.next().ok_or(Error::BoardCount)?;
        if matches.next().is_some() {
            return Err(Error::BoardCount);
        }
        let handle = device.open().map_err(usb_error)?;
        let config = device.active_config_descriptor().map_err(usb_error)?;
        for interface in config.interfaces() {
            for descriptor in interface.descriptors() {
                if descriptor.class_code() != 0xff || descriptor.setting_number() != 0 {
                    continue;
                }
                let endpoint = |direction| {
                    descriptor
                        .endpoint_descriptors()
                        .find(|e| {
                            e.transfer_type() == TransferType::Bulk && e.direction() == direction
                        })
                        .map(|e| e.address())
                };
                let (Some(input), Some(output)) = (
                    endpoint(rusb::Direction::In),
                    endpoint(rusb::Direction::Out),
                ) else {
                    continue;
                };
                let number = descriptor.interface_number();
                handle.claim_interface(number).map_err(usb_error)?;
                for ep in [input, output] {
                    handle.clear_halt(ep).map_err(usb_error)?;
                }
                handle
                    .write_control(0x41, 0x41, 0, number.into(), &[], TIMEOUT)
                    .map_err(usb_error)?;
                return Ok(Self {
                    handle,
                    input,
                    output,
                });
            }
        }
        Err(Error::Usb("PICOBOOT".into()))
    }
}

impl Bulk for Usb {
    fn send(&mut self, bytes: &[u8]) -> Result<usize> {
        self.handle
            .write_bulk(self.output, bytes, TIMEOUT)
            .map_err(usb_error)
    }

    fn receive(&mut self, bytes: &mut [u8]) -> Result<usize> {
        self.handle
            .read_bulk(self.input, bytes, TIMEOUT)
            .map_err(usb_error)
    }
}

pub(super) struct Boot<T: Bulk> {
    link: T,
    token: u32,
    rebooted: bool,
}

impl<T: Bulk> Drop for Boot<T> {
    fn drop(&mut self) {
        if !self.rebooted {
            let _ = self.write(1, &[0], &[]);
        }
    }
}

struct Layout {
    first: Vec<u8>,
    address: u32,
    table: Vec<u8>,
}

impl<T: Bulk> Boot<T> {
    pub fn connect(link: T) -> Result<Self> {
        let mut boot = Self {
            link,
            token: 1,
            rebooted: false,
        };
        boot.write(1, &[1], &[])?;
        Ok(boot)
    }

    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        if self.link.send(bytes)? != bytes.len() {
            return Err(Error::Usb("PICOBOOT OUT".into()));
        }
        Ok(())
    }

    fn command(&mut self, id: u8, args: &[u8], len: usize) -> Result<()> {
        let mut packet = [0; 32];
        packet[..4].copy_from_slice(&0x431f_d10bu32.to_le_bytes());
        packet[4..8].copy_from_slice(&self.token.to_le_bytes());
        self.token += 1;
        packet[8] = id;
        packet[9] = args.len() as u8;
        packet[12..16].copy_from_slice(&(len as u32).to_le_bytes());
        packet[16..16 + args.len()].copy_from_slice(args);
        self.send(&packet)
    }

    fn write(&mut self, id: u8, args: &[u8], data: &[u8]) -> Result<()> {
        self.command(id, args, data.len())?;
        if !data.is_empty() {
            self.send(data)?;
        }
        if self.link.receive(&mut [0])? != 0 {
            return Err(Error::Usb("PICOBOOT ACK".into()));
        }
        Ok(())
    }

    fn read(&mut self, id: u8, args: &[u8], len: usize) -> Result<Vec<u8>> {
        self.command(id, args, len)?;
        let mut bytes = vec![0; len];
        if self.link.receive(&mut bytes)? != len {
            return Err(Error::Usb("PICOBOOT IN".into()));
        }
        self.send(&[])?;
        Ok(bytes)
    }

    pub fn otp(&mut self, row: u16, rows: u16, ecc: bool) -> Result<Vec<u8>> {
        self.read(
            0x8c,
            &otp_args(row, rows, ecc),
            rows as usize * if ecc { 2 } else { 4 },
        )
        .map_err(|e| Error::Otp(row, Box::new(e)))
    }

    pub fn program(&mut self, row: u16, data: &[u8], ecc: bool) -> Result<()> {
        let rows = (data.len() / if ecc { 2 } else { 4 }) as u16;
        self.write(0x0d, &otp_args(row, rows, ecc), data)
            .map_err(|e| Error::Otp(row, Box::new(e)))?;
        if self.otp(row, rows, ecc)? != data {
            return Err(Error::OtpMismatch(row));
        }
        Ok(())
    }

    fn exit_xip(&mut self) -> Result<()> {
        self.write(6, &[], &[])
    }

    pub fn flash(&mut self, image: &Image) -> Result<()> {
        for segment in &image.segments {
            for (index, chunk) in segment.bytes.chunks(64 * 1024).enumerate() {
                let address = segment.address + (index * 64 * 1024) as u32;
                self.exit_xip()?;
                self.write(
                    3,
                    &range(address, chunk.len().next_multiple_of(SECTOR)),
                    &[],
                )
                .map_err(|e| Error::Flash(address, Box::new(e)))?;
            }
        }
        self.exit_xip()?;
        for segment in &image.segments {
            for (index, chunk) in segment.bytes.chunks(SECTOR).enumerate() {
                let address = segment.address + (index * SECTOR) as u32;
                self.write(5, &range(address, chunk.len()), chunk)
                    .map_err(|e| Error::Flash(address, Box::new(e)))?;
            }
        }
        self.verify(image)
    }

    pub fn verify(&mut self, image: &Image) -> Result<()> {
        self.exit_xip()?;
        for segment in &image.segments {
            for (index, chunk) in segment.bytes.chunks(SECTOR).enumerate() {
                let address = segment.address + (index * SECTOR) as u32;
                if self.read(0x84, &range(address, chunk.len()), chunk.len())? != chunk {
                    return Err(Error::FlashMismatch(address));
                }
            }
        }
        Ok(())
    }

    pub fn installed_capacity(&mut self) -> Result<Option<u32>> {
        self.layout()?
            .map(|layout| super::image::capacity(&layout.table))
            .transpose()
    }

    pub fn installed_image(&mut self) -> Result<Option<Image>> {
        let Some(Layout {
            first,
            address,
            table,
        }) = self.layout()?
        else {
            return Ok(None);
        };
        super::image::capacity(&table)?;
        Image::installed(&first, address, &table, |base, len| {
            let mut bytes = Vec::with_capacity(len);
            while bytes.len() < len {
                let n = SECTOR.min(len - bytes.len());
                bytes.extend(self.read(0x84, &range(base + bytes.len() as u32, n), n)?);
            }
            Ok(bytes)
        })
    }

    fn layout(&mut self) -> Result<Option<Layout>> {
        self.exit_xip()?;
        let first = self.read(0x84, &range(BASE, SECTOR), SECTOR)?;
        let Some(address) = super::image::table_address(&first)? else {
            return Ok(None);
        };
        let page = address & !255;
        let offset = (address - page) as usize;
        let len = (offset + 140).next_multiple_of(256);
        let table = self.read(0x84, &range(page, len), len)?;
        Ok(Some(Layout {
            first,
            address,
            table: table[offset..].to_vec(),
        }))
    }

    pub fn reboot(&mut self) -> Result<()> {
        let mut args = [0; 16];
        args[0] = 4;
        args[4..8].copy_from_slice(&500u32.to_le_bytes());
        self.write(0x0a, &args, &[])?;
        self.rebooted = true;
        Ok(())
    }
}

fn otp_args(row: u16, count: u16, ecc: bool) -> [u8; 5] {
    let [a, b] = row.to_le_bytes();
    let [c, d] = count.to_le_bytes();
    [a, b, c, d, u8::from(ecc)]
}

fn range(address: u32, len: usize) -> [u8; 8] {
    let mut args = [0; 8];
    args[..4].copy_from_slice(&address.to_le_bytes());
    args[4..].copy_from_slice(&(len as u32).to_le_bytes());
    args
}
