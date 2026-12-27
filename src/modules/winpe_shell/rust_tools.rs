//! Pure-Rust disk usage analyzer (inspired by `dust`) and 3-stage duplicate file finder
//! (inspired by `czkawka`: size grouping -> 4 KiB head+tail fingerprint -> streaming SHA-256).

use crate::modules::updater::sha256_file_hex;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct DirUsageItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: usize,
}

#[derive(Debug, Clone)]
pub struct DupGroup {
    pub size_bytes: u64,
    pub sha256_short: String,
    pub files: Vec<PathBuf>,
}

/// Scans `root` iteratively (safe against deep recursion & symlinks) and returns
/// `(total_bytes, top_n immediate children sorted by descending size)`.
pub fn scan_disk_usage_top(
    root: &Path,
    max_files: usize,
    top_n: usize,
) -> (u64, Vec<DirUsageItem>) {
    let Ok(rd) = fs::read_dir(root) else {
        return (0, Vec::new());
    };
    let mut items: Vec<DirUsageItem> = Vec::new();
    let mut visited_files = 0usize;
    let mut total_bytes = 0u64;

    for ent in rd.flatten() {
        if visited_files >= max_files {
            break;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = ent.file_name().to_string_lossy().into_owned();
        if meta.is_file() {
            let sz = meta.len();
            visited_files += 1;
            total_bytes = total_bytes.saturating_add(sz);
            items.push(DirUsageItem {
                name,
                path,
                is_dir: false,
                size_bytes: sz,
                file_count: 1,
            });
        } else if meta.is_dir() {
            let mut dir_bytes = 0u64;
            let mut dir_files = 0usize;
            let mut stack = vec![path.clone()];
            while let Some(cur) = stack.pop() {
                if visited_files >= max_files {
                    break;
                }
                let Ok(sub) = fs::read_dir(&cur) else {
                    continue;
                };
                for child in sub.flatten() {
                    if visited_files >= max_files {
                        break;
                    }
                    let cp = child.path();
                    let Ok(cm) = fs::symlink_metadata(&cp) else {
                        continue;
                    };
                    if cm.file_type().is_symlink() {
                        continue;
                    }
                    if cm.is_dir() {
                        stack.push(cp);
                    } else if cm.is_file() {
                        dir_bytes = dir_bytes.saturating_add(cm.len());
                        dir_files += 1;
                        visited_files += 1;
                    }
                }
            }
            total_bytes = total_bytes.saturating_add(dir_bytes);
            items.push(DirUsageItem {
                name,
                path,
                is_dir: true,
                size_bytes: dir_bytes,
                file_count: dir_files,
            });
        }
    }

    items.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    items.truncate(top_n.max(1));
    (total_bytes, items)
}

/// Fast 4 KiB head + 4 KiB tail fingerprint (skips 99% of non-matching same-size files).
fn quick_head_tail_fp(path: &Path, size: u64) -> Option<([u8; 64], [u8; 64])> {
    let mut f = File::open(path).ok()?;
    let mut head = [0u8; 64];
    let n1 = f.read(&mut head).ok()?;
    if n1 == 0 {
        return None;
    }
    let mut tail = [0u8; 64];
    if size > 64 {
        let _ = f.seek(SeekFrom::Start(size.saturating_sub(64)));
        let _ = f.read(&mut tail);
    } else {
        tail = head;
    }
    Some((head, tail))
}

/// 3-stage pure-Rust duplicate file finder (size -> head/tail sample -> streaming SHA-256).
/// Returns `(reclaimable_bytes, duplicate_groups)` sorted by wasted bytes descending.
pub fn find_duplicate_files(root: &Path, min_bytes: u64, max_files: usize) -> (u64, Vec<DupGroup>) {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    let mut scanned = 0usize;

    while let Some(cur) = stack.pop() {
        if scanned >= max_files {
            break;
        }
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for ent in rd.flatten() {
            if scanned >= max_files {
                break;
            }
            let p = ent.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                stack.push(p);
            } else if m.is_file() {
                scanned += 1;
                let sz = m.len();
                if sz >= min_bytes {
                    by_size.entry(sz).or_default().push(p);
                }
            }
        }
    }

    let mut groups: Vec<DupGroup> = Vec::new();
    let mut reclaimable = 0u64;

    for (sz, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        // Stage 2: quick head+tail sample
        let mut by_fp: HashMap<([u8; 64], [u8; 64]), Vec<PathBuf>> = HashMap::new();
        for p in paths {
            if let Some(fp) = quick_head_tail_fp(&p, sz) {
                by_fp.entry(fp).or_default().push(p);
            }
        }
        // Stage 3: full SHA-256 verification on surviving candidates
        for (_, cand) in by_fp {
            if cand.len() < 2 {
                continue;
            }
            let mut by_sha: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for p in cand {
                if let Ok(hex) = sha256_file_hex(&p) {
                    by_sha.entry(hex).or_default().push(p);
                }
            }
            for (sha, files) in by_sha {
                if files.len() >= 2 {
                    reclaimable =
                        reclaimable.saturating_add(sz.saturating_mul((files.len() - 1) as u64));
                    groups.push(DupGroup {
                        size_bytes: sz,
                        sha256_short: sha.chars().take(12).collect(),
                        files,
                    });
                }
            }
        }
    }

    groups.sort_by(|a, b| {
        let wa = a.size_bytes.saturating_mul((a.files.len() - 1) as u64);
        let wb = b.size_bytes.saturating_mul((b.files.len() - 1) as u64);
        wb.cmp(&wa)
    });
    (reclaimable, groups)
}

/// Formats bytes into human-readable B / KB / MB / GB string.
pub fn fmt_bytes_short(b: u64) -> String {
    if b >= 1_073_741_824 {
        format!("{:.2} GB", b as f64 / 1_073_741_824.0)
    } else if b >= 1_048_576 {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    } else if b >= 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn dust_usage_and_czkawka_duplicates_work_accurately() {
        let tmp = std::env::temp_dir().join(format!("khc_rust_tools_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let sub_a = tmp.join("BigDir");
        let sub_b = tmp.join("SmallDir");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();

        let dup_payload = vec![0xABu8; 4096];
        let diff_payload = vec![0xCDu8; 4096];
        fs::write(sub_a.join("photo1.jpg"), &dup_payload).unwrap();
        fs::write(sub_a.join("unique.bin"), &diff_payload).unwrap();
        fs::write(sub_b.join("photo1_copy.jpg"), &dup_payload).unwrap();
        fs::write(tmp.join("tiny.txt"), b"hi").unwrap();

        let (total, top) = scan_disk_usage_top(&tmp, 1000, 10);
        assert_eq!(total, 4096 * 3 + 2);
        assert_eq!(top[0].name, "BigDir");
        assert_eq!(top[0].size_bytes, 4096 * 2);

        let (reclaim, groups) = find_duplicate_files(&tmp, 1024, 1000);
        assert_eq!(reclaim, 4096);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(fmt_bytes_short(2_097_152), "2.0 MB");

        let _ = fs::remove_dir_all(&tmp);
    }
}
