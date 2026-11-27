use std::{
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    process::Command,
    sync::watch,
};

use sha2::{Digest, Sha256};
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LfsMeta {
    pub oid: String,
    pub size: u64,
}

pub fn is_lfs_pointer(bytes: &[u8]) -> bool {
    parse_lfs_pointer(bytes).is_some()
}

pub fn parse_lfs_pointer(bytes: &[u8]) -> Option<LfsMeta> {
    if bytes.len() > 1024 {
        return None;
    }
    let mut lines = std::str::from_utf8(bytes).ok()?.lines();
    if lines.next()? != "version https://git-lfs.github.com/spec/v1" {
        return None;
    }
    let mut oid = lines.next()?;
    while oid.starts_with("ext-") {
        oid = lines.next()?;
    }
    let oid = oid.strip_prefix("oid sha256:")?;
    let size = lines.next()?.strip_prefix("size ")?.parse().ok()?;
    if oid.len() != 64
        || !oid.bytes().all(|byte| byte.is_ascii_hexdigit())
        || lines.next().is_some()
    {
        return None;
    }
    Some(LfsMeta {
        oid: oid.into(),
        size,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub completed: usize,
    pub total: usize,
    pub bytes: u64,
    pub object_size: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("LFS download canceled")]
    Canceled,
    #[error("Git LFS I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("Git LFS failed: {0}")]
    Command(String),
    #[error("Git LFS did not return object {0}")]
    InvalidObject(String),
}

pub struct LfsFetcher {
    root: PathBuf,
}

impl LfsFetcher {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Download the objects identified by the pointers, using the current
    /// repository's LFS remote. Smudge populates its cache without a checkout.
    pub async fn fetch(
        &self,
        path: &Path,
        objects: &[LfsMeta],
        mut cancel: watch::Receiver<bool>,
        mut progress: impl FnMut(Progress),
    ) -> Result<(), FetchError> {
        for (completed, object) in objects.iter().enumerate() {
            if *cancel.borrow() {
                return Err(FetchError::Canceled);
            }
            let state = Progress {
                completed,
                total: objects.len(),
                bytes: 0,
                object_size: object.size,
            };
            progress(state);
            self.download(path, object, &mut cancel, |bytes| {
                progress(Progress { bytes, ..state })
            })
            .await?;
        }
        progress(Progress {
            completed: objects.len(),
            total: objects.len(),
            bytes: 0,
            object_size: 0,
        });
        Ok(())
    }

    async fn download(
        &self,
        path: &Path,
        object: &LfsMeta,
        cancel: &mut watch::Receiver<bool>,
        mut progress: impl FnMut(u64),
    ) -> Result<(), FetchError> {
        if object.oid.len() != 64 || !object.oid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(FetchError::InvalidObject(object.oid.clone()));
        }
        // Invoke the Git LFS helper directly so cancellation can kill and reap it.
        let progress_dir = tempfile::tempdir()?;
        let progress_file = progress_dir.path().join("download.log");
        let mut child = Command::new("git-lfs")
            .args(["smudge", "--"])
            .arg(path)
            .current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LFS_PROGRESS", &progress_file)
            .env_remove("GIT_LFS_SKIP_SMUDGE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let missing = || std::io::Error::other("Could not open Git LFS pipes");
        let mut stdin = child.stdin.take().ok_or_else(missing)?;
        let mut stdout = child.stdout.take().ok_or_else(missing)?;
        let mut stderr = child.stderr.take().ok_or_else(missing)?;
        let pointer = format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize {}\n",
            object.oid, object.size
        );
        let transfer = async {
            stdin.write_all(pointer.as_bytes()).await?;
            drop(stdin);
            let contents = async {
                let mut hash = Sha256::new();
                let mut buffer = vec![0; 64 * 1024];
                let mut size = 0_u64;
                loop {
                    let len = stdout.read(&mut buffer).await?;
                    if len == 0 {
                        break;
                    }
                    hash.update(&buffer[..len]);
                    size += len as u64;
                }
                Ok::<_, std::io::Error>((size, format!("{:x}", hash.finalize())))
            };
            let diagnostics = async {
                let mut errors = Vec::new();
                stderr.read_to_end(&mut errors).await?;
                Ok::<_, std::io::Error>(errors)
            };
            tokio::try_join!(child.wait(), contents, diagnostics)
        };
        let outcome = {
            tokio::pin!(transfer);
            let mut tick = tokio::time::interval(std::time::Duration::from_millis(120));
            let mut reported = 0;
            loop {
                tokio::select! {
                    biased;
                    _ = async { let _ = cancel.wait_for(|value| *value).await; } => break None,
                    result = &mut transfer => break Some(result),
                    _ = tick.tick() => {
                        if let Some(bytes) = transferred_bytes(&progress_file).await {
                            if bytes > reported {
                                reported = bytes;
                                progress(bytes.min(object.size));
                            }
                        }
                    }
                }
            }
        };
        let Some(outcome) = outcome else {
            child.kill().await?;
            return Err(FetchError::Canceled);
        };
        let (exit, (size, hash), errors) = outcome?;
        if !exit.success() {
            return Err(FetchError::Command(
                String::from_utf8_lossy(&errors).trim().to_owned(),
            ));
        }
        if size != object.size || !hash.eq_ignore_ascii_case(&object.oid) {
            return Err(FetchError::InvalidObject(object.oid.clone()));
        }
        Ok(())
    }
}

async fn transferred_bytes(path: &Path) -> Option<u64> {
    let mut file = tokio::fs::File::open(path).await.ok()?;
    let len = file.metadata().await.ok()?.len();
    file.seek(std::io::SeekFrom::Start(len.saturating_sub(4096)))
        .await
        .ok()?;
    let mut tail = Vec::new();
    file.take(4096).read_to_end(&mut tail).await.ok()?;
    let data = String::from_utf8_lossy(&tail);
    data.lines().rev().find_map(|line| {
        let mut columns = line.split_whitespace();
        if columns.next()? != "download" {
            return None;
        }
        columns.nth(1)?.split_once('/')?.0.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OID: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn parses_pointer() {
        let pointer =
            format!("version https://git-lfs.github.com/spec/v1\noid sha256:{OID}\nsize 123\n");
        assert_eq!(
            parse_lfs_pointer(pointer.as_bytes()),
            Some(LfsMeta {
                oid: OID.into(),
                size: 123
            })
        );
    }

    #[test]
    fn rejects_invalid_hash_and_size() {
        let prefix = "version https://git-lfs.github.com/spec/v1";
        assert!(!is_lfs_pointer(
            format!("{prefix}\noid sha256:abc\nsize 0").as_bytes()
        ));
        assert!(!is_lfs_pointer(
            format!("{prefix}\noid sha256:{OID}\nsize -1").as_bytes()
        ));
    }

    #[test]
    fn rejects_ordinary_and_truncated_files() {
        assert!(!is_lfs_pointer(b"ordinary text"));
        assert!(!is_lfs_pointer(
            b"version https://git-lfs.github.com/spec/v1"
        ));
    }
}
