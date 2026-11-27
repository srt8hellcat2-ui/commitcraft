use std::{
    convert::Infallible,
    ops::ControlFlow,
    path::{Path, PathBuf},
};

use crate::{
    craft::committed_file,
    diff::{classify, Diff},
    repo::{ReadContext, Repo, Result},
    FileContents, FileDiff,
};

/// Paths whose tree entries differ between two committed snapshots.
pub fn files(repo: &Repo, before: &str, after: &str) -> Result<Vec<PathBuf>> {
    let tree = |sha: &str| {
        let id = gix::ObjectId::from_hex(sha.as_bytes()).reading("Decode commit id")?;
        repo.inner
            .find_commit(id)
            .reading("Read compared commit")?
            .tree()
            .reading("Read compared tree")
    };
    let before = tree(before)?;
    let after = tree(after)?;
    let mut paths = Vec::new();
    before
        .changes()
        .reading("Prepare comparison")?
        .options(|options| {
            options.track_path().track_rewrites(None);
        })
        .for_each_to_obtain_tree(&after, |change| {
            if !change.entry_mode().is_tree() {
                paths.push(change.location().to_owned());
            }
            Ok::<_, Infallible>(ControlFlow::Continue(()))
        })
        .reading("Compare commits")?;
    let mut paths = paths
        .into_iter()
        .map(|path| gix::path::try_from_bstring(path).reading("Decode Git path"))
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    paths.dedup();
    Ok(paths)
}

pub fn versions(
    repo: &Repo,
    before: &str,
    after: &str,
    path: &Path,
) -> Result<(FileContents, FileContents)> {
    Ok((
        committed_file(repo, before, path)?,
        committed_file(repo, after, path)?,
    ))
}

pub fn diff(repo: &Repo, before: &str, after: &str, path: &Path) -> Result<FileDiff> {
    let (old, new) = versions(repo, before, after, path)?;
    let diff = classify(path, old.as_deref(), new.as_deref());
    let (old_image, new_image) = if matches!(diff, Diff::Image { .. }) {
        (old, new)
    } else {
        (None, None)
    };
    Ok(FileDiff {
        diff,
        old_image,
        new_image,
    })
}
