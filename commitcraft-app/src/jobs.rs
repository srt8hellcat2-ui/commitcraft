use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
};

use anyhow::{Context, Result};
use commitcraft_core::{
    diff::{is_image_path, Diff},
    graph::CommitGraph,
    ops::GitOps,
    repo::{Commit, Repo, Status},
    FileDiff, WorktreeSide,
};
use commitcraft_creative::thumbnail::{color_image, generate_from_bytes};
use egui::ColorImage;
use tokio::{runtime::Runtime, task::JoinHandle};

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

    pub fn mutate(&self, root: PathBuf, action: Action) {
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
                    Action::Push => git.push().await,
                    Action::Pull => git.pull().await,
                };
                let refresh = tokio::task::spawn_blocking(move || Snapshot::load(&root));
                Ok(Mutation {
                    action,
                    command: result.map(|_| ()).map_err(anyhow::Error::from),
                    snapshot: refresh.await.context("Repository refresh stopped")?,
                })
            }),
            |result| Event::Mutation(Box::new(result)),
        );
    }

    pub fn poll(&self) -> Option<Event> {
        self.receiver.try_recv().ok()
    }
}

pub enum Event {
    Repository(Box<Result<Snapshot>>),
    Mutation(Box<Result<Mutation>>),
    Preview(u64, Result<Previews>),
    Selection(u64, Result<Detail>),
}

pub enum Action {
    Stage(PathBuf),
    Unstage(PathBuf, bool),
    Commit(String),
    Switch(String),
    Create(String),
    Delete(String),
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
    pub fn load(path: &Path) -> Result<Self> {
        let repo = Repo::open(path).with_context(|| format!("Open {}", path.display()))?;
        let commits = repo.log(120)?;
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
}

pub enum Decoded {
    Image(ColorImage),
    Unreadable,
}

impl Detail {
    pub fn load(root: &Path, selection: Selection) -> Result<Self> {
        let repo = Repo::open(root)?;
        let files = match &selection.source {
            Source::Commit(sha) => repo.commit_files(sha)?,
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
            });
        };
        let FileDiff {
            diff,
            old_image,
            new_image,
        } = match selection.source {
            Source::Staged => repo.diff_staged(&selected)?,
            Source::Unstaged => repo.diff_unstaged(&selected)?,
            Source::Commit(sha) => repo.diff_commit(&sha, &selected)?,
        };
        let decode = |bytes: Vec<u8>| {
            generate_from_bytes(&selected, &bytes, 2048).map_or(Decoded::Unreadable, |image| {
                Decoded::Image(color_image(image))
            })
        };
        let before = old_image.map(decode);
        let after = new_image.map(decode);
        Ok(Self {
            files,
            selected,
            diff: Some(diff),
            before,
            after,
        })
    }
}

#[derive(Default)]
pub struct Previews {
    pub history: HashMap<String, ColorImage>,
    pub status: HashMap<Selection, ColorImage>,
}

impl Previews {
    pub fn load(root: &Path, commits: Vec<String>, status: Status) -> Result<Self> {
        let repo = Repo::open(root)?;
        let mut previews = Self::default();
        for (source, side, paths) in [
            (Source::Staged, WorktreeSide::Staged, status.staged),
            (Source::Unstaged, WorktreeSide::Unstaged, status.unstaged),
        ] {
            for path in paths.into_iter().filter(|path| is_image_path(path)) {
                if let Some(image) = preview(&path, repo.worktree_preview(side, &path)) {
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
                if let Some(image) = files
                    .iter()
                    .filter(|path| is_image_path(path))
                    .find_map(|path| preview(path, repo.commit_preview(&sha, path)))
                {
                    previews.history.insert(sha, image);
                }
            }
        }
        Ok(previews)
    }
}

fn preview(
    path: &Path,
    bytes: commitcraft_core::repo::Result<Option<Vec<u8>>>,
) -> Option<ColorImage> {
    let bytes = bytes.ok()??;
    generate_from_bytes(path, &bytes, 72).map(color_image)
}
