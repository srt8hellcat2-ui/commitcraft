use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
};

use anyhow::{Context, Result};
use commitcraft_core::{
    diff::{is_image_path, Diff},
    graph::CommitGraph,
    lfs::{FetchError, LfsFetcher, LfsMeta, Progress},
    ops::GitOps,
    repo::{Commit, Repo, Status},
    FileDiff, WorktreeSide,
};
use commitcraft_creative::{
    image_diff::pixel_difference,
    thumbnail::{color_image, generate_from_bytes},
};
use egui::ColorImage;
use tokio::{runtime::Runtime, task::JoinHandle};

use crate::history_state::CommitPair;

pub struct JobRunner {
    sender: mpsc::Sender<Event>,
    receiver: mpsc::Receiver<Event>,
    runtime: Runtime,
    context: egui::Context,
}

impl JobRunner {
    pub fn new(context: egui::Context) -> Result<Self> {
        let (sender, receiver) = mpsc::channel();
        Ok(Self {
            sender,
            receiver,
            runtime: Runtime::new()?,
            context,
        })
    }

    pub fn watch<T: Send + 'static>(
        &self,
        handle: JoinHandle<Result<T>>,
        event: impl FnOnce(Result<T>) -> Event + Send + 'static,
    ) {
        let sender = self.sender.clone();
        let context = self.context.clone();
        self.runtime.spawn(async move {
            let result = handle
                .await
                .context("Background task stopped")
                .and_then(|result| result);
            if sender.send(event(result)).is_ok() {
                context.request_repaint();
            }
        });
    }

    pub fn read<T: Send + 'static>(
        &self,
        task: impl FnOnce() -> Result<T> + Send + 'static,
        event: impl FnOnce(Result<T>) -> Event + Send + 'static,
    ) {
        self.watch(self.runtime.spawn_blocking(task), event);
    }

    pub fn mutate(&self, root: PathBuf, action: Action, depth: usize) {
        self.watch(
            self.runtime.spawn(async move {
                let git = GitOps::new(root.clone());
                let result = match &action {
                    Action::Stage(path) => git.stage(path).await,
                    Action::Unstage(path, unborn) => git.unstage(path, *unborn).await,
                    Action::Commit(message) => git.commit(message).await,
                    Action::Switch(branch) => git.switch(branch).await,
                    Action::Create(branch) => git.create_branch(branch).await,
                    Action::Delete(branch) => git.delete_branch(branch).await,
                    Action::Restore(sha, path) => git.restore_version(sha, path).await,
                    Action::Push => git.push().await,
                    Action::Pull => git.pull().await,
                };
                let refresh = tokio::task::spawn_blocking(move || Snapshot::load(&root, depth));
                Ok(Mutation {
                    action,
                    command: result.map(|_| ()).map_err(anyhow::Error::from),
                    snapshot: refresh.await.context("Repository refresh stopped")?,
                })
            }),
            |result| Event::Mutation(Box::new(result)),
        );
    }

    pub fn fetch_lfs(
        &self,
        root: PathBuf,
        path: PathBuf,
        object: LfsMeta,
    ) -> tokio::sync::watch::Sender<bool> {
        let (cancel, receiver) = tokio::sync::watch::channel(false);
        let sender = self.sender.clone();
        let ctx = self.context.clone();
        let job = self.runtime.spawn(async move {
            Ok(LfsFetcher::new(root)
                .fetch(&path, &[object], receiver, |progress| {
                    if sender.send(Event::LfsProgress(progress)).is_ok() {
                        ctx.request_repaint();
                    }
                })
                .await)
        });
        self.watch(job, Event::LfsFinished);
        cancel
    }

    pub fn search_path(&self, root: PathBuf, path: String, generation: u64) -> JoinHandle<()> {
        let sender = self.sender.clone();
        let ctx = self.context.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(140)).await;
            let result = GitOps::new(root)
                .commits_touching(&path)
                .await
                .map(|commits| commits.into_iter().collect())
                .map_err(anyhow::Error::from);
            if sender.send(Event::Search(generation, result)).is_ok() {
                ctx.request_repaint();
            }
        })
    }

    pub fn poll(&self) -> Option<Event> {
        self.receiver.try_recv().ok()
    }
}

pub enum Event {
    Repository(Box<Result<Snapshot>>),
    Mutation(Box<Result<Mutation>>),
    Preview(u64, Result<Previews>),
    Selection(u64, Box<Result<Detail>>),
    Search(u64, Result<std::collections::HashSet<String>>),
    Export(Result<Option<PathBuf>>),
    Terminal(Result<()>),
    LfsProgress(Progress),
    LfsFinished(Result<std::result::Result<(), FetchError>>),
}

pub enum Action {
    Stage(PathBuf),
    Unstage(PathBuf, bool),
    Commit(String),
    Switch(String),
    Create(String),
    Delete(String),
    Restore(String, PathBuf),
    Push,
    Pull,
}

impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Stage(_) => "File staged",
            Self::Unstage(..) => "File unstaged",
            Self::Commit(_) => "Commit created",
            Self::Switch(_) => "Branch switched",
            Self::Create(_) => "Branch created",
            Self::Delete(_) => "Branch deleted",
            Self::Restore(..) => "Version restored and staged",
            Self::Push => "Push complete",
            Self::Pull => "Pull complete",
        }
    }
}

pub struct Mutation {
    pub action: Action,
    pub command: Result<()>,
    pub snapshot: Result<Snapshot>,
}

pub struct Snapshot {
    pub root: PathBuf,
    pub status: Status,
    pub commits: Vec<Commit>,
    pub graph: CommitGraph,
    pub branches: Vec<String>,
    pub current: Option<String>,
    pub unborn: bool,
}

impl Snapshot {
    pub fn load(path: &Path, depth: usize) -> Result<Self> {
        let repo = Repo::open(path).with_context(|| format!("Open {}", path.display()))?;
        let commits = repo.log(depth)?;
        let graph = CommitGraph::new(&commits);
        Ok(Self {
            root: repo.workdir()?.canonicalize()?,
            status: repo.status()?,
            commits,
            graph,
            branches: repo.branches()?,
            current: repo.current_branch()?,
            unborn: repo.is_unborn()?,
        })
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Source {
    Staged,
    Unstaged,
    Commit(String),
    Compare(CommitPair),
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Selection {
    pub source: Source,
    pub file: Option<PathBuf>,
}

pub struct Detail {
    pub files: Vec<PathBuf>,
    pub selected: PathBuf,
    pub diff: Option<Diff>,
    pub before: Option<Decoded>,
    pub after: Option<Decoded>,
    pub delta: Option<ColorImage>,
    pub versions: Vec<Version>,
    pub projects: Vec<(PathBuf, commitcraft_core::craft::CraftMeta)>,
    #[cfg(feature = "video")]
    pub video: Option<Result<commitcraft_creative::video_diff::VideoSamples, String>>,
}

pub struct Version {
    pub sha: String,
    pub date: i64,
    pub image: Option<ColorImage>,
}

pub enum Decoded {
    Image(ColorImage),
    Unreadable,
}

impl Detail {
    pub fn load(
        root: &Path,
        selection: Selection,
        depth: usize,
        thumbnail_size: u32,
    ) -> Result<Self> {
        let repo = Repo::open(root)?;
        let files = match &selection.source {
            Source::Commit(sha) => repo.commit_files(sha)?,
            Source::Compare(pair) => {
                commitcraft_core::comparison::files(&repo, &pair.before, &pair.after)?
            }
            _ => Vec::new(),
        };
        let file = selection
            .file
            .or_else(|| files.iter().find(|path| is_image_path(path)).cloned())
            .or_else(|| files.first().cloned());
        let Some(selected) = file else {
            return Ok(Self {
                files,
                selected: PathBuf::new(),
                diff: None,
                before: None,
                after: None,
                delta: None,
                versions: Vec::new(),
                projects: Vec::new(),
                #[cfg(feature = "video")]
                video: None,
            });
        };
        let projects = match &selection.source {
            Source::Commit(sha) => commitcraft_core::craft::touched_projects(&repo, sha, &files)?,
            _ => Vec::new(),
        };
        #[cfg(feature = "video")]
        let video_input = crate::media::video_candidate(&repo, &selection.source, &selected)?;
        #[cfg(not(feature = "video"))]
        let video_input: Option<FileDiff> = None;
        let is_video = video_input.is_some();
        let FileDiff {
            diff,
            old_image,
            new_image,
        } = if let Some(versions) = video_input {
            versions
        } else {
            match &selection.source {
                Source::Staged => repo.diff_staged(&selected)?,
                Source::Unstaged => repo.diff_unstaged(&selected)?,
                Source::Commit(sha) => repo.diff_commit(sha, &selected)?,
                Source::Compare(pair) => {
                    commitcraft_core::comparison::diff(&repo, &pair.before, &pair.after, &selected)?
                }
            }
        };
        #[cfg(feature = "video")]
        let video = if is_video {
            old_image
                .as_deref()
                .zip(new_image.as_deref())
                .map(|(old, new)| {
                    crate::media::decode_video(&selected, old, new)
                        .map_err(|error| format!("{error:#}"))
                })
        } else {
            None
        };
        let decode = |bytes: Vec<u8>| {
            generate_from_bytes(&selected, &bytes, 2048).map_or(Decoded::Unreadable, |image| {
                Decoded::Image(color_image(image))
            })
        };
        let (before, after) = if is_video {
            (None, None)
        } else {
            (old_image.map(decode), new_image.map(decode))
        };
        fn color(decoded: Option<&Decoded>) -> Option<&ColorImage> {
            match decoded {
                Some(Decoded::Image(image)) => Some(image),
                _ => None,
            }
        }
        let delta = if matches!(before, Some(Decoded::Unreadable))
            || matches!(after, Some(Decoded::Unreadable))
        {
            None
        } else {
            pixel_difference(color(before.as_ref()), color(after.as_ref()))
        };
        let versions = if !matches!(selection.source, Source::Compare(_))
            && matches!(diff, Diff::Image { .. } | Diff::LfsPointer { .. })
            && is_image_path(&selected)
        {
            image_versions(&repo, &selected, depth, thumbnail_size)?
        } else {
            Vec::new()
        };
        Ok(Self {
            files,
            selected,
            diff: Some(diff),
            before,
            after,
            delta,
            versions,
            projects,
            #[cfg(feature = "video")]
            video,
        })
    }
}

#[derive(Default)]
pub struct Previews {
    pub history: HashMap<String, ColorImage>,
    pub status: HashMap<Selection, ColorImage>,
    pub variations: HashMap<String, ColorImage>,
}

impl Previews {
    pub fn load(root: &Path, commits: Vec<String>, status: Status, size: u32) -> Result<Self> {
        let repo = Repo::open(root)?;
        let mut previews = Self::default();
        for (source, side, paths) in [
            (Source::Staged, WorktreeSide::Staged, status.staged),
            (Source::Unstaged, WorktreeSide::Unstaged, status.unstaged),
        ] {
            for path in paths.into_iter().filter(|path| is_image_path(path)) {
                if let Some(image) = preview(&path, repo.worktree_preview(side, &path), size) {
                    previews.status.insert(
                        Selection {
                            source: source.clone(),
                            file: Some(path),
                        },
                        image,
                    );
                }
            }
        }
        for sha in commits {
            if let Ok(files) = repo.commit_files(&sha) {
                let image = files
                    .iter()
                    .filter(|path| is_image_path(path))
                    .find_map(|path| preview(path, repo.commit_preview(&sha, path), size));
                #[cfg(feature = "3d")]
                let image = files
                    .iter()
                    .find_map(|path| crate::media::model_thumbnail(&repo, &sha, path, size))
                    .or(image);
                if let Some(image) = image {
                    previews.history.insert(sha, image);
                }
            }
        }
        if let Ok(variations) = commitcraft_core::variation::previews(&repo) {
            previews.variations = variations
                .into_iter()
                .filter_map(|variation| {
                    let (path, bytes) = variation.image?;
                    let image = generate_from_bytes(&path, &bytes, size)?;
                    Some((variation.name, color_image(image)))
                })
                .collect();
        }
        Ok(previews)
    }
}

fn preview(
    path: &Path,
    bytes: commitcraft_core::repo::Result<Option<Vec<u8>>>,
    size: u32,
) -> Option<ColorImage> {
    let bytes = bytes.ok()??;
    generate_from_bytes(path, &bytes, size).map(color_image)
}

fn image_versions(repo: &Repo, file: &Path, depth: usize, size: u32) -> Result<Vec<Version>> {
    let mut versions = Vec::new();
    let commits = repo.log(depth)?;
    for row in CommitGraph::new(&commits).rows {
        let commit = &commits[row.commit];
        if repo
            .commit_files(&commit.sha)
            .is_ok_and(|files| files.iter().any(|path| path == file))
        {
            let image = match repo.diff_commit(&commit.sha, file) {
                Ok(diff) => diff
                    .new_image
                    .and_then(|bytes| generate_from_bytes(file, &bytes, size))
                    .map(color_image),
                Err(_) => None,
            };
            versions.push(Version {
                sha: commit.sha.clone(),
                date: commit.date,
                image,
            });
        }
    }
    Ok(versions)
}
