//! Extract Solution: read a Power Automate solution ZIP (or an already
//! unpacked folder) into memory.
//!
//! Entries are read into memory and never written to disk, so path traversal
//! ("zip slip") entries cannot escape anywhere. Size limits guard against
//! zip bombs.

use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::Path;

const MAX_ENTRIES: usize = 20_000;
const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct SolutionFiles {
    /// Normalised (forward slash, no leading slash) path -> content.
    pub files: BTreeMap<String, Vec<u8>>,
    pub warnings: Vec<String>,
}

impl SolutionFiles {
    pub fn insert(&mut self, name: &str, bytes: Vec<u8>) {
        self.files.insert(normalize_path(name), bytes);
    }

    /// Paths whose lower-cased form satisfies `pred`.
    pub fn paths_where(&self, pred: impl Fn(&str) -> bool) -> Vec<String> {
        self.files
            .keys()
            .filter(|p| pred(&p.to_ascii_lowercase()))
            .cloned()
            .collect()
    }

    pub fn text(&self, path: &str) -> Option<String> {
        self.files.get(path).map(|b| crate::util::bytes_to_text(b))
    }
}

pub fn normalize_path(name: &str) -> String {
    name.replace('\\', "/").trim_start_matches('/').to_string()
}

pub fn load(path: &Path) -> Result<SolutionFiles> {
    if path.is_dir() {
        from_dir(path)
    } else if path.is_file() {
        from_zip(path)
    } else {
        bail!("solution path not found: {}", path.display());
    }
}

pub fn from_zip(path: &Path) -> Result<SolutionFiles> {
    let file = fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .with_context(|| format!("{} is not a valid ZIP archive", path.display()))?;
    if archive.len() > MAX_ENTRIES {
        bail!("archive has {} entries (limit {MAX_ENTRIES})", archive.len());
    }

    let mut out = SolutionFiles::default();
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .with_context(|| format!("reading entry #{i} of {}", path.display()))?;
        if entry.is_dir() {
            continue;
        }
        let name = normalize_path(entry.name());
        if name.split('/').any(|p| p == "..") || name.contains(':') {
            out.warnings
                .push(format!("skipped suspicious entry path '{name}'"));
            continue;
        }
        if entry.size() > MAX_ENTRY_BYTES {
            out.warnings
                .push(format!("skipped '{name}': larger than {} MB", MAX_ENTRY_BYTES >> 20));
            continue;
        }
        let mut buf = Vec::new();
        entry
            .by_ref()
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut buf)
            .with_context(|| format!("decompressing '{name}'"))?;
        if buf.len() as u64 > MAX_ENTRY_BYTES {
            out.warnings
                .push(format!("skipped '{name}': larger than {} MB", MAX_ENTRY_BYTES >> 20));
            continue;
        }
        total += buf.len() as u64;
        if total > MAX_TOTAL_BYTES {
            bail!("archive expands beyond {} MB; refusing to continue", MAX_TOTAL_BYTES >> 20);
        }
        out.files.insert(name, buf);
    }
    Ok(out)
}

pub fn from_dir(root: &Path) -> Result<SolutionFiles> {
    let mut out = SolutionFiles::default();
    let mut total: u64 = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry?;
            let path = entry.path();
            let ft = entry.file_type()?;
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(path);
                continue;
            }
            let len = entry.metadata()?.len();
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            if len > MAX_ENTRY_BYTES {
                out.warnings.push(format!("skipped '{rel}': larger than limit"));
                continue;
            }
            total += len;
            if total > MAX_TOTAL_BYTES || out.files.len() >= MAX_ENTRIES {
                bail!("folder exceeds size/entry limits");
            }
            out.insert(&rel, fs::read(&path)?);
        }
    }
    Ok(out)
}
