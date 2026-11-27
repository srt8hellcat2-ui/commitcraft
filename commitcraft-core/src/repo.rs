use std::path::{Path, PathBuf};

use gix::status::{tree_index::TrackRenames, Item, UntrackedFiles};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{operation}: {source}")]
    Read {
        operation: &'static str,
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("This repository has no working directory")]
    Bare,
    #[error("Invalid repository path: {0}")]
    InvalidPath(PathBuf),
    #[error("Invalid Git index entry mode: {0:o}")]
    IndexMode(u32),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) trait ReadContext<T> {
    fn reading(self, operation: &'static str) -> Result<T>;
}

impl<T, E> ReadContext<T> for std::result::Result<T, E>
where
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    fn reading(self, operation: &'static str) -> Result<T> {
        self.map_err(|source| Error::Read {
            operation,
            source: source.into(),
        })
    }
}

pub struct Repo {
    pub(crate) inner: gix::Repository,
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub author: String,
    pub date: i64,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct Status {
    pub staged: Vec<PathBuf>,
    pub unstaged: Vec<PathBuf>,
}

impl Repo {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let inner = gix::discover(path).reading("Open repository")?;
        if inner.workdir().is_none() {
            return Err(Error::Bare);
        }
        Ok(Self { inner })
    }

    pub fn workdir(&self) -> Result<&Path> {
        self.inner.workdir().ok_or(Error::Bare)
    }

    pub fn status(&self) -> Result<Status> {
        let iter = self
            .inner
            .status(gix::progress::Discard)
            .reading("Read status")?
            .untracked_files(UntrackedFiles::Files)
            .tree_index_track_renames(TrackRenames::Disabled)
            .index_worktree_rewrites(None)
            .into_iter(None)
            .reading("Read status")?;
        let mut status = Status::default();
        for item in iter {
            let item = item.reading("Read status entry")?;
            let path = gix::path::try_from_bstr(item.location())
                .reading("Decode Git path")?
                .into_owned();
            match item {
                Item::TreeIndex(_) => status.staged.push(path),
                Item::IndexWorktree(_) => status.unstaged.push(path),
            }
        }
        status.staged.sort();
        status.staged.dedup();
        status.unstaged.sort();
        status.unstaged.dedup();
        Ok(status)
    }

    pub fn is_unborn(&self) -> Result<bool> {
        Ok(self.inner.head().reading("Read HEAD")?.is_unborn())
    }

    pub fn log(&self, max: usize) -> Result<Vec<Commit>> {
        let mut tips = Vec::new();
        if !self.is_unborn()? {
            tips.push(self.inner.head_id().reading("Read HEAD")?.detach());
        }
        for reference in self
            .inner
            .references()
            .reading("Read refs")?
            .local_branches()
            .reading("Read branches")?
        {
            let mut reference = reference.reading("Read branch")?;
            let id = reference.peel_to_id().reading("Read branch tip")?.detach();
            if !tips.contains(&id) {
                tips.push(id);
            }
        }
        self.inner
            .rev_walk(tips)
            .all()
            .reading("Walk history")?
            .take(max)
            .map(|info| {
                let info = info.reading("Read revision")?;
                let commit = info.object().reading("Read commit")?;
                let author = commit.author().reading("Read author")?;
                Ok(Commit {
                    sha: commit.id.to_string(),
                    parents: commit.parent_ids().map(|id| id.to_string()).collect(),
                    author: author.name.to_string(),
                    date: author.time().reading("Read author date")?.seconds,
                    message: commit.message_raw_sloppy().to_string(),
                })
            })
            .collect()
    }

    pub fn branches(&self) -> Result<Vec<String>> {
        let mut branches = self
            .inner
            .references()
            .reading("Read refs")?
            .local_branches()
            .reading("Read branches")?
            .map(|reference| {
                Ok(reference
                    .reading("Read branch")?
                    .name()
                    .shorten()
                    .to_string())
            })
            .collect::<Result<Vec<_>>>()?;
        branches.sort();
        Ok(branches)
    }

    pub fn current_branch(&self) -> Result<Option<String>> {
        Ok(self
            .inner
            .head_name()
            .reading("Read current branch")?
            .map(|name| name.shorten().to_string()))
    }
}
