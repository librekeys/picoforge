// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::{Error, Fingerprint, Result, sha256};
use k256::{
    SecretKey,
    ecdsa::{
        Signature, SigningKey, VerifyingKey,
        signature::hazmat::{PrehashSigner, PrehashVerifier},
    },
};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use zeroize::Zeroizing;

pub const BASE: u32 = 0x1000_0000;
pub const MAX_FILE: u64 = 8 * 1024 * 1024;
const BLOCK_START: u32 = 0xffff_ded3;
const BLOCK_END: u32 = 0xab12_3579;
const IMAGE_TYPE: u32 = 0x1021_0142;

#[derive(Clone)]
pub(super) struct Segment {
    pub address: u32,
    pub bytes: Vec<u8>,
}

impl Segment {
    pub fn end(&self) -> u32 {
        self.address + self.bytes.len() as u32
    }
}

#[derive(Clone)]
pub struct Image {
    pub(super) segments: Vec<Segment>,
    pub name: String,
    pub is_local: bool,
    pub source_hash: Fingerprint,
    pub capacity: u32,
    pub(super) signer: Option<Fingerprint>,
    pub(super) rollback: Option<u32>,
    first: u32,
    table: usize,
    store: u32,
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed-size field"),
    )
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub(super) fn table_address(code: &[u8]) -> Result<Option<u32>> {
    if code.iter().all(|&byte| byte == 0xff) {
        return Ok(None);
    }
    let first = (0..code.len() - 19)
        .step_by(4)
        .find(|&i| word(code, i) == BLOCK_START)
        .ok_or(Error::UnsafeLayout)?;
    let address = (BASE + first as u32).wrapping_add(word(code, first + 12));
    if !address.is_multiple_of(4) || !(BASE..=BASE + 0x1000000 - 140).contains(&address) {
        return Err(Error::UnsafeLayout);
    }
    Ok(Some(address))
}

pub(super) fn capacity(metadata: &[u8]) -> Result<u32> {
    if metadata.len() < 140
        || word(metadata, 0) != BLOCK_START
        || word(metadata, 4) != 0x0200_120a
        || &metadata[29..44] != b"RS-Key Firmware"
        || word(metadata, 12) >> 26 != 0x3f
        || word(metadata, 44) >> 26 != 3
        || &metadata[61..73] != b"RS-Key Store"
        || word(metadata, 84) != 0x0100_0247
        || word(metadata, 88) != 23
        || word(metadata, 92) != 0x94b
        || sha256(&metadata[..92]) != metadata[96..128]
        || word(metadata, 128) != 0x1fff
        || word(metadata, 136) != BLOCK_END
    {
        return Err(Error::UnsafeLayout);
    }
    let firmware = word(metadata, 12);
    let storage = word(metadata, 44);
    let offset = (storage & 0x1fff) * 4096;
    let capacity = match (((storage >> 13) & 0x1fff) + 1, offset) {
        (0x200, 0x100000) => 2 << 20,
        (0x400, 0x280000) => 4 << 20,
        (0xfff, 0xe7f000) => 16 << 20,
        _ => return Err(Error::UnsafeLayout),
    };
    if firmware & 0x1fff != 0 || (((firmware >> 13) & 0x1fff) + 1) * 4096 != offset {
        return Err(Error::UnsafeLayout);
    }
    Ok(capacity)
}

#[cfg(test)]
pub(super) fn fixture() -> Vec<u8> {
    sparse_fixture(&[BASE, BASE + 0x1000])
}

#[cfg(test)]
fn sparse_fixture(addresses: &[u32]) -> Vec<u8> {
    let mut data = vec![0u8; 512 * addresses.len()];
    let tail = *addresses.last().unwrap();
    for (i, &addr) in addresses.iter().enumerate() {
        let block = &mut data[512 * i..512 * (i + 1)];
        block[..32].copy_from_slice(&words(&[
            0x0a32_4655,
            0x9e5d_5157,
            0x2000,
            addr,
            256,
            i as u32,
            addresses.len() as u32,
            0xe48b_ff59,
        ]));
        block[508..].copy_from_slice(&0x0ab1_6f30u32.to_le_bytes());
    }
    data[32..60].copy_from_slice(&words(&[
        0x20010000,
        BASE + 101,
        BLOCK_START,
        IMAGE_TYPE,
        0x1ff,
        tail - BASE - 8,
        BLOCK_END,
    ]));
    let table = &mut data[(addresses.len() - 1) * 512 + 32..];
    table[..16].copy_from_slice(&words(&[BLOCK_START, 0x0200_120a, 0xcc008000, 0xfc4fe000]));
    table[29..44].copy_from_slice(b"RS-Key Firmware");
    table[44..48].copy_from_slice(&0x0c7f_e280u32.to_le_bytes());
    table[61..73].copy_from_slice(b"RS-Key Store");
    table[84..96].copy_from_slice(&words(&[0x0100_0247, 23, 0x94b]));
    let hash = sha256(&table[..92]);
    table[96..128].copy_from_slice(&hash);
    table[128..140].copy_from_slice(&words(&[0x1fff, (BASE + 8).wrapping_sub(tail), BLOCK_END]));
    data
}

#[cfg(test)]
#[test]
fn malformed_uf2_is_rejected_before_signing() {
    let bytes = fixture();
    assert!(Image::parse(String::new(), &bytes).is_ok());
    for index in [
        0, 4, 8, 12, 16, 20, 24, 28, 40, 44, 48, 52, 56, 508, 524, 532, 544, 588, 640, 676, 1020,
    ] {
        let mut bad = bytes.clone();
        bad[index] ^= 1;
        assert!(Image::parse(String::new(), &bad).is_err(), "offset {index}");
    }
    for len in [0, 1, 512, 1023] {
        assert!(Image::parse(String::new(), &bytes[..len]).is_err());
    }
}

#[cfg(test)]
#[test]
fn three_region_signature_preserves_the_sparse_load_map() {
    let addresses = [BASE, BASE + 0x2000, BASE + 0x5000];
    let mut image = Image::parse(String::new(), &sparse_fixture(&addresses)).unwrap();
    let key = SigningKey::from(SecretKey::from_slice(&[1; 32]).unwrap());
    image.seal(&key, None).unwrap();
    let block = &image.segments[2].bytes[256..];
    assert_eq!(word(block, 28), 0x0300_0a06);
    for (i, address) in addresses.into_iter().enumerate() {
        assert_eq!(word(block, 36 + 12 * i), address);
        assert_eq!(word(block, 40 + 12 * i), 256);
    }
    let mut unaligned = addresses;
    unaligned[1] += 256;
    assert!(Image::parse(String::new(), &sparse_fixture(&unaligned)).is_err());
}

#[cfg(test)]
#[test]
fn signature_covers_both_regions_and_the_linked_metadata() {
    let key = SigningKey::from(SecretKey::from_slice(&[1; 32]).unwrap());
    let mut image = Image::parse(String::new(), &fixture()).unwrap();
    image.seal(&key, Some(1)).unwrap();
    let first = &image.segments[0].bytes;
    let tail = &image.segments[1].bytes;
    assert_eq!(first[12], 0x7e);
    assert_eq!(word(tail, 132), 256);
    let block = &tail[256..];
    assert_eq!(word(block, 16), 0x004e_0001);
    assert_eq!(word(block, 76), 20);
    assert_eq!(word(block, 80), 0x0100_2109);
    assert_eq!(sha256(&block[84..148]), image.signer.unwrap());
    let signature = Signature::from_slice(&block[148..212]).unwrap();
    let mut signed = [first.as_slice(), &tail[..256], &block[..80]].concat();
    key.verifying_key()
        .verify_prehash(&sha256(&signed), &signature)
        .unwrap();
    for index in [120, 280, 513] {
        signed[index] ^= 1;
        assert!(
            key.verifying_key()
                .verify_prehash(&sha256(&signed), &signature)
                .is_err()
        );
        signed[index] ^= 1;
    }
    assert!(image.seal(&key, None).is_err());
}
fn read_file(path: &Path, limit: u64) -> Result<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::new());
    let file = File::open(path).map_err(|e| Error::File(e.to_string()))?;
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::File(e.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(Error::File(format!("> {limit} B")));
    }
    Ok(bytes)
}

pub fn generate_key(path: &Path) -> Result<Fingerprint> {
    let mut seed = Zeroizing::new([0u8; 32]);
    SystemRandom::new()
        .fill(&mut *seed)
        .map_err(|_| Error::KeyCreation(Some("RNG".into())))?;
    let key = SecretKey::from_slice(&*seed).map_err(|_| Error::KeyCreation(None))?;
    let pem = key
        .to_sec1_pem(Default::default())
        .map_err(|_| Error::KeyCreation(Some("PEM".into())))?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| Error::File(e.to_string()))?;
    file.write_all(pem.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| Error::KeyCreation(Some(e.to_string())))?;
    let fingerprint = key_fingerprint(&SigningKey::from(key));
    let saved = load_key(path).map_err(|_| Error::KeyCreation(None))?;
    if key_fingerprint(&saved) != fingerprint {
        return Err(Error::KeyCreation(None));
    }
    Ok(fingerprint)
}

fn load_key(path: &Path) -> Result<SigningKey> {
    let bytes = read_file(path, 4096)?;
    let pem = std::str::from_utf8(&bytes).map_err(|_| Error::InvalidPem)?;
    SecretKey::from_pem(pem)
        .map(SigningKey::from)
        .map_err(|_| Error::InvalidPem)
}

fn key_fingerprint(key: &SigningKey) -> Fingerprint {
    sha256(&key.verifying_key().to_sec1_point(false).as_bytes()[1..])
}

impl Image {
    #[cfg(test)]
    pub(crate) fn example() -> Self {
        let mut image = Self::parse("rs-key-v0.5.0-strict-up.uf2".into(), &fixture()).unwrap();
        image.signer = Some([0xab; 32]);
        image
    }

    pub fn local(path: &Path) -> Result<Self> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|name| {
                name.len() <= 128
                    && !name.chars().any(|c| {
                        c.is_control()
                            || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
            })
            .ok_or(Error::InvalidImage)?;
        let mut image = Self::parse(name.into(), &read_file(path, MAX_FILE)?)?;
        image.is_local = true;
        Ok(image)
    }

    pub(super) fn parse(name: String, data: &[u8]) -> Result<Self> {
        if data.is_empty() || data.len() as u64 > MAX_FILE || !data.len().is_multiple_of(512) {
            return Err(Error::InvalidImage);
        }
        let mut segments: Vec<Segment> = Vec::new();
        for (index, block) in data.as_chunks::<512>().0.iter().enumerate() {
            let address = word(block, 12);
            if word(block, 0) != 0x0a32_4655
                || word(block, 4) != 0x9e5d_5157
                || word(block, 508) != 0x0ab1_6f30
                || word(block, 8) != 0x2000
                || word(block, 28) != 0xe48b_ff59
                || word(block, 16) != 256
                || word(block, 20) as usize != index
                || word(block, 24) as usize != data.len() / 512
                || !(BASE..BASE + 0x100_0000).contains(&address)
                || !address.is_multiple_of(256)
            {
                return Err(Error::InvalidImage);
            }
            match segments.last_mut() {
                Some(s) if address == s.end() => s.bytes.extend_from_slice(&block[32..288]),
                Some(s) if address < s.end() => {
                    return Err(Error::InvalidImage);
                }
                _ => segments.push(Segment {
                    address,
                    bytes: block[32..288].to_vec(),
                }),
            }
        }
        Self::from_segments(name, segments, sha256(data))
    }

    fn from_segments(
        name: String,
        segments: Vec<Segment>,
        source_hash: Fingerprint,
    ) -> Result<Self> {
        if !(2..=3).contains(&segments.len()) {
            return Err(Error::InvalidImage);
        }
        let start = &segments[0];
        let tail = &segments[segments.len() - 1];
        if start.address != BASE
            || segments.windows(2).any(|pair| {
                !pair[1].address.is_multiple_of(4096)
                    || pair[0].end().next_multiple_of(4096) > pair[1].address
            })
        {
            return Err(Error::InvalidImage);
        }
        let code = &start.bytes;
        let first_offset = (0..code.len().min(4096) - 19)
            .step_by(4)
            .find(|&i| word(code, i) == BLOCK_START)
            .ok_or(Error::InvalidImage)?;
        let first = BASE + first_offset as u32;
        let header = &code[first_offset..];
        let kind = word(header, 4);
        if !(kind == IMAGE_TYPE || kind == (IMAGE_TYPE & !255 | 0x7e))
            || word(header, 8) != 0x1ff
            || word(header, 16) != BLOCK_END
            || word(code, 4) & 1 == 0
            || !(BASE..start.end()).contains(&word(code, 4))
        {
            return Err(Error::InvalidImage);
        }
        let table_address = first.wrapping_add(word(header, 12));
        let table = table_address.wrapping_sub(tail.address) as usize;
        let metadata = tail
            .bytes
            .get(table..)
            .filter(|b| b.len() >= 140)
            .ok_or(Error::InvalidImage)?;
        if !table.is_multiple_of(4) {
            return Err(Error::InvalidImage);
        }
        let capacity = capacity(metadata)?;
        let store = BASE + (word(metadata, 44) & 0x1fff) * 4096;
        if tail.end().next_multiple_of(4096) > store {
            return Err(Error::UnsafeLayout);
        }
        let next = table_address.wrapping_add(word(metadata, 132));
        let mut image = Self {
            name,
            is_local: false,
            segments,
            source_hash,
            capacity,
            first,
            table,
            store,
            signer: None,
            rollback: None,
        };
        if next != first {
            image.verify_signature(next, kind)?;
        } else if kind != IMAGE_TYPE {
            return Err(Error::InvalidImage);
        }
        Ok(image)
    }

    pub fn digest(&self) -> Fingerprint {
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        for region in &self.segments {
            hash.update(&region.address.to_le_bytes());
            hash.update(&(region.bytes.len() as u32).to_le_bytes());
            hash.update(&region.bytes);
        }
        hash.finish().as_ref().try_into().expect("SHA-256")
    }

    fn verify_signature(&mut self, address: u32, kind: u32) -> Result<()> {
        let tail = self.segments.last_mut().ok_or(Error::InvalidImage)?;
        if address.checked_add(256) != Some(tail.end())
            || address < tail.address
            || ((address - tail.address) as usize) < self.table + 140
        {
            return Err(Error::Signature);
        }
        let block = tail.bytes.split_off((address - tail.address) as usize);
        let rollback = (kind != IMAGE_TYPE).then(|| word(&block, 16) & 0xffff);
        let (metadata, digest) = self.signing_data(rollback)?;
        let offset = metadata.len();
        let mut point = [4; 65];
        point[1..].copy_from_slice(&block[offset + 4..offset + 68]);
        let key = VerifyingKey::from_sec1_bytes(&point).map_err(|_| Error::Signature)?;
        let signature = Signature::from_slice(&block[offset + 68..offset + 132])
            .map_err(|_| Error::Signature)?;
        key.verify_prehash(&digest, &signature)
            .map_err(|_| Error::Signature)?;
        self.attach_signature(metadata, &key, signature, rollback);
        if !self
            .segments
            .last()
            .is_some_and(|s| s.bytes.ends_with(&block))
        {
            return Err(Error::Signature);
        }
        Ok(())
    }

    pub(super) fn installed(
        first: &[u8],
        table: u32,
        metadata: &[u8],
        mut read: impl FnMut(u32, usize) -> Result<Vec<u8>>,
    ) -> Result<Option<Self>> {
        let address = table.wrapping_add(word(metadata, 132));
        let start = first
            .as_chunks::<4>()
            .0
            .iter()
            .position(|v| *v == BLOCK_START.to_le_bytes())
            .ok_or(Error::UnsafeLayout)?;
        if address == BASE + start as u32 * 4 {
            return Ok(None);
        }
        let limit = BASE + (word(metadata, 44) & 0x1fff) * 4096;
        if !(table + 140..=limit - 256).contains(&address) || !address.is_multiple_of(256) {
            return Err(Error::Signature);
        }
        let block = read(address, 256)?;
        let map = if word(&block, 8) == 0x0200_0448 {
            44
        } else {
            28
        };
        let count = (word(&block, map) >> 24) as usize;
        if !(2..=3).contains(&count) {
            return Err(Error::Signature);
        }
        let mut segments = Vec::new();
        let mut end = BASE;
        let mut remaining = MAX_FILE as usize / 2;
        for index in 0..count {
            let base = word(&block, map + 8 + 12 * index);
            let len = word(&block, map + 12 + 12 * index) as usize;
            if base < end
                || !base.is_multiple_of(4096)
                || len == 0
                || !len.is_multiple_of(256)
                || len > remaining
                || base > address
                || len > (address - base) as usize
            {
                return Err(Error::Signature);
            }
            remaining -= len;
            end = base + len as u32;
            let mut bytes = read(base, len)?;
            if index + 1 == count {
                if end != address {
                    return Err(Error::Signature);
                }
                bytes.extend_from_slice(&block);
            }
            segments.push(Segment {
                address: base,
                bytes,
            });
        }
        let image = Self::from_segments(String::new(), segments, [0; 32])?;
        image.signer.ok_or(Error::Signature)?;
        Ok(Some(image))
    }

    pub fn signer(&self) -> Option<Fingerprint> {
        self.signer
    }

    pub fn save_signed(&self, path: &Path) -> Result<()> {
        if self.signer.is_none() {
            return Err(Error::TrustedSignatureRequired);
        }
        let mut output = std::io::BufWriter::new(
            File::create_new(path).map_err(|e| Error::File(e.to_string()))?,
        );
        let count = self
            .segments
            .iter()
            .map(|s| s.bytes.len() / 256)
            .sum::<usize>() as u32;
        let mut index = 0;
        for segment in &self.segments {
            for (page, bytes) in segment.bytes.as_chunks::<256>().0.iter().enumerate() {
                let mut block = [0; 512];
                let address = segment.address + page as u32 * 256;
                block[..32].copy_from_slice(&words(&[
                    0x0a32_4655,
                    0x9e5d_5157,
                    0x2000,
                    address,
                    256,
                    index,
                    count,
                    0xe48b_ff59,
                ]));
                block[32..288].copy_from_slice(bytes);
                block[508..].copy_from_slice(&0x0ab1_6f30u32.to_le_bytes());
                output
                    .write_all(&block)
                    .map_err(|e| Error::File(e.to_string()))?;
                index += 1;
            }
        }
        output
            .flush()
            .and_then(|_| output.get_ref().sync_all())
            .map_err(|e| Error::File(e.to_string()))
    }

    pub fn sign(&self, path: &Path, rollback: Option<u32>) -> Result<Self> {
        let key = load_key(path)?;
        let mut signed = self.clone();
        signed.seal(&key, rollback)?;
        Ok(signed)
    }

    pub(super) fn seal(&mut self, key: &SigningKey, rollback: Option<u32>) -> Result<()> {
        let (metadata, digest) = self.signing_data(rollback)?;
        let signature: Signature = key.sign_prehash(&digest).map_err(|_| Error::Signature)?;
        key.verifying_key()
            .verify_prehash(&digest, &signature)
            .map_err(|_| Error::Signature)?;
        self.attach_signature(metadata, key.verifying_key(), signature, rollback);
        Ok(())
    }

    fn signing_data(&mut self, rollback: Option<u32>) -> Result<(Vec<u8>, Fingerprint)> {
        let region_count = self.segments.len() as u32;
        let tail = self.segments.len() - 1;
        let address = self.segments[tail].end();
        if self.signer.is_some() || address + 256 > self.store || rollback.is_some_and(|v| v > 47) {
            return Err(Error::Signature);
        }
        let mut block = vec![BLOCK_START, IMAGE_TYPE | 0x0800_0000];
        if let Some(version) = rollback {
            block.extend([0x0200_0448, 0, 0x004e_0000 | version, 0x51]);
            self.segments[0].bytes[(self.first - BASE) as usize + 4] = 0x7e;
        }
        let code = &self.segments[0].bytes;
        block.extend([0x203, BASE, 0x344, word(code, 4), word(code, 0)]);
        let map = address + block.len() as u32 * 4;
        let map_words = 1 + 3 * region_count;
        block.push((region_count << 24) | (map_words << 8) | 0x06);
        for segment in &self.segments {
            block.extend([
                segment.address.wrapping_sub(map),
                segment.address,
                segment.bytes.len() as u32,
            ]);
        }
        block.extend([0x0100_0247, block.len() as u32 + 2]);
        let link = address - (self.segments[tail].address + self.table as u32);
        self.segments[tail].bytes[self.table + 132..self.table + 136]
            .copy_from_slice(&link.to_le_bytes());
        let metadata = words(&block);
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        for segment in &self.segments {
            hash.update(&segment.bytes);
        }
        hash.update(&metadata);
        Ok((
            metadata,
            hash.finish().as_ref().try_into().expect("SHA-256"),
        ))
    }

    fn attach_signature(
        &mut self,
        mut metadata: Vec<u8>,
        key: &VerifyingKey,
        signature: Signature,
        rollback: Option<u32>,
    ) {
        let tail = self.segments.len() - 1;
        let address = self.segments[tail].end();
        metadata.extend(0x0100_2109u32.to_le_bytes());
        metadata.extend(&key.to_sec1_point(false).as_bytes()[1..]);
        metadata.extend(signature.to_bytes());
        let count = metadata.len() as u32 / 4 - 1;
        metadata.extend(words(&[
            (count << 8) | 0xff,
            self.first.wrapping_sub(address),
            BLOCK_END,
        ]));
        metadata.resize(256, 0);
        self.segments[tail].bytes.extend(metadata);
        self.signer = Some(sha256(&key.to_sec1_point(false).as_bytes()[1..]));
        self.rollback = rollback;
    }
}
