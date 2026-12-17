//! Just enough ZIP for `.shapr`: stored and deflated entries, read through the central directory. Big projects
//! (a workspace over 4 GiB) use the ZIP64 extension: sizes and offsets that don't fit 32 bits live in an extra field.

use std::io::{Read, Seek, SeekFrom, Write};

use crate::{Error, Result};

fn u16le(b: &[u8], at: usize) -> Result<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or(Error::Zip("truncated"))
}
fn u32le(b: &[u8], at: usize) -> Result<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or(Error::Zip("truncated"))
}
fn u64le(b: &[u8], at: usize) -> Result<u64> {
    let s = b.get(at..at + 8).ok_or(Error::Zip("truncated"))?;
    Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}
fn index(v: u64) -> Result<usize> {
    usize::try_from(v).map_err(|_| Error::Zip("too big for this device"))
}
const FULL: u32 = 0xFFFF_FFFF;

/// The ZIP64 extra field's values for the 32-bit fields that hold the 0xFFFFFFFF marker, in its fixed order
/// (uncompressed size, compressed size, local header offset).
fn zip64_fields(extra: &[u8], marked: [bool; 3]) -> Result<[Option<u64>; 3]> {
    let mut at = 0;
    while at + 4 <= extra.len() {
        let (id, len) = (u16le(extra, at)?, u16le(extra, at + 2)? as usize);
        if id == 1 {
            let mut out = [None; 3];
            let mut p = at + 4;
            for (slot, &m) in out.iter_mut().zip(&marked) {
                if m {
                    *slot = Some(u64le(extra, p)?);
                    p += 8;
                }
            }
            return Ok(out);
        }
        at += 4 + len;
    }
    Ok([None; 3])
}

/// One file in the archive: where its data is.
struct Entry {
    name: String,
    method: u16,
    start: u64,
    packed: u64,
    size: u64,
}

/// A stretch of the file.
fn bytes_at(f: &mut (impl Read + Seek), at: u64, len: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    f.seek(SeekFrom::Start(at))?;
    f.by_ref().take(len as u64).read_to_end(&mut out)?;
    if out.len() == len { Ok(out) } else { Err(Error::Zip("truncated")) }
}

fn entries(f: &mut (impl Read + Seek)) -> Result<Vec<Entry>> {
    let len = f.seek(SeekFrom::End(0))?;
    // End of central directory: the last "PK\5\6" within the final 64 KiB + 22 bytes.
    let from = len.saturating_sub(65_557);
    let tail = bytes_at(f, from, index(len - from)?)?;
    let eocd = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| tail.get(i..i + 4) == Some(b"PK\x05\x06"))
        .ok_or(Error::Zip("not a zip file"))?;
    let mut count = u64::from(u16le(&tail, eocd + 10)?);
    let mut at = u64::from(u32le(&tail, eocd + 16)?);
    // A ZIP64 end record, found through the locator just before the classic one, holds the real count and offset.
    let locator = from + eocd as u64;
    if locator >= 20
        && let Ok(l) = bytes_at(f, locator - 20, 20)
        && l.starts_with(b"PK\x06\x07")
        && let Ok(rec) = bytes_at(f, u64le(&l, 8)?, 56)
        && rec.starts_with(b"PK\x06\x06")
    {
        count = u64le(&rec, 32)?;
        at = u64le(&rec, 48)?;
    }
    let mut out = Vec::new();
    for _ in 0..count {
        let h = bytes_at(f, at, 46)?;
        if !h.starts_with(b"PK\x01\x02") {
            return Err(Error::Zip("bad central directory"));
        }
        let method = u16le(&h, 10)?;
        let (csize32, usize32, local32) = (u32le(&h, 20)?, u32le(&h, 24)?, u32le(&h, 42)?);
        let (nlen, xlen, clen) = (u16le(&h, 28)? as usize, u16le(&h, 30)? as usize, u64::from(u16le(&h, 32)?));
        let more = bytes_at(f, at + 46, nlen + xlen)?;
        let (name, extra) = more.split_at(nlen);
        let [size, packed, local] = zip64_fields(extra, [usize32 == FULL, csize32 == FULL, local32 == FULL])?;
        let local = local.unwrap_or(u64::from(local32));
        at += 46 + more.len() as u64 + clen;
        let lh = bytes_at(f, local, 30)?;
        if !lh.starts_with(b"PK\x03\x04") {
            return Err(Error::Zip("bad local header"));
        }
        let start = local + 30 + u64::from(u16le(&lh, 26)?) + u64::from(u16le(&lh, 28)?);
        let packed = packed.unwrap_or(u64::from(csize32));
        if start.checked_add(packed).is_none_or(|end| end > len) {
            return Err(Error::Zip("truncated entry"));
        }
        out.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            method,
            start,
            packed,
            size: size.unwrap_or(u64::from(usize32)),
        });
    }
    Ok(out)
}

/// Unpacks one entry into `to`, a piece at a time.
fn unpack(f: &mut (impl Read + Seek), e: &Entry, to: &mut impl Write) -> Result<()> {
    f.seek(SeekFrom::Start(e.start))?;
    let mut left = f.by_ref().take(e.packed);
    match e.method {
        0 => {
            std::io::copy(&mut left, to)?;
            Ok(())
        }
        8 => {
            use miniz_oxide::inflate::stream::{InflateState, inflate};
            use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};
            let bad = Error::Zip("bad deflate data");
            let mut state = InflateState::new_boxed(DataFormat::Raw);
            let (mut packed, mut plain) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
            let (mut have, mut used, mut made) = (0, 0, 0u64);
            loop {
                if used == have {
                    (have, used) = (left.read(&mut packed)?, 0);
                }
                let r = inflate(&mut state, packed.get(used..have).unwrap_or_default(), &mut plain, MZFlush::None);
                used += r.bytes_consumed;
                made += r.bytes_written as u64;
                if made > e.size.max(1) {
                    return Err(bad);
                }
                to.write_all(plain.get(..r.bytes_written).unwrap_or_default())?;
                match r.status {
                    Ok(MZStatus::StreamEnd) => return Ok(()),
                    // Out of input, or of room for output: round again, unless neither moved.
                    Ok(_) | Err(MZError::Buf) if r.bytes_consumed + r.bytes_written > 0 || used == have && left.limit() > 0 => {}
                    _ => return Err(bad),
                }
            }
        }
        _ => Err(Error::Zip("unsupported compression")),
    }
}

/// Unpacks the entry with this name into `to`; false when there is none.
pub fn extract(f: &mut (impl Read + Seek), name: &str, to: &mut impl Write) -> Result<bool> {
    let all = entries(f)?;
    match all.iter().rfind(|e| e.name == name) {
        Some(e) => unpack(f, e, to).map(|()| true),
        None => Ok(false),
    }
}

/// Entries as (name, contents).
pub fn read(b: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut f = std::io::Cursor::new(b);
    entries(&mut f)?
        .into_iter()
        .map(|e| {
            let mut data = Vec::new();
            unpack(&mut f, &e, &mut data)?;
            Ok((e.name, data))
        })
        .collect()
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = !0u32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

/// A deflated archive of the entries, in order. Sizes or offsets past 32 bits switch that entry (and the end
/// record) to ZIP64.
pub fn write(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let crc = crc32(data);
        let offset = out.len() as u64;
        let big = data.len() as u64 >= FULL as u64 || packed.len() as u64 >= FULL as u64 || offset >= FULL as u64;
        let fit = |v: u64| if big { FULL } else { v as u32 };
        let head = |sig: &[u8], central: bool| {
            let mut extra = Vec::new();
            if big {
                extra.extend_from_slice(&1u16.to_le_bytes());
                extra.extend_from_slice(&(if central { 24u16 } else { 16 }).to_le_bytes());
                extra.extend_from_slice(&(data.len() as u64).to_le_bytes());
                extra.extend_from_slice(&(packed.len() as u64).to_le_bytes());
                if central {
                    extra.extend_from_slice(&offset.to_le_bytes());
                }
            }
            let version: u16 = if big { 45 } else { 20 };
            let mut h = Vec::new();
            h.extend_from_slice(sig);
            if central {
                h.extend_from_slice(&version.to_le_bytes()); // made by
            }
            h.extend_from_slice(&version.to_le_bytes()); // needed
            h.extend_from_slice(&0u16.to_le_bytes()); // flags
            h.extend_from_slice(&8u16.to_le_bytes()); // deflate
            h.extend_from_slice(&0u16.to_le_bytes()); // time
            h.extend_from_slice(&0x21u16.to_le_bytes()); // date 1980-01-01
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&fit(packed.len() as u64).to_le_bytes());
            h.extend_from_slice(&fit(data.len() as u64).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&(extra.len() as u16).to_le_bytes());
            if central {
                h.extend_from_slice(&0u16.to_le_bytes()); // comment
                h.extend_from_slice(&0u16.to_le_bytes()); // disk
                h.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
                h.extend_from_slice(&0u32.to_le_bytes()); // external attrs
                h.extend_from_slice(&fit(offset).to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h.extend_from_slice(&extra);
            h
        };
        out.extend_from_slice(&head(b"PK\x03\x04", false));
        out.extend_from_slice(&packed);
        central.extend_from_slice(&head(b"PK\x01\x02", true));
    }
    let cd_offset = out.len() as u64;
    let n = entries.len() as u64;
    out.extend_from_slice(&central);
    let big = cd_offset >= FULL as u64 || central.len() as u64 >= FULL as u64;
    if big {
        let rec = out.len() as u64;
        out.extend_from_slice(b"PK\x06\x06");
        out.extend_from_slice(&44u64.to_le_bytes()); // size of the rest of this record
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&[0; 8]); // this disk, the directory's disk
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&(central.len() as u64).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(b"PK\x06\x07");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&rec.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
    }
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(n as u16).to_le_bytes());
    out.extend_from_slice(&(n as u16).to_le_bytes());
    out.extend_from_slice(&(if big { FULL } else { central.len() as u32 }).to_le_bytes());
    out.extend_from_slice(&(if big { FULL } else { cd_offset as u32 }).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip() {
        let a = b"hello hello hello hello".to_vec();
        let z = super::write(&[("workspace", &a), (".metadata", b"{}")]);
        let back = super::read(&z).unwrap_or_default();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0], ("workspace".to_string(), a));
        assert_eq!(super::crc32(b"123456789"), 0xCBF4_3926);

        // Unpacked in pieces, from anything that can be read: several pieces long, and one that packs to next to nothing.
        let noise: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let z = super::write(&[("workspace", &noise), ("flat", &vec![7; 5_000_000])]);
        let mut f = std::io::Cursor::new(&z);
        for (name, want) in [("workspace", &noise), ("flat", &vec![7; 5_000_000])] {
            let mut out = Vec::new();
            assert!(super::extract(&mut f, name, &mut out).is_ok_and(|found| found));
            assert!(out == *want, "{name}");
        }
        assert!(super::extract(&mut f, "other", &mut Vec::new()).is_ok_and(|found| !found));
        // Cut short, or damaged inside: an error, not half a project.
        assert!(super::extract(&mut std::io::Cursor::new(&z[..z.len() / 2]), "workspace", &mut Vec::new()).is_err());
        let mut hurt = z.clone();
        hurt[1000..1400].fill(0xFF);
        assert!(super::read(&hurt).is_err());
    }

    /// A ZIP64 entry (sizes and offset in the extra field, a ZIP64 end record) reads back.
    #[test]
    fn reads_zip64() {
        let a = b"zip64 zip64 zip64".to_vec();
        let packed = miniz_oxide::deflate::compress_to_vec(&a, 6);
        let mut z = Vec::new();
        let mut extra = Vec::new();
        for v in [a.len() as u64, packed.len() as u64] {
            extra.extend_from_slice(&v.to_le_bytes());
        }
        let field = |with_offset: bool| {
            let mut f = vec![1, 0, if with_offset { 24 } else { 16 }, 0];
            f.extend_from_slice(&extra);
            if with_offset {
                f.extend_from_slice(&0u64.to_le_bytes());
            }
            f
        };
        let header = |sig: &[u8], central: bool| {
            let f = field(central);
            let mut h = sig.to_vec();
            if central {
                h.extend_from_slice(&45u16.to_le_bytes());
            }
            h.extend_from_slice(&[45, 0, 0, 0, 8, 0, 0, 0, 0x21, 0]);
            h.extend_from_slice(&super::crc32(&a).to_le_bytes());
            h.extend_from_slice(&[0xFF; 8]);
            h.extend_from_slice(&9u16.to_le_bytes());
            h.extend_from_slice(&(f.len() as u16).to_le_bytes());
            if central {
                h.extend_from_slice(&[0; 10]);
                h.extend_from_slice(&[0xFF; 4]);
            }
            h.extend_from_slice(b"workspace");
            h.extend_from_slice(&f);
            h
        };
        z.extend_from_slice(&header(b"PK\x03\x04", false));
        z.extend_from_slice(&packed);
        let cd = z.len() as u64;
        let central = header(b"PK\x01\x02", true);
        z.extend_from_slice(&central);
        let rec = z.len() as u64;
        z.extend_from_slice(b"PK\x06\x06");
        z.extend_from_slice(&44u64.to_le_bytes());
        z.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&1u64.to_le_bytes());
        z.extend_from_slice(&1u64.to_le_bytes());
        z.extend_from_slice(&(central.len() as u64).to_le_bytes());
        z.extend_from_slice(&cd.to_le_bytes());
        z.extend_from_slice(b"PK\x06\x07\0\0\0\0");
        z.extend_from_slice(&rec.to_le_bytes());
        z.extend_from_slice(&1u32.to_le_bytes());
        z.extend_from_slice(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        z.extend_from_slice(&[0xFF; 8]);
        z.extend_from_slice(&[0, 0]);
        let back = super::read(&z).unwrap_or_default();
        assert_eq!(back, vec![("workspace".to_string(), a)]);
    }
}
