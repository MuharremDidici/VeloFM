use crate::model::GitFileStatus;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;

/// Inspects Git repository branch and per-entry statuses for `dir` without blocking UI.
pub fn inspect_git_repo(dir: &Path) -> Option<(String, HashMap<PathBuf, GitFileStatus>)> {
    if !has_git_ancestor(dir) {
        return None;
    }

    let top_out = Command::new("git")
        .args([
            "--no-optional-locks",
            "-C",
            &dir.to_string_lossy(),
            "rev-parse",
            "--show-toplevel",
        ])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .output()
        .ok()?;

    if !top_out.status.success() {
        return None;
    }

    let raw_root = String::from_utf8_lossy(&top_out.stdout)
        .trim()
        .replace('/', "\\");
    if raw_root.is_empty() {
        return None;
    }
    let repo_root = align_root_casing(Path::new(&raw_root), dir);

    let status_out = Command::new("git")
        .args([
            "--no-optional-locks",
            "-C",
            &dir.to_string_lossy(),
            "status",
            "--porcelain=v1",
            "-b",
            "-z",
            "--untracked-files=all",
        ])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .output()
        .ok()?;

    if !status_out.status.success() {
        return None;
    }

    let (parsed_branch, statuses) = parse_git_status_porcelain_z(&repo_root, &status_out.stdout);
    let branch = parsed_branch.or_else(|| fallback_branch_name(dir))?;

    Some((branch, statuses))
}

fn has_git_ancestor(dir: &Path) -> bool {
    let mut current = Some(dir);
    while let Some(p) = current {
        if p.join(".git").exists() {
            return true;
        }
        current = p.parent();
    }
    false
}

fn align_root_casing(repo_root: &Path, dir: &Path) -> PathBuf {
    let root_str = repo_root.to_string_lossy();
    let dir_str = dir.to_string_lossy();
    if dir_str.len() >= root_str.len()
        && dir_str
            .get(..root_str.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(&root_str))
    {
        return PathBuf::from(&dir_str[..root_str.len()]);
    }
    repo_root.to_path_buf()
}

fn fallback_branch_name(dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .args([
            "-C",
            &dir.to_string_lossy(),
            "rev-parse",
            "--abbrev-ref",
            "HEAD",
        ])
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Parses `git status --porcelain=v1 [-b] -z` output into an optional branch name and path status map.
pub fn parse_git_status_porcelain_z(
    repo_root: &Path,
    output: &[u8],
) -> (Option<String>, HashMap<PathBuf, GitFileStatus>) {
    let mut branch: Option<String> = None;
    let mut statuses: HashMap<PathBuf, GitFileStatus> = HashMap::new();

    let records: Vec<&[u8]> = output.split(|&b| b == 0).collect();
    let mut idx = 0usize;

    while idx < records.len() {
        let rec = records[idx];
        idx += 1;
        if rec.is_empty() {
            continue;
        }

        let text = String::from_utf8_lossy(rec);
        if let Some(header) = text.strip_prefix("## ") {
            branch = parse_branch_header(header);
            continue;
        }

        if rec.len() < 4 || rec[2] != b' ' {
            continue;
        }

        let x = rec[0] as char;
        let y = rec[1] as char;
        let rel_raw = String::from_utf8_lossy(&rec[3..]);

        // Rename / copy entries in `-z` emit a second NUL-terminated path for the original path.
        if (matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C'))
            && idx < records.len()
            && !records[idx].is_empty()
        {
            idx += 1;
        }

        let Some(status) = classify_xy(x, y) else {
            continue;
        };

        let rel_clean = rel_raw.trim_end_matches(['/', '\\']);
        if rel_clean.is_empty() {
            continue;
        }
        let mut full_path = repo_root.to_path_buf();
        for seg in rel_clean.split(['/', '\\']) {
            if !seg.is_empty() {
                full_path.push(seg);
            }
        }

        insert_with_priority(&mut statuses, full_path.clone(), status);

        // Propagate status up to ancestor directories inside the repo root.
        let mut parent = full_path.parent();
        while let Some(dir) = parent {
            if dir == repo_root || !dir.starts_with(repo_root) {
                break;
            }
            insert_with_priority(&mut statuses, dir.to_path_buf(), status);
            parent = dir.parent();
        }
    }

    (branch, statuses)
}

fn parse_branch_header(header: &str) -> Option<String> {
    let trimmed = header.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("No commits yet on ") {
        return Some(rest.trim().to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("Initial commit on ") {
        return Some(rest.trim().to_string());
    }
    if trimmed.starts_with("HEAD (") {
        return Some("HEAD (detached)".to_string());
    }
    let branch_part = trimmed.split("...").next().unwrap_or(trimmed);
    let clean = branch_part.split(" [").next().unwrap_or(branch_part).trim();
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_string())
    }
}

fn classify_xy(x: char, y: char) -> Option<GitFileStatus> {
    match (x, y) {
        ('?', '?') => Some(GitFileStatus::Untracked),
        ('!', '!') => Some(GitFileStatus::Ignored),
        ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D') => Some(GitFileStatus::Conflicted),
        ('R', _) | (_, 'R') => Some(GitFileStatus::Renamed),
        ('D', _) | (_, 'D') => Some(GitFileStatus::Deleted),
        ('A', _) | (_, 'A') => Some(GitFileStatus::Added),
        ('M', _) | (_, 'M') | ('T', _) | (_, 'T') => Some(GitFileStatus::Modified),
        _ => None,
    }
}

fn status_priority(s: GitFileStatus) -> u8 {
    match s {
        GitFileStatus::Conflicted => 7,
        GitFileStatus::Modified => 6,
        GitFileStatus::Added => 5,
        GitFileStatus::Deleted => 4,
        GitFileStatus::Renamed => 3,
        GitFileStatus::Untracked => 2,
        GitFileStatus::Ignored => 1,
        GitFileStatus::Clean => 0,
    }
}

fn insert_with_priority(
    map: &mut HashMap<PathBuf, GitFileStatus>,
    path: PathBuf,
    status: GitFileStatus,
) {
    map.entry(path)
        .and_modify(|existing| {
            if status_priority(status) > status_priority(*existing) {
                *existing = status;
            }
        })
        .or_insert(status);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_z_branch_and_statuses() {
        let root = PathBuf::from(r"C:\repo");
        let payload = b"## main...origin/main [ahead 1]\0 M src/main.rs\0A  src/new file.rs\0?? untracked.txt\0R  renamed.rs\0old_name.rs\0UU conflict.rs\0!! ignored.log\0";
        let (branch, map) = parse_git_status_porcelain_z(&root, payload);

        assert_eq!(branch.as_deref(), Some("main"));
        assert_eq!(
            map.get(&root.join("src").join("main.rs")),
            Some(&GitFileStatus::Modified)
        );
        assert_eq!(
            map.get(&root.join("src").join("new file.rs")),
            Some(&GitFileStatus::Added)
        );
        // Directory propagation: `src` inherits highest priority (`Modified` > `Added`)
        assert_eq!(map.get(&root.join("src")), Some(&GitFileStatus::Modified));
        assert_eq!(
            map.get(&root.join("untracked.txt")),
            Some(&GitFileStatus::Untracked)
        );
        assert_eq!(
            map.get(&root.join("renamed.rs")),
            Some(&GitFileStatus::Renamed)
        );
        assert!(!map.contains_key(&root.join("old_name.rs")));
        assert_eq!(
            map.get(&root.join("conflict.rs")),
            Some(&GitFileStatus::Conflicted)
        );
        assert_eq!(
            map.get(&root.join("ignored.log")),
            Some(&GitFileStatus::Ignored)
        );
    }

    #[test]
    fn parses_initial_commit_branch_header() {
        let root = PathBuf::from(r"C:\repo");
        let payload = b"## No commits yet on feature/ui\0";
        let (branch, map) = parse_git_status_porcelain_z(&root, payload);
        assert_eq!(branch.as_deref(), Some("feature/ui"));
        assert!(map.is_empty());
    }
}
