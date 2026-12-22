//! Đọc danh mục file nén (.zip, .7z, .rar) để xem trước: cây thư mục bên trong, không giải nén.

use std::path::Path;

/// Số mục tối đa đưa vào cây (file nén cực lớn vẫn đếm đủ, chỉ cắt bớt phần hiển thị)
const MAX_NODES: usize = 50_000;

#[derive(Default, Debug)]
pub struct Node {
    pub name: String,
    pub is_dir: bool,
    /// kích thước sau giải nén (thư mục: tổng các file bên trong)
    pub size: u64,
    /// số file bên trong (chỉ với thư mục)
    pub files: usize,
    pub children: Vec<Node>,
}

#[derive(Debug)]
pub struct ArchiveInfo {
    pub root: Node,
    pub files: usize,
    pub dirs: usize,
    pub size: u64,
    pub packed: u64,
    pub encrypted: bool,
    /// cây bị cắt bớt vì quá nhiều mục
    pub truncated: bool,
}

impl ArchiveInfo {
    /// Tên thư mục chung nếu mọi thứ nằm trong đúng 1 thư mục ở gốc file nén
    pub fn single_root(&self) -> Option<&str> {
        match self.root.children.as_slice() {
            [n] if n.is_dir => Some(&n.name),
            _ => None,
        }
    }
}

pub fn is_archive(ext: &str) -> bool {
    matches!(ext, "zip" | "7z" | "rar")
}

/// Lỗi khi đọc danh mục file nén
#[derive(Debug)]
pub enum ArchError {
    /// cả danh sách file cũng được mã hóa, cần mật khẩu mới xem được
    Locked,
    Other(String),
}

impl From<String> for ArchError {
    fn from(s: String) -> Self {
        ArchError::Other(s)
    }
}

pub fn read(p: &Path, ext: &str) -> Result<ArchiveInfo, ArchError> {
    match ext {
        "7z" => read_7z(p),
        "rar" => read_rar(p),
        _ => read_zip(p).map_err(ArchError::Other),
    }
}

fn read_7z(p: &Path) -> Result<ArchiveInfo, ArchError> {
    let a = match sevenz_rust2::Archive::open(p) {
        Ok(a) => a,
        Err(sevenz_rust2::Error::PasswordRequired) | Err(sevenz_rust2::Error::MaybeBadPassword(_)) => return Err(ArchError::Locked),
        Err(e) => return Err(ArchError::Other(e.to_string())),
    };
    let packed = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let encrypted = (0..a.files.len()).any(|i| a.is_file_encrypted(i));
    let entries = a.files.iter().map(|f| (f.name().to_string(), f.is_directory(), f.size())).collect();
    Ok(build(entries, packed, encrypted))
}

// ---------------------------------------------------------------- RAR
// Chỉ đọc phần header (danh sách file), không giải nén. Hỗ trợ RAR4 (1.5–4.x) và RAR5.

const RAR4_SIG: &[u8] = b"Rar!\x1A\x07\x00";
const RAR5_SIG: &[u8] = b"Rar!\x1A\x07\x01\x00";

fn read_rar(p: &Path) -> Result<ArchiveInfo, ArchError> {
    let (entries, encrypted, len) = rar_list(p)?;
    Ok(build(entries, len, encrypted))
}

/// File nén chia nhiều phần (abc.part1.rar, abc.part2.rar…): đọc tiếp các phần sau
fn rar_list(p: &Path) -> Result<(Vec<(String, bool, u64)>, bool, u64), ArchError> {
    let (mut entries, mut encrypted, mut len) = rar_volume(p)?;
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(stem) = name.strip_suffix(".rar")
        && let Some((base, num)) = stem.rsplit_once(".part")
        && let Ok(n) = num.parse::<u32>()
        && n == 1
    {
        let orig = p.file_name().unwrap().to_string_lossy().to_string();
        let prefix = &orig[..base.len()];
        for k in 2..1000u32 {
            let next = p.with_file_name(format!("{prefix}.part{:0w$}.rar", k, w = num.len()));
            let Ok((e, enc, l)) = rar_volume(&next) else { break };
            entries.extend(e);
            encrypted |= enc;
            len += l;
        }
    } else if name.ends_with(".rar") {
        // kiểu cũ: abc.rar, abc.r00, abc.r01…
        for k in 0..100u32 {
            let next = p.with_extension(format!("r{k:02}"));
            let Ok((e, enc, l)) = rar_volume(&next) else { break };
            entries.extend(e);
            encrypted |= enc;
            len += l;
        }
    }
    Ok((entries, encrypted, len))
}

fn rar_volume(p: &Path) -> Result<(Vec<(String, bool, u64)>, bool, u64), ArchError> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::io::BufReader::new(std::fs::File::open(p).map_err(|e| e.to_string())?);
    let len = f.get_ref().metadata().map(|m| m.len()).unwrap_or(0);
    // tìm chữ ký (file tự giải nén .exe có phần chương trình ở trước)
    let mut head = vec![0u8; (1 << 20).min(len as usize)];
    f.read_exact(&mut head).map_err(|e| e.to_string())?;
    let find = |sig: &[u8]| head.windows(sig.len()).position(|w| w == sig);
    let (v5, start) = match (find(RAR5_SIG), find(RAR4_SIG)) {
        (Some(a), Some(b)) if b < a => (false, b + RAR4_SIG.len()),
        (Some(a), _) => (true, a + RAR5_SIG.len()),
        (None, Some(b)) => (false, b + RAR4_SIG.len()),
        (None, None) => return Err(ArchError::Other("not a RAR archive".into())),
    };
    f.seek(SeekFrom::Start(start as u64)).map_err(|e| e.to_string())?;
    let (entries, encrypted) = if v5 { rar5(&mut f, len) } else { rar4(&mut f, len) }?;
    Ok((entries, encrypted, len))
}

type Entries = (Vec<(String, bool, u64)>, bool);

fn read_n<R: std::io::Read>(r: &mut R, n: usize) -> Result<Vec<u8>, ArchError> {
    let mut b = vec![0u8; n];
    r.read_exact(&mut b).map_err(|e| ArchError::Other(e.to_string()))?;
    Ok(b)
}

/// số nguyên độ dài thay đổi của RAR5 (7 bit mỗi byte)
fn vint(b: &[u8], pos: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let c = *b.get(*pos)?;
        *pos += 1;
        v |= ((c & 0x7F) as u64) << shift;
        if c & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

fn vint_stream<R: std::io::Read>(r: &mut R) -> Result<(u64, usize), ArchError> {
    let mut v = 0u64;
    for i in 0..10 {
        let c = read_n(r, 1)?[0];
        v |= ((c & 0x7F) as u64) << (7 * i);
        if c & 0x80 == 0 {
            return Ok((v, i + 1));
        }
    }
    Err(ArchError::Other("bad RAR header".into()))
}

fn rar5<R: std::io::Read + std::io::Seek>(f: &mut R, len: u64) -> Result<Entries, ArchError> {
    use std::io::SeekFrom;
    let (mut out, mut encrypted) = (Vec::new(), false);
    loop {
        let pos = f.stream_position().map_err(|e| e.to_string())?;
        if pos + 7 > len {
            break;
        }
        let _crc = read_n(f, 4)?;
        let (size, _) = vint_stream(f)?;
        if size == 0 || size > 2 * 1024 * 1024 {
            return Err(ArchError::Other("bad RAR header".into()));
        }
        let h = read_n(f, size as usize)?;
        let bad = || ArchError::Other("bad RAR header".into());
        let mut i = 0;
        let typ = vint(&h, &mut i).ok_or_else(bad)?;
        let flags = vint(&h, &mut i).ok_or_else(bad)?;
        let extra = if flags & 1 != 0 { vint(&h, &mut i).ok_or_else(bad)? } else { 0 };
        let data = if flags & 2 != 0 { vint(&h, &mut i).ok_or_else(bad)? } else { 0 };
        match typ {
            4 => return Err(ArchError::Locked), // header được mã hóa
            5 => break,                         // hết file nén
            2 => {
                let ff = vint(&h, &mut i).ok_or_else(bad)?;
                let unp = vint(&h, &mut i).ok_or_else(bad)?;
                let _attr = vint(&h, &mut i).ok_or_else(bad)?;
                if ff & 2 != 0 {
                    i += 4;
                }
                if ff & 4 != 0 {
                    i += 4;
                }
                let _comp = vint(&h, &mut i).ok_or_else(bad)?;
                let _os = vint(&h, &mut i).ok_or_else(bad)?;
                let nl = vint(&h, &mut i).ok_or_else(bad)? as usize;
                let name = h.get(i..i + nl).ok_or_else(bad)?;
                let name = String::from_utf8_lossy(name).into_owned();
                let mut old_version = false;
                // vùng extra ở cuối header: bản ghi loại 1 = file được mã hóa
                if extra > 0 && (extra as usize) <= h.len() {
                    let ex = &h[h.len() - extra as usize..];
                    let mut j = 0;
                    while j < ex.len() {
                        let Some(sz) = vint(ex, &mut j) else { break };
                        let st = j;
                        let Some(t) = vint(ex, &mut j) else { break };
                        if t == 1 {
                            encrypted = true;
                        }
                        if t == 4 {
                            old_version = true;
                        }
                        j = st + sz as usize;
                    }
                }
                // flags 0x08: phần tiếp của file từ tập trước – đã ghi ở tập trước
                if flags & 0x08 == 0 && !old_version {
                    out.push((name, ff & 1 != 0, if ff & 8 != 0 { 0 } else { unp }));
                }
            }
            _ => {}
        }
        f.seek(SeekFrom::Current(data as i64)).map_err(|e| e.to_string())?;
    }
    Ok((out, encrypted))
}

fn rar4<R: std::io::Read + std::io::Seek>(f: &mut R, len: u64) -> Result<Entries, ArchError> {
    use std::io::SeekFrom;
    let (mut out, mut encrypted) = (Vec::new(), false);
    let u16le = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32le = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    loop {
        let pos = f.stream_position().map_err(|e| e.to_string())?;
        if pos + 7 > len {
            break;
        }
        let b = read_n(f, 7)?;
        let typ = b[2];
        let flags = u16le(&b, 3);
        let size = u16le(&b, 5) as u64;
        if size < 7 {
            return Err(ArchError::Other("bad RAR header".into()));
        }
        let rest = read_n(f, size as usize - 7)?;
        let mut next = pos + size;
        match typ {
            0x73 if flags & 0x0080 != 0 => return Err(ArchError::Locked),
            0x7B => break,
            0x74 if rest.len() >= 25 => {
                let mut pack = u32le(&rest, 0) as u64;
                let mut unp = u32le(&rest, 4) as u64;
                let nl = u16le(&rest, 19) as usize;
                let mut i = 25;
                if flags & 0x100 != 0 && rest.len() >= 33 {
                    pack |= (u32le(&rest, 25) as u64) << 32;
                    unp |= (u32le(&rest, 29) as u64) << 32;
                    i = 33;
                }
                let raw = rest.get(i..i + nl).unwrap_or(&[]);
                let name = if flags & 0x200 != 0 {
                    match raw.iter().position(|&c| c == 0) {
                        Some(z) => rar_unicode(&raw[..z], &raw[z + 1..]),
                        None => String::from_utf8_lossy(raw).into_owned(),
                    }
                } else {
                    match std::str::from_utf8(raw) {
                        Ok(t) => t.to_string(),
                        Err(_) => raw.iter().map(|&c| c as char).collect(),
                    }
                };
                encrypted |= flags & 0x04 != 0;
                let dir = flags & 0xE0 == 0xE0;
                // 0x01: file tiếp từ tập trước – đã ghi ở tập trước
                // bản cũ của file (tên kết thúc bằng ;số, khi nén với -ver): bỏ qua
                let old_version = name.rsplit_once(';').is_some_and(|(_, v)| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()));
                if flags & 0x01 == 0 && !old_version {
                    out.push((name, dir, unp));
                }
                next += pack;
            }
            _ => {
                if flags & 0x8000 != 0 && rest.len() >= 4 {
                    next += u32le(&rest, 0) as u64;
                }
            }
        }
        f.seek(SeekFrom::Start(next)).map_err(|e| e.to_string())?;
    }
    Ok((out, encrypted))
}

/// Giải mã tên Unicode nén của RAR 3.x/4.x (thuật toán EncodeFileName::Decode của unrar)
fn rar_unicode(name: &[u8], enc: &[u8]) -> String {
    let mut out: Vec<u16> = Vec::new();
    let Some(&high) = enc.first() else { return String::from_utf8_lossy(name).into_owned() };
    let high = (high as u16) << 8;
    let (mut ep, mut flags, mut bits) = (1usize, 0u8, 0u32);
    let at = |i: usize| enc.get(i).copied();
    while ep < enc.len() {
        if bits == 0 {
            flags = enc[ep];
            ep += 1;
            bits = 8;
        }
        match flags >> 6 {
            0 => {
                let Some(c) = at(ep) else { break };
                out.push(c as u16);
                ep += 1;
            }
            1 => {
                let Some(c) = at(ep) else { break };
                out.push(c as u16 + high);
                ep += 1;
            }
            2 => {
                let (Some(a), Some(b)) = (at(ep), at(ep + 1)) else { break };
                out.push(a as u16 | (b as u16) << 8);
                ep += 2;
            }
            _ => {
                let Some(l) = at(ep) else { break };
                ep += 1;
                if l & 0x80 != 0 {
                    let Some(corr) = at(ep) else { break };
                    ep += 1;
                    for _ in 0..(l & 0x7F) + 2 {
                        let Some(&c) = name.get(out.len()) else { break };
                        out.push((c.wrapping_add(corr) as u16) + high);
                    }
                } else {
                    for _ in 0..(l & 0x7F) + 2 {
                        let Some(&c) = name.get(out.len()) else { break };
                        out.push(c as u16);
                    }
                }
            }
        }
        flags = flags.wrapping_shl(2);
        bits -= 2;
    }
    String::from_utf16_lossy(&out)
}

pub fn read_zip(p: &Path) -> Result<ArchiveInfo, String> {
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
    let mut entries: Vec<(String, bool, u64)> = Vec::with_capacity(z.len());
    let (mut packed, mut encrypted) = (0u64, false);
    for i in 0..z.len() {
        let e = z.by_index_raw(i).map_err(|e| e.to_string())?;
        let name = match e.name() {
            Ok(n) => n.into_owned(),
            Err(_) => String::from_utf8_lossy(e.name_raw()).into_owned(),
        };
        packed += e.compressed_size();
        encrypted |= e.encrypted();
        entries.push((name, e.is_dir(), e.size()));
    }
    Ok(build(entries, packed, encrypted))
}

/// Dựng cây từ danh sách đường dẫn trong file nén. Thư mục không có mục riêng
/// (chỉ xuất hiện trong đường dẫn của file) vẫn được tạo.
pub fn build(entries: Vec<(String, bool, u64)>, packed: u64, encrypted: bool) -> ArchiveInfo {
    let mut root = Node { is_dir: true, ..Default::default() };
    let (mut files, mut size, mut nodes, mut truncated) = (0usize, 0u64, 0usize, false);
    for (name, is_dir, sz) in entries {
        let name = name.replace('\\', "/");
        let parts: Vec<&str> = name.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
        if parts.is_empty() {
            continue;
        }
        let is_dir = is_dir || name.ends_with('/');
        if !is_dir {
            files += 1;
            size += sz;
        }
        let mut cur = &mut root;
        for (k, part) in parts.iter().enumerate() {
            let last = k + 1 == parts.len();
            let dir_here = !last || is_dir;
            if !is_dir {
                // cộng dồn vào các thư mục cha
                cur.size += sz;
                cur.files += 1;
            }
            let idx = match cur.children.iter().position(|c| c.name == *part && c.is_dir == dir_here) {
                Some(i) => i,
                None => {
                    if nodes >= MAX_NODES {
                        truncated = true;
                        break;
                    }
                    nodes += 1;
                    cur.children.push(Node { name: part.to_string(), is_dir: dir_here, ..Default::default() });
                    cur.children.len() - 1
                }
            };
            cur = &mut cur.children[idx];
            if last && !is_dir {
                cur.size = sz;
            }
        }
    }
    let mut dirs = 0;
    sort(&mut root, &mut dirs);
    ArchiveInfo { root, files, dirs, size, packed, encrypted, truncated }
}

fn sort(n: &mut Node, dirs: &mut usize) {
    n.children.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| crate::panel::natural_cmp(&a.name, &b.name)));
    for c in &mut n.children {
        if c.is_dir {
            *dirs += 1;
            sort(c, dirs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So với danh sách do thư viện rarfile (Python) đọc: RAR_SAMPLES=<thư mục> RAR_EXPECTED=<json>
    #[test]
    #[ignore]
    fn rar_samples() {
        let dir = std::env::var("RAR_SAMPLES").unwrap();
        let exp: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(std::env::var("RAR_EXPECTED").unwrap()).unwrap()).unwrap();
        let (mut ok, mut bad) = (0, 0);
        for (f, v) in exp.as_object().unwrap() {
            if f == "rar5-symlink-win.rar" {
                continue; // liên kết thư mục: rarfile coi là file, ở đây coi là thư mục – đều được
            }
            let got = rar_list(&Path::new(&dir).join(f));
            let want = v.as_array();
            match (got, want) {
                (Ok((mut e, _, _)), Some(w)) => {
                    let mut e: Vec<_> = e
                        .drain(..)
                        .map(|(n, d, s)| (n.replace('\\', "/").trim_end_matches('/').to_string(), d, if d { 0 } else { s }))
                        .collect();
                    e.sort();
                    let mut w: Vec<_> = w
                        .iter()
                        .map(|x| {
                            (
                                x[0].as_str().unwrap().to_string(),
                                x[1].as_bool().unwrap(),
                                if x[1].as_bool().unwrap() { 0 } else { x[2].as_u64().unwrap() },
                            )
                        })
                        .collect();
                    w.sort();
                    if e == w {
                        ok += 1
                    } else {
                        bad += 1;
                        println!("DIFF {f}\n got {e:?}\n want {w:?}")
                    }
                }
                (Err(ArchError::Locked), Some(w)) if w.is_empty() => ok += 1,
                (r, w) => println!("{f}: got {:?} want {:?}", r.map(|x| x.0.len()), w.map(|w| w.len()).ok_or(v.to_string())),
            }
        }
        println!("ok {ok} bad {bad}");
        assert_eq!(bad, 0);
    }

    fn e(n: &str, d: bool, s: u64) -> (String, bool, u64) {
        (n.to_string(), d, s)
    }

    #[test]
    fn tree_and_root() {
        // một thư mục chung, thư mục con chỉ có trong đường dẫn
        let a = build(vec![e("proj/", true, 0), e("proj/src/main.rs", false, 10), e("proj/README.md", false, 5)], 9, false);
        assert_eq!(a.single_root(), Some("proj"));
        assert_eq!((a.files, a.dirs, a.size), (2, 2, 15));
        let proj = &a.root.children[0];
        assert_eq!((proj.files, proj.size), (2, 15));
        assert_eq!(proj.children[0].name, "src"); // thư mục trước file
        assert_eq!(proj.children[0].size, 10);
        // nhiều mục ở gốc
        let b = build(vec![e("a.txt", false, 1), e("b\\c.txt", false, 2)], 3, false);
        assert_eq!(b.single_root(), None);
        assert_eq!(b.root.children.len(), 2);
        assert_eq!(b.root.children[0].name, "b");
        // chỉ 1 file ở gốc: không phải thư mục chung
        assert_eq!(build(vec![e("x.txt", false, 1)], 1, false).single_root(), None);
    }
}
