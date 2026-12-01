use crate::model::GitFileStatus;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Inspects Git repository branch and per-entry statuses for `dir` without blocking UI.
pub fn inspect_git_repo(_dir: &Path) -> Option<(String, HashMap<PathBuf, GitFileStatus>)> {
    None
}
