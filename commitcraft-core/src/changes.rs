use std::{
    convert::Infallible,
    fs, io,
    ops::ControlFlow,
    path::{Component, Path, PathBuf},
};

use gix::{objs::tree::EntryMode, Tree};

use crate::{
    diff::{classify, Diff},
    repo::{Error, ReadContext, Repo, Result},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorktreeSide {
    Staged,
    Unstaged,
}

#[derive(Debug)]
pub struct FileDiff {
    pub diff: Diff,
    pub old_image: Option<Vec<u8>>,
    pub new_image: Option<Vec<u8>>,
}

pub type FileContents = Option<Vec<u8>>;

struct FileVersions {
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
}

impl FileDiff {
    fn new(path: &Path, old: Option<Vec<u8>>, new: Option<Vec<u8>>) -> Self {
        let diff = classify(path, old.as_deref(), new.as_deref());
        let (old_image, new_image) = if matches!(diff, Diff::Image { .. }) {
            (old, new)
        } else {
            (None, None)
        };
        Self {
            diff,
            old_image,
            new_image,
        }
    }
}

impl Repo {
    pub fn diff_staged(&self, path: &Path) -> Result<FileDiff> {
        self.worktree_diff(WorktreeSide::Staged, path)
    }

    pub fn diff_unstaged(&self, path: &Path) -> Result<FileDiff> {
        self.worktree_diff(WorktreeSide::Unstaged, path)
    }

    pub fn diff_commit(&self, sha: &str, path: &Path) -> Result<FileDiff> {
        let (old, new) = self.commit_file_versions(sha, path)?;
        Ok(FileDiff::new(path, old, new))
    }

    pub fn commit_file_versions(
        &self,
        sha: &str,
        path: &Path,
    ) -> Result<(FileContents, FileContents)> {
        let (old, new) = self.commit_trees(sha)?;
        Ok((tree_blob(&old, path)?, tree_blob(&new, path)?))
    }

    pub fn worktree_file_versions(
        &self,
        side: WorktreeSide,
        path: &Path,
    ) -> Result<(FileContents, FileContents)> {
        let FileVersions { old, new } = self.worktree_blobs(side, path)?;
        Ok((old, new))
    }

    pub fn commit_files(&self, sha: &str) -> Result<Vec<PathBuf>> {
        let (old, new) = self.commit_trees(sha)?;
        let mut paths = Vec::new();
        old.changes()
            .reading("Prepare tree diff")?
            .options(|options| {
                options.track_path().track_rewrites(None);
            })
            .for_each_to_obtain_tree(&new, |change| {
                if !change.entry_mode().is_tree() {
                    paths.push(change.location().to_owned());
                }
                Ok::<_, Infallible>(ControlFlow::Continue(()))
            })
            .reading("Compare commit with first parent")?;
        let mut paths = paths
            .into_iter()
            .map(|path| gix::path::try_from_bstring(path).reading("Decode Git path"))
            .collect::<Result<Vec<_>>>()?;
        paths.sort();
        Ok(paths)
    }

    pub fn commit_preview(&self, sha: &str, path: &Path) -> Result<Option<Vec<u8>>> {
        let (old, new) = self.commit_trees(sha)?;
        let current = tree_blob(&new, path)?;
        if current.is_some() {
            return Ok(current);
        }
        tree_blob(&old, path)
    }

    pub fn worktree_preview(&self, side: WorktreeSide, path: &Path) -> Result<Option<Vec<u8>>> {
        let FileVersions { old, new } = self.worktree_blobs(side, path)?;
        Ok(new.or(old))
    }

    fn commit_trees(&self, sha: &str) -> Result<(Tree<'_>, Tree<'_>)> {
        let id = gix::ObjectId::from_hex(sha.as_bytes()).reading("Decode commit id")?;
        let commit = self.inner.find_commit(id).reading("Read commit")?;
        let old = match commit.parent_ids().next() {
            Some(id) => self
                .inner
                .find_commit(id)
                .reading("Read parent")?
                .tree()
                .reading("Read parent tree")?,
            None => self.inner.empty_tree(),
        };
        let new = commit.tree().reading("Read commit tree")?;
        Ok((old, new))
    }

    fn worktree_diff(&self, side: WorktreeSide, path: &Path) -> Result<FileDiff> {
        let FileVersions { old, new } = self.worktree_blobs(side, path)?;
        Ok(FileDiff::new(path, old, new))
    }

    fn worktree_blobs(&self, side: WorktreeSide, path: &Path) -> Result<FileVersions> {
        let index = self.inner.index_or_empty().reading("Read index")?;
        let index_path = gix::path::try_into_bstr(path).reading("Encode Git path")?;
        let index_path = gix::path::to_unix_separators_on_windows(index_path);
        let indexed = index
            .entry_by_path(&index_path)
            .map(|entry| {
                let mode = EntryMode::try_from(entry.mode.bits()).map_err(Error::IndexMode)?;
                blob(&self.inner, mode, entry.id)
            })
            .transpose()?
            .flatten();
        match side {
            WorktreeSide::Staged => {
                let head = self
                    .inner
                    .head_tree_id_or_empty()
                    .reading("Read HEAD tree")?;
                let head = self.inner.find_tree(head).reading("Read HEAD tree")?;
                Ok(FileVersions {
                    old: tree_blob(&head, path)?,
                    new: indexed,
                })
            }
            WorktreeSide::Unstaged => Ok(FileVersions {
                old: indexed,
                new: read_worktree(self.workdir()?, path)?,
            }),
        }
    }
}

fn tree_blob(tree: &Tree<'_>, path: &Path) -> Result<Option<Vec<u8>>> {
    match tree
        .lookup_entry_by_path(path)
        .reading("Find path in tree")?
    {
        Some(entry) => blob(tree.repo, entry.mode(), entry.object_id()),
        None => Ok(None),
    }
}

fn blob(repo: &gix::Repository, mode: EntryMode, id: gix::ObjectId) -> Result<Option<Vec<u8>>> {
    if !mode.is_blob_or_symlink() {
        return Ok(None);
    }
    let mut blob = repo.find_blob(id).reading("Read Git blob")?;
    Ok(Some(std::mem::take(&mut blob.data)))
}

fn read_worktree(root: &Path, path: &Path) -> Result<Option<Vec<u8>>> {
    if !path
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(Error::InvalidPath(path.to_owned()));
    }
    let file = root.join(path);
    let root = root.canonicalize().reading("Resolve repository root")?;
    // Never follow a symlink to a file outside the working tree.
    let result = (|| -> io::Result<Option<Vec<u8>>> {
        let Some(parent) = file.parent() else {
            return Ok(None);
        };
        if !parent.canonicalize()?.starts_with(&root) {
            return Ok(None);
        }
        let kind = fs::symlink_metadata(&file)?.file_type();
        if kind.is_symlink() {
            return Ok(Some(
                fs::read_link(file)?.into_os_string().into_encoded_bytes(),
            ));
        }
        if kind.is_file() {
            return fs::read(file).map(Some);
        }
        Ok(None)
    })();
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        result => result.reading("Read working tree file"),
    }
}
