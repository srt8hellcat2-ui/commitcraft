use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::repo::{ReadContext, Repo, Result};

const MANIFEST: &str = "project.craft";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CraftMeta {
    pub name: String,
    pub prompts: Vec<String>,
    pub models: Vec<String>,
    pub seeds: Vec<u64>,
    pub steps: Vec<u32>,
}

pub fn is_craft_project(path: &Path) -> bool {
    path.join(MANIFEST).is_file()
}

pub fn parse_craft_manifest(path: &Path) -> Option<CraftMeta> {
    let manifest = if path.is_dir() {
        path.join(MANIFEST)
    } else {
        path.to_owned()
    };
    serde_json::from_slice(&fs::read(manifest).ok()?).ok()
}

/// Read manifests from the selected revision, including a deleted project's
/// last manifest from the same parent used for the file diff.
pub fn touched_projects(
    repo: &Repo,
    sha: &str,
    files: &[PathBuf],
) -> Result<Vec<(PathBuf, CraftMeta)>> {
    let candidates: BTreeSet<_> = files
        .iter()
        .filter_map(|path| path.parent())
        .flat_map(Path::ancestors)
        .map(|path| path.join(MANIFEST))
        .collect();
    let mut projects = Vec::new();
    for path in candidates {
        let (before, after) = repo.commit_file_versions(sha, &path)?;
        if let Some(meta) = after
            .or(before)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        {
            projects.push((path, meta));
        }
    }
    Ok(projects)
}

pub fn committed_file(repo: &Repo, sha: &str, path: &Path) -> Result<Option<Vec<u8>>> {
    let id = gix::ObjectId::from_hex(sha.as_bytes()).reading("Decode commit id")?;
    let tree = repo
        .inner
        .find_commit(id)
        .reading("Read commit")?
        .tree()
        .reading("Read commit tree")?;
    let Some(entry) = tree
        .lookup_entry_by_path(path)
        .reading("Find committed file")?
    else {
        return Ok(None);
    };
    if !entry.mode().is_blob() {
        return Ok(None);
    }
    let mut blob = repo
        .inner
        .find_blob(entry.object_id())
        .reading("Read committed file")?;
    Ok(Some(std::mem::take(&mut blob.data)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_project_manifest_with_full_width_seeds() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_craft_project(dir.path()));
        let file = dir.path().join(MANIFEST);
        fs::write(&file, r#"{"name":"Studio","prompts":["Night sky"],"models":["Test"],"seeds":[18446744073709551615],"steps":[42]}"#).unwrap();
        assert!(is_craft_project(dir.path()));
        let meta = parse_craft_manifest(dir.path()).unwrap();
        assert_eq!(meta.seeds, [u64::MAX]);
        assert_eq!(meta.steps, [42]);
        assert_eq!(parse_craft_manifest(&file), Some(meta));
        fs::write(file, "{}").unwrap();
        assert!(parse_craft_manifest(dir.path()).is_none());
    }
}
