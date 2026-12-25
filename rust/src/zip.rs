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
    let count = match u16le(d, eocd + 10) {
        Some(v) => v as usize,
        None => return "ERR:ZIP rusak".into(),
    };
    let mut off = match u32le(d, eocd + 16) {
        Some(v) => v as usize,
        None => return "ERR:ZIP rusak".into(),
    };
    let mut out = String::from("[");
    for n in 0..count {
        if u32le(d, off) != Some(0x0201_4b50) {
            return "ERR:central directory ZIP rusak".into();
        }
        let method = u16le(d, off + 10).unwrap_or(0);
        let csize = u32le(d, off + 20).unwrap_or(0);
        let usize_ = u32le(d, off + 24).unwrap_or(0);
        let nlen = u16le(d, off + 28).unwrap_or(0) as usize;
        let elen = u16le(d, off + 30).unwrap_or(0) as usize;
        let clen = u16le(d, off + 32).unwrap_or(0) as usize;
        let lho = u32le(d, off + 42).unwrap_or(0) as usize;
        let name_bytes = match d.get(off + 46..off + 46 + nlen) {
            Some(b) => b,
            None => return "ERR:ZIP rusak".into(),
        };
        let name = String::from_utf8_lossy(name_bytes).into_owned();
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
        // Satu entry stored "a.txt" isi "hi".
        let mut d = Vec::new();
        let name = b"a.txt";
        let data = b"hi";
        d.extend_from_slice(&0x04034b50u32.to_le_bytes());
        d.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // ver,flags,method,time,date
        d.extend_from_slice(&0u32.to_le_bytes()); // crc
        d.extend_from_slice(&2u32.to_le_bytes());
        d.extend_from_slice(&2u32.to_le_bytes());
        d.extend_from_slice(&5u16.to_le_bytes());
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(name);
        d.extend_from_slice(data);
        let cd = d.len();
        d.extend_from_slice(&0x02014b50u32.to_le_bytes());
        d.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(&2u32.to_le_bytes());
        d.extend_from_slice(&2u32.to_le_bytes());
        d.extend_from_slice(&5u16.to_le_bytes());
        d.extend_from_slice(&[0; 8]); // extra,comment,disk,intattr
        d.extend_from_slice(&0u32.to_le_bytes()); // extattr
        d.extend_from_slice(&0u32.to_le_bytes()); // local offset
        d.extend_from_slice(name);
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
    fn rejects_garbage() {
        assert!(zip_entries_json(b"bukan zip sama sekali......").starts_with("ERR:"));
    }
}
