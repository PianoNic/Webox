//! Reads a theme package's zip (the repository's `"any"` file) into memory: stored and deflated entries only, no zip64, no
//! encryption. Names must be plain relative paths (no `..`, no absolute paths, no backslashes), and the entry count and the
//! unpacked size are capped, so a hostile archive can neither escape nor exhaust memory.
use std::collections::BTreeMap;
use std::io::Read;

pub const MAX_ENTRIES: usize = 512;
pub const MAX_TOTAL: u64 = 48 << 20;

fn u16le(b: &[u8], at: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?)) }
fn u32le(b: &[u8], at: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?)) }

/// Whether `p` is a relative path inside a package: `/`-separated, no empty, `.` or `..` part, no `\` or `:`.
pub fn safe_path(p: &str) -> bool {
    !p.is_empty() && p.len() <= 260 && !p.contains(['\\', ':', '\0']) && p.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

/// The files of a zip archive, by name.
pub fn read(b: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let bad = |what: &str| crate::trq!("The theme archive is damaged: {{0}}", what);
    // End of central directory: the last "PK\5\6" (a comment of up to 64 KB may follow it).
    let eocd = (0..b.len().saturating_sub(21)).rev().take(65_557).find(|&i| b[i..].starts_with(b"PK\x05\x06")).ok_or_else(|| bad("no directory"))?;
    let count = u16le(b, eocd + 10).ok_or_else(|| bad("directory"))? as usize;
    let mut at = u32le(b, eocd + 16).ok_or_else(|| bad("directory"))? as usize;
    if count > MAX_ENTRIES { return Err(crate::trq!("The theme archive has more than {{0}} files", MAX_ENTRIES)); }
    let (mut out, mut total) = (BTreeMap::new(), 0u64);
    for _ in 0..count {
        if !b.get(at..).is_some_and(|s| s.starts_with(b"PK\x01\x02")) { return Err(bad("directory entry")); }
        let field = |o: usize| u16le(b, at + o).map(usize::from).ok_or_else(|| bad("directory entry"));
        let (flags, method, name_len, extra_len, comment_len) = (field(8)?, field(10)?, field(28)?, field(30)?, field(32)?);
        let csize = u32le(b, at + 20).ok_or_else(|| bad("directory entry"))? as usize;
        let size = u32le(b, at + 24).ok_or_else(|| bad("directory entry"))? as u64;
        let local = u32le(b, at + 42).ok_or_else(|| bad("directory entry"))? as usize;
        let name = std::str::from_utf8(b.get(at + 46..at + 46 + name_len).ok_or_else(|| bad("name"))?).map_err(|_| bad("name"))?.to_string();
        at += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') { continue; } // a folder
        if !safe_path(&name) { return Err(crate::trq!("The theme archive has an unsafe file name: {{0}}", name)); }
        if flags & 1 != 0 { return Err(bad("encrypted entry")); }
        total += size;
        if total > MAX_TOTAL { return Err(crate::trq!("The theme archive unpacks to more than {{0}} MB", MAX_TOTAL >> 20)); }
        if !b.get(local..).is_some_and(|s| s.starts_with(b"PK\x03\x04")) { return Err(bad("file header")); }
        let start = local + 30 + u16le(b, local + 26).ok_or_else(|| bad("file header"))? as usize + u16le(b, local + 28).ok_or_else(|| bad("file header"))? as usize;
        let data = b.get(start..start + csize).ok_or_else(|| bad("file data"))?;
        let bytes = match method {
            0 => data.to_vec(),
            8 => {
                let mut v = Vec::with_capacity(size as usize);
                flate2::read::DeflateDecoder::new(data).take(size + 1).read_to_end(&mut v).map_err(|_| bad("file data"))?;
                v
            }
            _ => return Err(bad("unsupported compression")),
        };
        if bytes.len() as u64 != size { return Err(bad("file size")); }
        out.insert(name, bytes);
    }
    Ok(out)
}

/// Writes a zip of `files` (stored, no compression): for the tests and the sample.
#[cfg(test)]
pub fn write(files: &[(&str, &[u8])]) -> Vec<u8> {
    let crc = |d: &[u8]| { let mut h = flate2::Crc::new(); h.update(d); h.sum() };
    let (mut out, mut dir) = (vec![], vec![]);
    for (name, data) in files {
        let off = out.len() as u32;
        let head = |sig: &[u8], central: bool| {
            let mut h = sig.to_vec();
            if central { h.extend(20u16.to_le_bytes()); }
            h.extend(20u16.to_le_bytes()); h.extend(0u16.to_le_bytes()); h.extend(0u16.to_le_bytes()); h.extend(0u32.to_le_bytes());
            h.extend(crc(data).to_le_bytes()); h.extend((data.len() as u32).to_le_bytes()); h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes()); h.extend(0u16.to_le_bytes());
            if central { h.extend([0u8; 10]); h.extend(off.to_le_bytes()); }
            h.extend(name.as_bytes());
            h
        };
        out.extend(head(b"PK\x03\x04", false));
        out.extend(*data);
        dir.extend(head(b"PK\x01\x02", true));
    }
    let at = out.len() as u32;
    out.extend(&dir);
    out.extend(b"PK\x05\x06"); out.extend([0u8; 4]);
    out.extend((files.len() as u16).to_le_bytes()); out.extend((files.len() as u16).to_le_bytes());
    out.extend((dir.len() as u32).to_le_bytes()); out.extend(at.to_le_bytes()); out.extend(0u16.to_le_bytes());
    out
}
