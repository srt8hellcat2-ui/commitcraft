use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Output,
};

use thiserror::Error;
use tokio::process::Command;

#[derive(Debug, Error)]
pub enum Error {
    #[error("could not run Git: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("Git exited with {status}: {stderr}{stdout}")]
    Exit {
        status: std::process::ExitStatus,
        stderr: String,
        stdout: String,
    },
}

#[derive(Clone)]
pub struct GitOps {
    root: PathBuf,
}

impl GitOps {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    async fn run(
        &self,
        args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    ) -> Result<Output, Error> {
        let output = Command::new("git")
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", "false")
            .args(args)
            .kill_on_drop(true)
            .output()
            .await?;
        if output.status.success() {
            return Ok(output);
        }
        Err(Error::Exit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        })
    }

    pub async fn push(&self) -> Result<Output, Error> {
        self.run(["push"]).await
    }

    pub async fn pull(&self) -> Result<Output, Error> {
        self.run(["pull", "--ff-only"]).await
    }

    pub async fn fetch(&self) -> Result<Output, Error> {
        self.run(["fetch"]).await
    }

    pub async fn clone(url: &str, path: &Path) -> Result<Output, Error> {
        let git = Self::new(std::env::current_dir()?);
        git.run([
            OsStr::new("clone"),
            OsStr::new("--"),
            OsStr::new(url),
            path.as_os_str(),
        ])
        .await
    }

    pub async fn lfs_pull(&self) -> Result<Output, Error> {
        self.run(["lfs", "pull"]).await
    }

    pub async fn commits_touching(&self, path: &str) -> Result<Vec<String>, Error> {
        let output = self
            .run([
                "--literal-pathspecs",
                "log",
                "--all",
                "--format=%H",
                "--",
                path,
            ])
            .await?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect())
    }

    pub async fn stage(&self, path: &Path) -> Result<Output, Error> {
        self.run([
            OsStr::new("--literal-pathspecs"),
            OsStr::new("add"),
            OsStr::new("--"),
            path.as_os_str(),
        ])
        .await
    }

    pub async fn unstage(&self, path: &Path, unborn: bool) -> Result<Output, Error> {
        let args = if unborn {
            ["rm", "--cached", "-f"]
        } else {
            ["reset", "-q", "HEAD"]
        };
        let mut command = vec![OsStr::new("--literal-pathspecs")];
        command.extend(args.map(OsStr::new));
        command.extend([OsStr::new("--"), path.as_os_str()]);
        self.run(command).await
    }

    pub async fn commit(&self, message: &str) -> Result<Output, Error> {
        self.run(["commit", "-m", message]).await
    }

    pub async fn restore_version(&self, sha: &str, path: &Path) -> Result<Output, Error> {
        if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid commit ID").into(),
            );
        }
        self.run([
            OsStr::new("--literal-pathspecs"),
            OsStr::new("checkout"),
            OsStr::new(sha),
            OsStr::new("--"),
            path.as_os_str(),
        ])
        .await
    }

    pub async fn switch(&self, branch: &str) -> Result<Output, Error> {
        self.run(["switch", "--no-guess", "--", branch]).await
    }

    pub async fn create_branch(&self, branch: &str) -> Result<Output, Error> {
        self.run(["branch", "--", branch]).await
    }

    pub async fn delete_branch(&self, branch: &str) -> Result<Output, Error> {
        self.run(["branch", "-d", "--", branch]).await
    }
}
