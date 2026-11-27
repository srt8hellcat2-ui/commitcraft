use std::collections::HashSet;

use commitcraft_core::repo::Commit;

use crate::jobs::{Selection, Snapshot, Source};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CommitPair {
    pub before: String,
    pub after: String,
}

pub fn select_commit(
    current: Option<&Selection>,
    clicked: String,
    modified: bool,
    repo: &Snapshot,
) -> Selection {
    let rank = |sha: &str| {
        repo.graph
            .rows
            .iter()
            .position(|row| repo.commits[row.commit].sha == sha)
    };
    let source = select_source(
        current.map(|selection| &selection.source),
        clicked,
        modified,
        rank,
    );
    Selection { source, file: None }
}

fn select_source(
    current: Option<&Source>,
    clicked: String,
    modified: bool,
    rank: impl Fn(&str) -> Option<usize>,
) -> Source {
    let anchor = match current.filter(|_| modified) {
        Some(Source::Commit(sha)) if *sha != clicked => sha,
        Some(Source::Compare(pair)) if clicked == pair.after => {
            return Source::Commit(pair.before.clone())
        }
        Some(Source::Compare(pair)) if clicked == pair.before => {
            return Source::Commit(pair.after.clone())
        }
        Some(Source::Compare(pair)) => &pair.after,
        _ => return Source::Commit(clicked),
    };
    let pair = if rank(&clicked) < rank(anchor) {
        CommitPair {
            before: anchor.clone(),
            after: clicked,
        }
    } else {
        CommitPair {
            before: clicked,
            after: anchor.clone(),
        }
    };
    Source::Compare(pair)
}

pub const SEARCH_ID: &str = "history-search";

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub generation: u64,
    pub paths: Option<HashSet<String>>,
    pub pending: bool,
    pub error: Option<String>,
    pub job: Option<tokio::task::JoinHandle<()>>,
}

impl Search {
    pub fn invalidate(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort();
        }
        self.generation += 1;
        self.paths = None;
        self.pending = false;
        self.error = None;
    }

    pub fn matches(&self, commit: &Commit, text: &str) -> bool {
        if text.is_empty() {
            true
        } else if is_path_query(text) {
            self.paths
                .as_ref()
                .is_some_and(|set| set.contains(&commit.sha))
        } else {
            commit.message.to_lowercase().contains(text)
                || commit.author.to_lowercase().contains(text)
        }
    }
}

pub fn is_path_query(query: &str) -> bool {
    query.contains('/') || (cfg!(windows) && query.contains('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_click_selects_ordered_snapshots_and_toggles_members() {
        let rank = |sha: &str| {
            ["latest", "middle", "root"]
                .iter()
                .position(|candidate| *candidate == sha)
        };
        let newer = Source::Commit("latest".into());
        let pair = select_source(Some(&newer), "root".into(), true, rank);
        assert_eq!(
            pair,
            Source::Compare(CommitPair {
                before: "root".into(),
                after: "latest".into()
            })
        );
        assert_eq!(select_source(Some(&pair), "root".into(), true, rank), newer);
        assert_eq!(
            select_source(Some(&pair), "middle".into(), false, rank),
            Source::Commit("middle".into())
        );
        let earlier = Source::Commit("root".into());
        assert_eq!(
            select_source(Some(&earlier), "latest".into(), true, rank),
            pair
        );
    }

    #[test]
    fn search_matches_author_message_or_path_results() {
        let mut search = Search::default();
        let commit = Commit {
            sha: "sha".into(),
            parents: Vec::new(),
            author: "Áda Lovelace".into(),
            message: "Paint a LANDSCAPE".into(),
            date: 0,
        };
        assert!(search.matches(&commit, ""));
        assert!(search.matches(&commit, "áda"));
        assert!(search.matches(&commit, "landscape"));
        assert!(!search.matches(&commit, "portrait"));
        assert!(!search.matches(&commit, "art/paint.png"));
        search.paths = Some(HashSet::from(["sha".into()]));
        assert!(search.matches(&commit, "art/paint.png"));
    }
}
