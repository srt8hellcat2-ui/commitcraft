use std::path::{Path, PathBuf};

use similar::{ChangeTag, TextDiff};

use crate::lfs::parse_lfs_pointer;

pub use similar::ChangeTag as LineKind;

#[derive(Debug)]
pub enum Diff {
    Text {
        old: String,
        new: String,
        hunks: Vec<Hunk>,
    },
    Binary {
        old_size: usize,
        new_size: usize,
    },
    Image {
        old_path: Option<PathBuf>,
        new_path: Option<PathBuf>,
    },
    LfsPointer {
        oid: String,
        size: u64,
    },
}

#[derive(Debug)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<(ChangeTag, String)>,
}

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "tif" | "tiff" | "exr" | "qoi"
            )
        })
}

pub fn classify(path: &Path, old: Option<&[u8]>, new: Option<&[u8]>) -> Diff {
    if let Some(meta) = new
        .and_then(parse_lfs_pointer)
        .or_else(|| old.and_then(parse_lfs_pointer))
    {
        return Diff::LfsPointer {
            oid: meta.oid,
            size: meta.size,
        };
    }
    if is_image_path(path) {
        return Diff::Image {
            old_path: old.map(|_| path.to_owned()),
            new_path: new.map(|_| path.to_owned()),
        };
    }
    let old = old.unwrap_or_default();
    let new = new.unwrap_or_default();
    if let (Ok(old), Ok(new)) = (std::str::from_utf8(old), std::str::from_utf8(new)) {
        if !old.contains('\0') && !new.contains('\0') {
            let hunks = TextDiff::from_lines(old, new)
                .unified_diff()
                .iter_hunks()
                .map(|hunk| Hunk {
                    header: hunk.header().to_string(),
                    lines: hunk
                        .iter_changes()
                        .map(|line| (line.tag(), line.value().to_owned()))
                        .collect(),
                })
                .collect();
            return Diff::Text {
                old: old.to_owned(),
                new: new.to_owned(),
                hunks,
            };
        }
    }
    Diff::Binary {
        old_size: old.len(),
        new_size: new.len(),
    }
}
