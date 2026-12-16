//! Đọc danh mục file nén (.zip) để xem trước: cây thư mục bên trong, không giải nén.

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
    ext == "zip"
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
