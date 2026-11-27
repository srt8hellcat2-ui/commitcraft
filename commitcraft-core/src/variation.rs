use std::path::PathBuf;

use crate::{
    diff::is_image_path,
    repo::{ReadContext, Repo, Result},
};

pub struct VariationPreview {
    pub name: String,
    pub image: Option<(PathBuf, Vec<u8>)>,
}

pub fn previews(repo: &Repo) -> Result<Vec<VariationPreview>> {
    let refs = repo.inner.references().reading("Read refs")?;
    refs.local_branches()
        .reading("Read variations")?
        .map(|reference| {
            let mut reference = reference.reading("Read variation")?;
            let name = reference.name().shorten().to_string();
            let commit = reference.peel_to_commit().reading("Read variation tip")?;
            let tree = commit.tree().reading("Read variation tree")?;
            let mut entries = tree
                .traverse()
                .breadthfirst
                .files()
                .reading("List variation files")?;
            entries.sort_by(|a, b| a.filepath.cmp(&b.filepath));
            for entry in entries.into_iter().filter(|entry| entry.mode.is_blob()) {
                let path =
                    gix::path::try_from_bstring(entry.filepath).reading("Decode Git path")?;
                if is_image_path(&path) {
                    let mut blob = repo
                        .inner
                        .find_blob(entry.oid)
                        .reading("Read variation image")?;
                    return Ok(VariationPreview {
                        name,
                        image: Some((path, std::mem::take(&mut blob.data))),
                    });
                }
            }
            Ok(VariationPreview { name, image: None })
        })
        .collect()
}
