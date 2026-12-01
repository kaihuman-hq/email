//! Tiny STORE-only (no compression) zip writer with CRC32. Entries are produced one at a
//! time so a response can stream them; `finish` yields the central directory.

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (!(crc & 1)).wrapping_add(1));
        }
    }
    !crc
}

struct Entry {
    name: Vec<u8>,
    crc: u32,
    size: u32,
    offset: u32,
}

#[derive(Default)]
pub struct ZipWriter {
    entries: Vec<Entry>,
    pos: u64,
}

/// DOS time/date for 1980-01-01 00:00 (entries carry no timestamp).
const DOS_DATE: u16 = 0x0021;

impl ZipWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bytes to append for one stored file (local header + data). Sizes are limited to 4 GiB.
    pub fn file(&mut self, name: &str, data: &[u8]) -> Vec<u8> {
        let crc = crc32(data);
        let name = name.as_bytes().to_vec();
        let mut out = Vec::with_capacity(30 + name.len() + data.len());
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend(20u16.to_le_bytes()); // version needed
        out.extend(0x0800u16.to_le_bytes()); // flags: UTF-8 names
        out.extend(0u16.to_le_bytes()); // method: store
        out.extend(0u16.to_le_bytes()); // time
        out.extend(DOS_DATE.to_le_bytes());
        out.extend(crc.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes()); // extra
        out.extend(&name);
        out.extend(data);
        self.entries.push(Entry {
            name,
            crc,
            size: data.len() as u32,
            offset: self.pos as u32,
        });
        self.pos += out.len() as u64;
        out
    }

    /// Central directory + end record; call once after the last file.
    pub fn finish(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        for e in &self.entries {
            out.extend(0x0201_4b50u32.to_le_bytes());
            out.extend(20u16.to_le_bytes()); // made by
            out.extend(20u16.to_le_bytes()); // needed
            out.extend(0x0800u16.to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(DOS_DATE.to_le_bytes());
            out.extend(e.crc.to_le_bytes());
            out.extend(e.size.to_le_bytes());
            out.extend(e.size.to_le_bytes());
            out.extend((e.name.len() as u16).to_le_bytes());
            out.extend([0u8; 8]); // extra, comment, disk, int attrs
            out.extend(0u32.to_le_bytes()); // external attrs
            out.extend(e.offset.to_le_bytes());
            out.extend(&e.name);
        }
        let (n, cd_len) = (self.entries.len() as u16, out.len() as u32);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0u8; 4]); // disk numbers
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(cd_len.to_le_bytes());
        out.extend((self.pos as u32).to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16at(b: &[u8], i: usize) -> usize {
        u16::from_le_bytes([b[i], b[i + 1]]) as usize
    }
    fn u32at(b: &[u8], i: usize) -> usize {
        u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize
    }

    #[test]
    fn crc32_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn central_directory_and_crc_round_trip() {
        let files = [
            ("a.md", "héllo".as_bytes()),
            ("b/c.md", b"" as &[u8]),
            ("d.md", b"xyz"),
        ];
        let mut w = ZipWriter::new();
        let mut buf = Vec::new();
        for (n, d) in files {
            buf.extend(w.file(n, d));
        }
        buf.extend(w.finish());
        let eocd = buf.len() - 22;
        assert_eq!(u32at(&buf, eocd), 0x0605_4b50);
        assert_eq!(u16at(&buf, eocd + 10), 3);
        let (size, mut p) = (u32at(&buf, eocd + 12), u32at(&buf, eocd + 16));
        assert_eq!(p + size, eocd);
        for (n, d) in files {
            assert_eq!(u32at(&buf, p), 0x0201_4b50);
            let (crc, sz, nl) = (
                u32at(&buf, p + 16),
                u32at(&buf, p + 24),
                u16at(&buf, p + 28),
            );
            let off = u32at(&buf, p + 42);
            assert_eq!(&buf[p + 46..p + 46 + nl], n.as_bytes());
            assert_eq!(sz, d.len());
            // local header at `off`, data follows name
            assert_eq!(u32at(&buf, off), 0x0403_4b50);
            let start = off + 30 + u16at(&buf, off + 26) + u16at(&buf, off + 28);
            assert_eq!(&buf[start..start + sz], d);
            assert_eq!(crc as u32, crc32(d));
            p += 46 + nl;
        }
    }
}
