use std::{fs, path::Path, process::Command};

use commitcraft_core::{
    diff::{Diff, LineKind},
    ops::GitOps,
    repo::Repo,
};

fn fixture_git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn identity(root: &Path) {
    fixture_git(root, &["config", "user.name", "CommitCraft Test"]);
    fixture_git(
        root,
        &["config", "user.email", "commitcraft@example.invalid"],
    );
    fixture_git(root, &["config", "commit.gpgsign", "false"]);
}

#[test]
fn reads_and_syncs_with_a_local_bare_remote() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let temp = tempfile::tempdir().unwrap();
            let remote = temp.path().join("remote.git");
            fixture_git(
                temp.path(),
                &["init", "--bare", "--initial-branch=main", "remote.git"],
            );
            let work = temp.path().join("work");
            GitOps::clone(remote.to_str().unwrap(), &work)
                .await
                .unwrap();
            identity(&work);
            let git = GitOps::new(&work);
            let file = Path::new("layout.png");

            let repo = Repo::open(&work).unwrap();
            assert!(repo.is_unborn().unwrap());
            assert_eq!(repo.current_branch().unwrap().as_deref(), Some("main"));
            assert!(repo.log(12).unwrap().is_empty());
            fs::write(work.join(file), [1, 2, 3]).unwrap();
            assert_eq!(repo.status().unwrap().unstaged, [file]);
            assert_eq!(
                repo.diff_unstaged(file).unwrap().new_image.as_deref(),
                Some(&[1, 2, 3][..])
            );
            git.stage(file).await.unwrap();
            let repo = Repo::open(&work).unwrap();
            assert_eq!(repo.status().unwrap().staged, [file]);
            assert!(repo.diff_staged(file).unwrap().old_image.is_none());
            git.unstage(file, true).await.unwrap();
            assert!(work.join(file).exists());
            git.stage(file).await.unwrap();
            git.commit("Add layout").await.unwrap();

            fs::write(work.join(file), [4, 5, 6]).unwrap();
            git.stage(file).await.unwrap();
            fs::write(work.join(file), [7, 8, 9]).unwrap();
            let repo = Repo::open(&work).unwrap();
            let status = repo.status().unwrap();
            assert_eq!(status.staged, [file]);
            assert_eq!(status.unstaged, [file]);
            let staged = repo.diff_staged(file).unwrap();
            let unstaged = repo.diff_unstaged(file).unwrap();
            assert_eq!(staged.old_image, Some(vec![1, 2, 3]));
            assert_eq!(staged.new_image, Some(vec![4, 5, 6]));
            assert_eq!(unstaged.old_image, Some(vec![4, 5, 6]));
            assert_eq!(unstaged.new_image, Some(vec![7, 8, 9]));
            git.unstage(file, false).await.unwrap();
            assert!(Repo::open(&work)
                .unwrap()
                .status()
                .unwrap()
                .staged
                .is_empty());
            git.stage(file).await.unwrap();
            git.commit("Revise layout").await.unwrap();
            git.push().await.unwrap();

            git.create_branch("feature").await.unwrap();
            git.switch("feature").await.unwrap();
            let repo = Repo::open(&work).unwrap();
            assert_eq!(repo.current_branch().unwrap().as_deref(), Some("feature"));
            assert_eq!(repo.branches().unwrap(), ["feature", "main"]);
            git.switch("main").await.unwrap();
            git.delete_branch("feature").await.unwrap();

            let peer = temp.path().join("peer");
            GitOps::clone(remote.to_str().unwrap(), &peer)
                .await
                .unwrap();
            identity(&peer);
            let peer_git = GitOps::new(&peer);
            let note = Path::new("note.txt");
            fs::write(peer.join(note), "Reviewed\n").unwrap();
            peer_git.stage(note).await.unwrap();
            peer_git.commit("Add review note").await.unwrap();
            peer_git.push().await.unwrap();

            git.fetch().await.unwrap();
            git.pull().await.unwrap();
            assert_eq!(fs::read_to_string(work.join(note)).unwrap(), "Reviewed\n");
            let repo = Repo::open(&work).unwrap();
            let history = repo.log(10).unwrap();
            assert_eq!(history.len(), 3);
            assert_eq!(repo.commit_files(&history[1].sha).unwrap(), [file]);
            let diff = repo.diff_commit(&history[1].sha, file).unwrap();
            assert_eq!(diff.old_image, Some(vec![1, 2, 3]));
            assert_eq!(diff.new_image, Some(vec![7, 8, 9]));
            let Diff::Text { hunks, .. } = repo.diff_commit(&history[0].sha, note).unwrap().diff
            else {
                panic!("Expected a text diff");
            };
            assert_eq!(hunks[0].lines, [(LineKind::Insert, "Reviewed\n".into())]);
            let before = &history[2].sha;
            let after = &history[0].sha;
            let compared = commitcraft_core::comparison::files(&repo, before, after).unwrap();
            assert_eq!(compared, [file, note]);
            let image = commitcraft_core::comparison::diff(&repo, before, after, file).unwrap();
            assert_eq!(image.old_image, Some(vec![1, 2, 3]));
            assert_eq!(image.new_image, Some(vec![7, 8, 9]));
            assert_eq!(
                git.commits_touching("note.txt").await.unwrap(),
                [history[0].sha.clone()]
            );
            git.restore_version(&history[2].sha, file).await.unwrap();
            assert_eq!(fs::read(work.join(file)).unwrap(), [1, 2, 3]);
            assert_eq!(Repo::open(&work).unwrap().status().unwrap().staged, [file]);
        });
}
