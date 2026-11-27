use std::path::Path;

use commitcraft_core::repo::Repo;
#[cfg(feature = "video")]
use commitcraft_core::WorktreeSide;

#[cfg(feature = "video")]
use crate::jobs::Source;

#[cfg(feature = "video")]
pub fn video_candidate(
    repo: &Repo,
    source: &Source,
    path: &Path,
) -> anyhow::Result<Option<commitcraft_core::FileDiff>> {
    use commitcraft_core::{
        diff::{classify, Diff},
        FileDiff,
    };
    use commitcraft_creative::video_diff::is_video_path;

    if !is_video_path(path) {
        return Ok(None);
    }
    let (old, new) = match source {
        Source::Staged => repo.worktree_file_versions(WorktreeSide::Staged, path)?,
        Source::Unstaged => repo.worktree_file_versions(WorktreeSide::Unstaged, path)?,
        Source::Commit(sha) => repo.commit_file_versions(sha, path)?,
        Source::Compare(pair) => {
            commitcraft_core::comparison::versions(repo, &pair.before, &pair.after, path)?
        }
    };
    let diff = classify(path, old.as_deref(), new.as_deref());
    let (old_image, new_image) = if matches!(diff, Diff::LfsPointer { .. }) {
        (None, None)
    } else {
        (old, new)
    };
    Ok(Some(FileDiff {
        diff,
        old_image,
        new_image,
    }))
}

#[cfg(feature = "video")]
pub fn decode_video(
    path: &Path,
    old: &[u8],
    new: &[u8],
) -> anyhow::Result<commitcraft_creative::video_diff::VideoSamples> {
    let files = tempfile::tempdir()?;
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    let before = files.path().join(format!("before.{ext}"));
    let after = files.path().join(format!("after.{ext}"));
    std::fs::write(&before, old)?;
    std::fs::write(&after, new)?;
    Ok(commitcraft_creative::video_diff::VideoSamples::extract(
        &before, &after,
    )?)
}

#[cfg(feature = "3d")]
pub fn model_thumbnail(repo: &Repo, sha: &str, path: &Path, size: u32) -> Option<egui::ColorImage> {
    use commitcraft_core::craft::committed_file;
    use commitcraft_creative::model_preview::{is_model_path, render_bytes};

    if !is_model_path(path) {
        return None;
    }
    let bytes = committed_file(repo, sha, path).ok()??;
    let parent = path.parent()?;
    render_bytes(path, &bytes, size, |relative| {
        committed_file(repo, sha, &parent.join(relative))
            .ok()
            .flatten()
    })
}
