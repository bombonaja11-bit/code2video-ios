//! Parser ZIP minimal (central directory) tanpa dependency.
//! Swift yang mengekstrak isi entry: method 0 (stored) disalin langsung,
//! method 8 (deflate mentah) di-inflate pakai Compression framework Apple.

fn u16le(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*d.get(o)?, *d.get(o + 1)?]))
}
fn u32le(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *d.get(o)?,
        *d.get(o + 1)?,
        *d.get(o + 2)?,
        *d.get(o + 3)?,
    ]))
}
fn u64le(d: &[u8], o: usize) -> Option<u64> {
    let mut b = [0u8; 8];
    b.copy_from_slice(d.get(o..o + 8)?);
    Some(u64::from_le_bytes(b))
}

/// Extra field ZIP64 (0x0001): nilai 64-bit untuk field yang 0xFFFFFFFF,
/// urutan: ukuran asli, ukuran kompres, offset local header, disk.
fn zip64_values(extra: &[u8], need: [bool; 3]) -> [Option<u64>; 3] {
    let mut out = [None, None, None];
    let mut i = 0usize;
    while i + 4 <= extra.len() {
        let tag = u16le(extra, i).unwrap_or(0);
        let len = u16le(extra, i + 2).unwrap_or(0) as usize;
        let data = match extra.get(i + 4..i + 4 + len) {
            Some(d) => d,
            None => break,
        };
        if tag == 0x0001 {
            let mut j = 0usize;
            for k in 0..3 {
                if need[k] {
                    out[k] = u64le(data, j);
                    j += 8;
                }
            }
        }
        i += 4 + len;
    }
    out
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Kembalikan JSON array entry:
/// [{"name":..,"method":8,"compressedSize":..,"size":..,"dataOffset":..}]
/// atau string "ERR:<pesan>".
pub fn zip_entries_json(d: &[u8]) -> String {
    if d.len() < 22 {
        return "ERR:file terlalu kecil, bukan ZIP".into();
    }
    // Cari End Of Central Directory dari belakang (komentar maks 64KB).
    let start = d.len().saturating_sub(22 + 65536);
    let mut eocd = None;
    let mut i = d.len() - 22;
    loop {
        if u32le(d, i) == Some(0x0605_4b50) {
            eocd = Some(i);
            break;
        }
        if i == start {
            break;
        }
        i -= 1;
    }
    let eocd = match eocd {
        Some(v) => v,
        None => return "ERR:central directory ZIP tidak ditemukan".into(),
    };
    let mut count = match u16le(d, eocd + 10) {
        Some(v) => v as u64,
        None => return "ERR:ZIP rusak".into(),
    };
    let mut off = match u32le(d, eocd + 16) {
        Some(v) => v as u64,
        None => return "ERR:ZIP rusak".into(),
    };
    // ZIP64: EOCD64 locator (20 byte) tepat sebelum EOCD biasa.
    if (count == 0xffff || off == 0xffff_ffff)
        && eocd >= 20
        && u32le(d, eocd - 20) == Some(0x0706_4b50)
    {
        if let Some(eocd64) = u64le(d, eocd - 20 + 8).map(|v| v as usize) {
            if u32le(d, eocd64) == Some(0x0606_4b50) {
                if let Some(c) = u64le(d, eocd64 + 32) {
                    count = c;
                }
                if let Some(o) = u64le(d, eocd64 + 48) {
                    off = o;
                }
            }
        }
    }
    let count = count as usize;
    let mut off = off as usize;
    let mut out = String::from("[");
    for n in 0..count {
        if u32le(d, off) != Some(0x0201_4b50) {
            return "ERR:central directory ZIP rusak".into();
        }
        let flags = u16le(d, off + 8).unwrap_or(0);
        if flags & 0x1 != 0 {
            return "ERR:ZIP terenkripsi/password belum didukung; buat ZIP tanpa password".into();
        }
        let method = u16le(d, off + 10).unwrap_or(0);
        let mut csize = u32le(d, off + 20).unwrap_or(0) as u64;
        let mut usize_ = u32le(d, off + 24).unwrap_or(0) as u64;
        let nlen = u16le(d, off + 28).unwrap_or(0) as usize;
        let elen = u16le(d, off + 30).unwrap_or(0) as usize;
        let clen = u16le(d, off + 32).unwrap_or(0) as usize;
        let mut lho = u32le(d, off + 42).unwrap_or(0) as u64;
        let name_bytes = match d.get(off + 46..off + 46 + nlen) {
            Some(b) => b,
            None => return "ERR:ZIP rusak".into(),
        };
        // Path Windows memakai backslash; normalkan ke '/'.
        let name = String::from_utf8_lossy(name_bytes)
            .replace('\\', "/");
        if usize_ == 0xffff_ffff || csize == 0xffff_ffff || lho == 0xffff_ffff {
            let extra = d.get(off + 46 + nlen..off + 46 + nlen + elen)
                .unwrap_or(&[]);
            let vals = zip64_values(extra, [
                usize_ == 0xffff_ffff,
                csize == 0xffff_ffff,
                lho == 0xffff_ffff,
            ]);
            if let Some(v) = vals[0] { usize_ = v; }
            if let Some(v) = vals[1] { csize = v; }
            if let Some(v) = vals[2] { lho = v; }
        }
        let lho = lho as usize;
        // Offset data = local header + nama + extra di local header.
        if u32le(d, lho) != Some(0x0403_4b50) {
            return "ERR:local header ZIP rusak".into();
        }
        let lnlen = u16le(d, lho + 26).unwrap_or(0) as usize;
        let lelen = u16le(d, lho + 28).unwrap_or(0) as usize;
        let data_offset = lho + 30 + lnlen + lelen;
        if n > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"name\":\"{}\",\"method\":{},\"compressedSize\":{},\"size\":{},\"dataOffset\":{}}}",
            json_escape(&name),
            method,
            csize,
            usize_,
            data_offset
        ));
        off += 46 + nlen + elen + clen;
    }
    out.push(']');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_zip() -> Vec<u8> {
        make_zip_named(b"a.txt", 0, &[], false)
    }

    fn make_zip_named(name: &[u8], flags: u16, cd_extra: &[u8], zip64: bool) -> Vec<u8> {
        // Satu entry stored isi "hi".
        let mut d = Vec::new();
        let data = b"hi";
        d.extend_from_slice(&0x04034b50u32.to_le_bytes());
        d.extend_from_slice(&20u16.to_le_bytes());
        d.extend_from_slice(&flags.to_le_bytes());
        d.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // method,time,date
        d.extend_from_slice(&0u32.to_le_bytes()); // crc
        let sz = if zip64 { 0xFFFF_FFFFu32 } else { 2 };
        d.extend_from_slice(&sz.to_le_bytes());
        d.extend_from_slice(&sz.to_le_bytes());
        d.extend_from_slice(&(name.len() as u16).to_le_bytes());
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(name);
        d.extend_from_slice(data);
        let cd = d.len();
        d.extend_from_slice(&0x02014b50u32.to_le_bytes());
        d.extend_from_slice(&20u16.to_le_bytes());
        d.extend_from_slice(&20u16.to_le_bytes());
        d.extend_from_slice(&flags.to_le_bytes());
        d.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(&sz.to_le_bytes());
        d.extend_from_slice(&sz.to_le_bytes());
        d.extend_from_slice(&(name.len() as u16).to_le_bytes());
        d.extend_from_slice(&(cd_extra.len() as u16).to_le_bytes());
        d.extend_from_slice(&[0; 6]); // comment,disk,intattr
        d.extend_from_slice(&0u32.to_le_bytes()); // extattr
        d.extend_from_slice(&0u32.to_le_bytes()); // local offset
        d.extend_from_slice(name);
        d.extend_from_slice(cd_extra);
        let cd_size = d.len() - cd;
        d.extend_from_slice(&0x06054b50u32.to_le_bytes());
        d.extend_from_slice(&[0; 4]);
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&(cd_size as u32).to_le_bytes());
        d.extend_from_slice(&(cd as u32).to_le_bytes());
        d.extend_from_slice(&0u16.to_le_bytes());
        d
    }

    #[test]
    fn parses_stored_entry() {
        let j = zip_entries_json(&make_zip());
        assert!(j.contains("\"name\":\"a.txt\""), "{j}");
        assert!(j.contains("\"method\":0"), "{j}");
        assert!(j.contains("\"dataOffset\":35"), "{j}");
    }

    #[test]
    fn backslash_paths_normalized() {
        let j = zip_entries_json(&make_zip_named(br"src\index.ts", 0, &[], false));
        assert!(j.contains("\"name\":\"src/index.ts\""), "{j}");
    }

    #[test]
    fn encrypted_rejected_clearly() {
        let j = zip_entries_json(&make_zip_named(b"a.txt", 1, &[], false));
        assert!(j.starts_with("ERR:") && j.contains("password"), "{j}");
    }

    #[test]
    fn zip64_extra_sizes() {
        // extra 0x0001: size=2, compressed=2 (urutan ZIP64)
        let mut extra = Vec::new();
        extra.extend_from_slice(&0x0001u16.to_le_bytes());
        extra.extend_from_slice(&16u16.to_le_bytes());
        extra.extend_from_slice(&2u64.to_le_bytes());
        extra.extend_from_slice(&2u64.to_le_bytes());
        let j = zip_entries_json(&make_zip_named(b"a.txt", 0, &extra, true));
        assert!(j.contains("\"size\":2"), "{j}");
        assert!(j.contains("\"compressedSize\":2"), "{j}");
    }

    #[test]
    fn rejects_garbage() {
        assert!(zip_entries_json(b"bukan zip sama sekali......").starts_with("ERR:"));
    }
}
