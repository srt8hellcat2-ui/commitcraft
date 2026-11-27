use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
};

use crate::repo::Commit;

#[derive(Debug)]
pub struct CommitGraph {
    pub rows: Vec<Lane>,
}

#[derive(Debug)]
pub struct Lane {
    pub commit: usize,
    pub column: usize,
    pub incoming: Vec<usize>,
    pub edges: Vec<(usize, usize)>,
}

impl CommitGraph {
    pub fn new(commits: &[Commit]) -> Self {
        Self {
            rows: layout(commits),
        }
    }
}

/// Assign columns to a breadth-first walk, deferring ancestors until every
/// visible child has been drawn so connections always travel down the view.
pub fn layout(commits: &[Commit]) -> Vec<Lane> {
    let positions: HashMap<_, _> = commits
        .iter()
        .enumerate()
        .map(|(i, c)| (c.sha.as_str(), i))
        .collect();
    let mut children = vec![0; commits.len()];
    for commit in commits {
        for parent in &commit.parents {
            if let Some(&index) = positions.get(parent.as_str()) {
                children[index] += 1;
            }
        }
    }
    let mut ready: BinaryHeap<_> = children
        .iter()
        .enumerate()
        .filter(|(_, count)| **count == 0)
        .map(|(index, _)| Reverse(index))
        .collect();
    let mut active: Vec<Option<&str>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());

    while let Some(Reverse(index)) = ready.pop() {
        let commit = &commits[index];
        let incoming = active
            .iter()
            .enumerate()
            .filter_map(|(i, id)| id.map(|_| i))
            .collect();
        let column = active
            .iter()
            .position(|id| *id == Some(commit.sha.as_str()))
            .unwrap_or_else(|| occupy(&mut active, commit.sha.as_str()));
        active[column] = None;
        let mut edges: Vec<_> = active
            .iter()
            .enumerate()
            .filter(|(_, id)| id.is_some())
            .map(|(i, _)| (i, i))
            .collect();

        for parent in &commit.parents {
            let target = active
                .iter()
                .position(|id| *id == Some(parent.as_str()))
                .unwrap_or_else(|| occupy(&mut active, parent));
            edges.push((column, target));
            if let Some(&parent_index) = positions.get(parent.as_str()) {
                children[parent_index] -= 1;
                if children[parent_index] == 0 {
                    ready.push(Reverse(parent_index));
                }
            }
        }
        rows.push(Lane {
            commit: index,
            column,
            incoming,
            edges,
        });
    }
    rows
}

fn occupy<'a>(lanes: &mut Vec<Option<&'a str>>, id: &'a str) -> usize {
    if let Some(index) = lanes.iter().position(Option::is_none) {
        lanes[index] = Some(id);
        index
    } else {
        lanes.push(Some(id));
        lanes.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(nodes: &[(&str, &[&str])]) -> Vec<Lane> {
        let commits = nodes
            .iter()
            .map(|(sha, parents)| Commit {
                sha: (*sha).into(),
                parents: parents.iter().map(|id| (*id).into()).collect(),
                author: String::new(),
                date: 0,
                message: String::new(),
            })
            .collect::<Vec<_>>();
        layout(&commits)
    }

    #[test]
    fn linear() {
        let rows = graph(&[("c", &["b"]), ("b", &["a"]), ("a", &[])]);
        assert!(rows.iter().all(|row| row.column == 0));
        assert_eq!(rows[0].edges, [(0, 0)]);
        assert!(rows[2].edges.is_empty());
    }

    #[test]
    fn single_branch() {
        let rows = graph(&[("main", &["root"]), ("feature", &["root"]), ("root", &[])]);
        assert_eq!(rows[1].column, 1);
        assert!(rows[1].edges.contains(&(1, 0)));
        assert_eq!(rows[2].incoming, [0]);
    }

    #[test]
    fn merge() {
        let rows = graph(&[
            ("merge", &["left", "right"]),
            ("left", &["root"]),
            ("right", &["root"]),
            ("root", &[]),
        ]);
        assert_eq!(rows[0].edges, [(0, 0), (0, 1)]);
        assert_eq!(rows[2].column, 1);
        assert!(rows[2].edges.contains(&(1, 0)));
    }

    #[test]
    fn rebase_defers_shared_ancestor() {
        let rows = graph(&[
            ("new", &["base"]),
            ("base", &["root"]),
            ("old", &["root"]),
            ("root", &[]),
        ]);
        assert_eq!(
            rows.iter().map(|row| row.commit).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        assert!(rows[2].edges.contains(&(1, 0)));
    }

    #[test]
    fn octopus() {
        let rows = graph(&[
            ("merge", &["a", "b", "c"]),
            ("a", &["root"]),
            ("b", &["root"]),
            ("c", &["root"]),
            ("root", &[]),
        ]);
        assert_eq!(rows[0].edges, [(0, 0), (0, 1), (0, 2)]);
        assert_eq!(rows[3].column, 2);
        assert!(rows[3].edges.contains(&(2, 0)));
    }

    #[test]
    fn a_tip_cannot_draw_after_its_ancestor() {
        let rows = graph(&[("base", &[]), ("tip", &["base"])]);
        assert_eq!(
            rows.iter().map(|row| row.commit).collect::<Vec<_>>(),
            [1, 0]
        );
    }
}
