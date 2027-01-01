use crate::models::{FileSearchSettings, config_dir, detect_local_drives};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

pub type DirArena = Vec<DirNode>;
pub type EntryArena = Vec<FileEntry>;
pub type ExcludeSet = HashSet<String>;
pub type FileHitVec = Vec<FileSearchHit>;
pub type ScoredHitVec = Vec<(i64, usize)>;

const NO_PARENT: u32 = u32::MAX;
const CACHE_MAGIC: &[u8; 8] = b"RPPFIDX2";

#[derive(Debug, Clone)]
pub struct DirNode {
    pub parent: u32,
    pub name: Box<str>,
    pub name_lower: Box<str>,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub dir_idx: u32,
    pub name: Box<str>,
    pub name_lower: Box<str>,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub struct FileSearchHit {
    pub name: String,
    pub full_path: String,
    pub is_dir: bool,
}

#[derive(Debug, Default)]
pub struct FileIndex {
    pub dirs: DirArena,
    pub entries: EntryArena,
}

#[derive(Debug, Default)]
pub struct IndexProgress {
    pub scanned_count: AtomicUsize,
    pub is_indexing: AtomicBool,
    pub cancel: AtomicBool,
}

impl FileIndex {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    // pub fn dir_chain_contains(&self, mut dir_idx: u32, term_lower: &str) -> bool {
    //     while dir_idx != NO_PARENT {
    //         if let Some(node) = self.dirs.get(dir_idx as usize) {
    //             if node.name_lower.contains(term_lower) {
    //                 return true;
    //             }
    //             dir_idx = node.parent;
    //         } else {
    //             break;
    //         }
    //     }
    //     false
    // }

    pub fn resolve_path(&self, dir_idx: u32, leaf_name: &str) -> String {
        let mut parts = Vec::with_capacity(8);
        let mut cur = dir_idx;
        while cur != NO_PARENT {
            if let Some(node) = self.dirs.get(cur as usize) {
                parts.push(node.name.as_ref());
                cur = node.parent;
            } else {
                break;
            }
        }
        let mut out = String::with_capacity(parts.len() * 14 + leaf_name.len() + 4);
        for (i, part) in parts.iter().rev().enumerate() {
            if i > 0 && !out.ends_with('\\') && !out.ends_with('/') {
                out.push(std::path::MAIN_SEPARATOR);
            }
            out.push_str(part);
        }
        if !leaf_name.is_empty() {
            if !out.is_empty() && !out.ends_with('\\') && !out.ends_with('/') {
                out.push(std::path::MAIN_SEPARATOR);
            }
            out.push_str(leaf_name);
        }
        out
    }

    pub fn save_to_cache(&self) {
        let path = config_dir().join(r#"file_index.bin"#);
        let Ok(file) = File::create(path) else {
            return;
        };
        let mut w = BufWriter::new(file);
        let _ = w.write_all(CACHE_MAGIC);
        let _ = w.write_all(&(self.dirs.len() as u32).to_le_bytes());
        for d in &self.dirs {
            let _ = w.write_all(&d.parent.to_le_bytes());
            let bytes = d.name.as_bytes();
            let _ = w.write_all(&(bytes.len() as u16).to_le_bytes());
            let _ = w.write_all(bytes);
        }
        let _ = w.write_all(&(self.entries.len() as u32).to_le_bytes());
        for e in &self.entries {
            let _ = w.write_all(&e.dir_idx.to_le_bytes());
            let _ = w.write_all(&[u8::from(e.is_dir)]);
            let bytes = e.name.as_bytes();
            let _ = w.write_all(&(bytes.len() as u16).to_le_bytes());
            let _ = w.write_all(bytes);
        }
        let _ = w.flush();
    }
    pub fn load_from_cache() -> Option<Self> {
        let path = config_dir().join(r#"file_index.bin"#);
        let file = File::open(path).ok()?;
        let mut r = BufReader::new(file);
        let mut magic = [0u8; 8];
        r.read_exact(&mut magic).ok()?;
        if &magic != CACHE_MAGIC {
            return None;
        }
        let mut u32_buf = [0u8; 4];
        let mut u16_buf = [0u8; 2];

        r.read_exact(&mut u32_buf).ok()?;
        let dir_count = u32::from_le_bytes(u32_buf) as usize;
        let mut dirs = Vec::with_capacity(dir_count);
        for _ in 0..dir_count {
            r.read_exact(&mut u32_buf).ok()?;
            let parent = u32::from_le_bytes(u32_buf);
            r.read_exact(&mut u16_buf).ok()?;
            let slen = u16::from_le_bytes(u16_buf) as usize;
            let mut sbuf = vec![0u8; slen];
            r.read_exact(&mut sbuf).ok()?;
            let name_str = String::from_utf8(sbuf).ok()?;
            let name_lower = name_str.to_ascii_lowercase().into_boxed_str();
            dirs.push(DirNode {
                parent,
                name: name_str.into_boxed_str(),
                name_lower,
            });
        }

        r.read_exact(&mut u32_buf).ok()?;
        let entry_count = u32::from_le_bytes(u32_buf) as usize;
        let mut entries = Vec::with_capacity(entry_count);
        let mut flag = [0u8; 1];
        for _ in 0..entry_count {
            r.read_exact(&mut u32_buf).ok()?;
            let dir_idx = u32::from_le_bytes(u32_buf);
            r.read_exact(&mut flag).ok()?;
            let is_dir = flag[0] != 0;
            r.read_exact(&mut u16_buf).ok()?;
            let slen = u16::from_le_bytes(u16_buf) as usize;
            let mut sbuf = vec![0u8; slen];
            r.read_exact(&mut sbuf).ok()?;
            let name_str = String::from_utf8(sbuf).ok()?;
            let name_lower = name_str.to_ascii_lowercase().into_boxed_str();
            entries.push(FileEntry {
                dir_idx,
                name: name_str.into_boxed_str(),
                name_lower,
                is_dir,
            });
        }

        Some(Self { dirs, entries })
    }
}

pub fn build_file_index(
    settings: &FileSearchSettings,
    progress: &Arc<IndexProgress>,
) -> Option<FileIndex> {
    if !settings.enabled {
        return Some(FileIndex::default());
    }

    progress.scanned_count.store(0, Ordering::Relaxed);
    progress.is_indexing.store(true, Ordering::Relaxed);

    let roots: Vec<PathBuf> = if settings.index_all_local_drives {
        detect_local_drives()
    } else {
        settings.custom_roots.iter().map(PathBuf::from).collect()
    };

    let excluded: ExcludeSet = settings
        .excluded_dirs
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut dirs: DirArena = Vec::with_capacity(32_768);
    let mut entries: EntryArena = Vec::with_capacity(262_144);
    let mut stack: Vec<(PathBuf, u32)> = Vec::with_capacity(4_096);

    for root in roots {
        if !root.exists() {
            continue;
        }
        let root_str = root.to_string_lossy().into_owned();
        let root_lower = root_str.to_ascii_lowercase().into_boxed_str();
        let root_idx = dirs.len() as u32;
        dirs.push(DirNode {
            parent: NO_PARENT,
            name: root_str.into_boxed_str(),
            name_lower: root_lower,
        });
        stack.push((root, root_idx));
    }

    let mut count = 0usize;
    while let Some((dir_path, dir_idx)) = stack.pop() {
        if progress.cancel.load(Ordering::Relaxed) {
            progress.is_indexing.store(false, Ordering::Relaxed);
            return None;
        }

        let Ok(read_dir) = fs::read_dir(&dir_path) else {
            continue;
        };

        for item in read_dir.filter_map(Result::ok) {
            let Ok(ft) = item.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let os_name = item.file_name();
            let name_cow = os_name.to_string_lossy();
            if name_cow.is_empty() {
                continue;
            }
            let name_lower = name_cow.to_ascii_lowercase();
            let is_dir = ft.is_dir();

            if is_dir && excluded.contains(&name_lower) {
                continue;
            }

            let name_box = name_cow.into_owned().into_boxed_str();
            let lower_box = name_lower.into_boxed_str();

            entries.push(FileEntry {
                dir_idx,
                name: name_box.clone(),
                name_lower: lower_box.clone(),
                is_dir,
            });

            if is_dir {
                let child_idx = dirs.len() as u32;
                dirs.push(DirNode {
                    parent: dir_idx,
                    name: name_box,
                    name_lower: lower_box,
                });
                stack.push((item.path(), child_idx));
            }

            count += 1;
            if count & 0x3FF == 0 {
                progress.scanned_count.store(count, Ordering::Relaxed);
            }
        }
    }

    progress.scanned_count.store(count, Ordering::Relaxed);
    progress.is_indexing.store(false, Ordering::Relaxed);

    let index = FileIndex { dirs, entries };
    index.save_to_cache();
    Some(index)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KindFilter {
    Any,
    FilesOnly,
    FoldersOnly,
}

#[inline]
fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    let first = needle[0];
    let last_start = haystack.len() - needle.len();
    let mut i = 0;
    while i <= last_start {
        if haystack[i] == first && &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

#[inline]
fn glob_match_bytes(pattern: &[u8], text: &[u8]) -> bool {
    let (mut pi, mut ti) = (0, 0);
    let (mut star_p, mut star_t) = (usize::MAX, 0);

    while ti < text.len() {
        if pi < pattern.len() && (pattern[pi] == b'?' || pattern[pi] == text[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pattern.len() && pattern[pi] == b'*' {
            star_p = pi;
            star_t = ti;
            pi += 1;
        } else if star_p != usize::MAX {
            pi = star_p + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }

    while pi < pattern.len() && pattern[pi] == b'*' {
        pi += 1;
    }
    pi == pattern.len()
}

impl FileIndex {
    #[inline]
    pub fn dir_chain_contains_bytes(&self, mut dir_idx: u32, needle: &[u8]) -> bool {
        while dir_idx != NO_PARENT {
            if let Some(node) = self.dirs.get(dir_idx as usize) {
                if contains_bytes(node.name_lower.as_bytes(), needle) {
                    return true;
                }
                dir_idx = node.parent;
            } else {
                break;
            }
        }
        false
    }

    pub fn search_cancellable(
        &self,
        raw_query: &str,
        limit: usize,
        cancel_gen: &AtomicU64,
        my_gen: u64,
    ) -> Option<FileHitVec> {
        let trimmed = raw_query.trim();
        if trimmed.is_empty() || self.entries.is_empty() {
            return Some(Vec::new());
        }

        let mut kind = KindFilter::Any;
        let mut ext_filter: Option<String> = None;
        let mut terms: Vec<(String, bool)> = Vec::new();

        for token in trimmed.split_whitespace() {
            let low = token.to_ascii_lowercase();
            if low == r#"folder:"# || low == r#"dir:"# {
                kind = KindFilter::FoldersOnly;
            } else if low == r#"file:"# {
                kind = KindFilter::FilesOnly;
            } else if let Some(ext) = low.strip_prefix(r#"ext:"#) {
                let clean = ext.trim_start_matches('.');
                if !clean.is_empty() {
                    ext_filter = Some(format!(r#".{clean}"#));
                }
            } else if low.starts_with(r#"*."#) && !low[2..].contains(['*', '?', '.']) {
                let ext = &low[2..];
                if !ext.is_empty() {
                    ext_filter = Some(format!(r#".{ext}"#));
                }
            } else {
                let is_glob = low.contains(['*', '?']);
                terms.push((low, is_glob));
            }
        }

        if terms.is_empty() && ext_filter.is_none() && kind == KindFilter::Any {
            return Some(Vec::new());
        }

        let primary_term = terms
            .iter()
            .find(|(_, is_glob)| !*is_glob)
            .map(|(s, _)| s.as_str())
            .unwrap_or(r#""#);
        let primary_bytes = primary_term.as_bytes();
        let ext_bytes = ext_filter.as_deref().map(str::as_bytes);
        let mut scored: ScoredHitVec = Vec::with_capacity(512);

        'entry: for (idx, entry) in self.entries.iter().enumerate() {
            if (idx & 0x1FFF) == 0 && cancel_gen.load(Ordering::Relaxed) != my_gen {
                return None;
            }

            match kind {
                KindFilter::FilesOnly if entry.is_dir => continue,
                KindFilter::FoldersOnly if !entry.is_dir => continue,
                _ => {}
            }

            let name_bytes = entry.name_lower.as_bytes();
            if let Some(ext_b) = ext_bytes {
                if entry.is_dir || !name_bytes.ends_with(ext_b) {
                    continue;
                }
            }

            let mut all_in_name = true;
            for (t, is_glob) in &terms {
                let tb = t.as_bytes();
                if *is_glob {
                    if !glob_match_bytes(tb, name_bytes) {
                        continue 'entry;
                    }
                } else if !contains_bytes(name_bytes, tb) {
                    all_in_name = false;
                    if !self.dir_chain_contains_bytes(entry.dir_idx, tb) {
                        continue 'entry;
                    }
                }
            }

            let mut score: i64 = 0;
            if !primary_bytes.is_empty() {
                if name_bytes == primary_bytes {
                    score += 10_000;
                } else if name_bytes.starts_with(primary_bytes) {
                    score += 5_000;
                } else if all_in_name {
                    score += 2_500;
                } else {
                    score += 800;
                }
            } else {
                score += 1_000;
            }

            if entry.is_dir {
                score += 150;
            }
            score -= (name_bytes.len() as i64) * 3;
            scored.push((score, idx));

            if scored.len() >= 2_000 && !primary_bytes.is_empty() && primary_bytes.len() <= 2 {
                break;
            }
        }

        if cancel_gen.load(Ordering::Relaxed) != my_gen {
            return None;
        }

        if scored.len() > limit {
            scored.select_nth_unstable_by(limit, |(sa, ia), (sb, ib)| {
                sb.cmp(sa).then_with(|| {
                    self.entries[*ia]
                        .name_lower
                        .cmp(&self.entries[*ib].name_lower)
                })
            });
            scored.truncate(limit);
        }

        scored.sort_by(|(sa, ia), (sb, ib)| {
            sb.cmp(sa).then_with(|| {
                self.entries[*ia]
                    .name_lower
                    .cmp(&self.entries[*ib].name_lower)
            })
        });

        Some(
            scored
                .into_iter()
                .map(|(_, idx)| {
                    let e = &self.entries[idx];
                    FileSearchHit {
                        name: e.name.to_string(),
                        full_path: self.resolve_path(e.dir_idx, &e.name),
                        is_dir: e.is_dir,
                    }
                })
                .collect(),
        )
    }
}
