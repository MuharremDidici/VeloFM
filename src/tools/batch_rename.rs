use crate::model::{BatchRenamePreview, BatchRenameRule, CaseTransform, FileEntry, UndoAction};
use chrono::Utc;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER_TEMPLATE_RE: OnceLock<Regex> = OnceLock::new();

const RESERVED_WINDOWS_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Splits a filename into `(stem, extension_without_dot)`.
/// Directories and leading-dot names without a second dot keep an empty extension.
fn split_name(name: &str, is_dir: bool) -> (String, String) {
    if is_dir {
        return (name.to_string(), String::new());
    }
    if let Some((stem, ext)) = name.rsplit_once('.') {
        if !stem.is_empty() {
            return (stem.to_string(), ext.to_string());
        }
    }
    (name.to_string(), String::new())
}

fn join_name(stem: &str, ext: &str) -> String {
    if ext.is_empty() {
        stem.to_string()
    } else {
        format!("{stem}.{ext}")
    }
}

fn split_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut prev_was_lower_or_digit = false;

    for ch in input.chars() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            prev_was_lower_or_digit = false;
        } else if ch.is_uppercase() && prev_was_lower_or_digit && !current.is_empty() {
            words.push(std::mem::take(&mut current));
            current.push(ch);
            prev_was_lower_or_digit = false;
        } else {
            prev_was_lower_or_digit = ch.is_lowercase() || ch.is_ascii_digit();
            current.push(ch);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn to_title_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut at_word_start = true;
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            if at_word_start {
                for up in ch.to_uppercase() {
                    out.push(up);
                }
                at_word_start = false;
            } else {
                for low in ch.to_lowercase() {
                    out.push(low);
                }
            }
        } else {
            out.push(ch);
            at_word_start = true;
        }
    }
    out
}

fn apply_case_transform(name: &str, is_dir: bool, transform: CaseTransform) -> String {
    match transform {
        CaseTransform::None => name.to_string(),
        CaseTransform::Lowercase => name.to_lowercase(),
        CaseTransform::Uppercase => name.to_uppercase(),
        CaseTransform::TitleCase => {
            let (stem, ext) = split_name(name, is_dir);
            join_name(&to_title_case(&stem), &ext)
        }
        CaseTransform::SnakeCase => {
            let (stem, ext) = split_name(name, is_dir);
            let words: Vec<String> = split_words(&stem)
                .into_iter()
                .map(|w| w.to_lowercase())
                .collect();
            let transformed = if words.is_empty() {
                stem
            } else {
                words.join("_")
            };
            join_name(&transformed, &ext)
        }
        CaseTransform::KebabCase => {
            let (stem, ext) = split_name(name, is_dir);
            let words: Vec<String> = split_words(&stem)
                .into_iter()
                .map(|w| w.to_lowercase())
                .collect();
            let transformed = if words.is_empty() {
                stem
            } else {
                words.join("-")
            };
            join_name(&transformed, &ext)
        }
    }
}

fn apply_template(
    template: &str,
    current_name: &str,
    is_dir: bool,
    date_str: &str,
    counter_val: usize,
) -> String {
    let (stem, ext) = split_name(current_name, is_dir);
    let mut rendered = template.to_string();

    if ext.is_empty() {
        rendered = rendered.replace(".{ext}", "");
        rendered = rendered.replace("{ext}", "");
    } else {
        rendered = rendered.replace("{ext}", &ext);
    }
    rendered = rendered.replace("{name}", &stem);
    rendered = rendered.replace("{full}", current_name);
    rendered = rendered.replace("{date}", date_str);

    if template.contains("{counter") {
        let counter_re = COUNTER_TEMPLATE_RE
            .get_or_init(|| Regex::new(r"\{counter(?::0?(\d+))?\}").expect("valid counter regex"));
        rendered = counter_re
            .replace_all(&rendered, |caps: &regex::Captures| {
                let width = caps
                    .get(1)
                    .and_then(|m| m.as_str().parse::<usize>().ok())
                    .unwrap_or(0);
                if width > 0 {
                    format!("{counter_val:0width$}")
                } else {
                    counter_val.to_string()
                }
            })
            .into_owned();
    }

    if !template.contains("{ext}")
        && !template.contains("{full}")
        && !ext.is_empty()
        && !rendered.ends_with(&format!(".{ext}"))
        && !rendered.contains('.')
    {
        rendered.push('.');
        rendered.push_str(&ext);
    }

    rendered
}

/// Validates a single filename against Windows naming rules.
pub fn is_valid_windows_filename(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if name.trim().is_empty() {
        return false;
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return false;
    }
    for ch in name.chars() {
        if (ch as u32) <= 0x1F {
            return false;
        }
        if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            return false;
        }
    }
    let stem_before_dot = name.split('.').next().unwrap_or(name);
    let upper = stem_before_dot.to_ascii_uppercase();
    !RESERVED_WINDOWS_NAMES.contains(&upper.as_str())
}

fn normalize_path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Rewrites `$1_foo` into `${1}_foo` (while preserving `$$` and `${...}`) so numeric
/// capture groups followed by `_` work intuitively in `regex::Regex::replace_all`.
fn normalize_capture_refs(replace: &str) -> String {
    let mut out = String::with_capacity(replace.len() + 8);
    let bytes = replace.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'$' {
                out.push_str("$$");
                i += 2;
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                out.push_str("${");
                out.push_str(&replace[start..end]);
                out.push('}');
                i = end;
                continue;
            }
        }
        let ch = replace[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Computes live before/after rename previews with in-memory intra-batch collision and
/// invalid-name checks (zero filesystem `.exists()` syscalls — safe on every UI keystroke).
pub fn preview_batch_rename_fast(
    entries: &[FileEntry],
    rules: &[BatchRenameRule],
) -> Vec<BatchRenamePreview> {
    let mut compiled_regexes: Vec<Option<(Result<Regex, String>, String)>> =
        Vec::with_capacity(rules.len());
    for rule in rules {
        if !rule.find.is_empty() && rule.use_regex {
            compiled_regexes.push(Some((
                Regex::new(&rule.find).map_err(|e| e.to_string()),
                normalize_capture_refs(&rule.replace),
            )));
        } else {
            compiled_regexes.push(None);
        }
    }

    let today_str = Utc::now().format("%Y-%m-%d").to_string();

    let mut previews: Vec<BatchRenamePreview> = entries
        .iter()
        .enumerate()
        .map(|(idx, entry)| {
            let mut current_name = entry.name.clone();
            let mut regex_invalid = false;
            let is_dir = entry.is_dir();
            let date_str = entry
                .modified
                .map(|dt| dt.format("%Y-%m-%d").to_string());
            let date_ref = date_str.as_deref().unwrap_or(&today_str);

            for (rule_idx, rule) in rules.iter().enumerate() {
                if !rule.template.trim().is_empty() {
                    let step = rule.counter_step.max(1);
                    let counter_val = rule.counter_start.saturating_add(idx.saturating_mul(step));
                    current_name =
                        apply_template(&rule.template, &current_name, is_dir, date_ref, counter_val);
                }

                if !rule.find.is_empty() {
                    if rule.use_regex {
                        match &compiled_regexes[rule_idx] {
                            Some((Ok(re), normalized_replace)) => {
                                current_name = re
                                    .replace_all(&current_name, normalized_replace.as_str())
                                    .into_owned();
                            }
                            Some((Err(_), _)) => {
                                regex_invalid = true;
                            }
                            None => {}
                        }
                    } else {
                        current_name = current_name.replace(&rule.find, &rule.replace);
                    }
                }

                current_name = apply_case_transform(&current_name, is_dir, rule.case_transform);

                if !rule.prefix.is_empty() || !rule.suffix.is_empty() {
                    let (stem, ext) = split_name(&current_name, is_dir);
                    let updated_stem = format!("{}{}{}", rule.prefix, stem, rule.suffix);
                    current_name = join_name(&updated_stem, &ext);
                }

                if rule.trim_whitespace {
                    let (stem, ext) = split_name(&current_name, is_dir);
                    current_name = join_name(stem.trim(), ext.trim());
                }
            }

            let new_path = match entry.path.parent() {
                Some(parent) => parent.join(&current_name),
                None => PathBuf::from(&current_name),
            };
            let changed = current_name != entry.name;
            let is_invalid = regex_invalid || !is_valid_windows_filename(&current_name);

            BatchRenamePreview {
                original_path: entry.path.clone(),
                original_name: entry.name.clone(),
                new_name: current_name,
                new_path,
                has_collision: false,
                is_invalid,
                changed,
            }
        })
        .collect();

    // Intra-batch target path frequency (case-insensitive on Windows).
    let mut target_counts: HashMap<String, usize> = HashMap::with_capacity(previews.len());
    for p in &previews {
        *target_counts
            .entry(normalize_path_key(&p.new_path))
            .or_insert(0) += 1;
    }

    for p in &mut previews {
        let target_key = normalize_path_key(&p.new_path);
        p.has_collision = target_counts.get(&target_key).copied().unwrap_or(0) > 1;
    }

    previews
}

/// Checks external filesystem `.exists()` collisions for changed targets (run off UI thread).
pub fn check_external_collisions(previews: &mut [BatchRenamePreview]) {
    let mut changed_origins: HashSet<String> = HashSet::with_capacity(previews.len());
    for p in previews.iter() {
        if p.changed {
            changed_origins.insert(normalize_path_key(&p.original_path));
        }
    }

    for p in previews.iter_mut() {
        if !p.changed || p.has_collision {
            continue;
        }
        let target_key = normalize_path_key(&p.new_path);
        let orig_key = normalize_path_key(&p.original_path);
        if target_key != orig_key && !changed_origins.contains(&target_key) && p.new_path.exists() {
            p.has_collision = true;
        }
    }
}

/// Computes live before/after rename previews with both intra-batch and external disk collision checks.
pub fn preview_batch_rename(
    entries: &[FileEntry],
    rules: &[BatchRenameRule],
) -> Vec<BatchRenamePreview> {
    let mut previews = preview_batch_rename_fast(entries, rules);
    check_external_collisions(&mut previews);
    previews
}

fn make_temp_path(parent: &Path, idx: usize, salt: u128) -> PathBuf {
    let pid = std::process::id();
    let mut attempt = 0usize;
    loop {
        let candidate = parent.join(format!(".velofm_rename_tmp_{pid}_{salt}_{idx}_{attempt}"));
        if !candidate.exists() {
            return candidate;
        }
        attempt += 1;
    }
}

/// Applies validated batch renames via two-phase temp staging (safe for swaps/cycles)
/// and returns an atomic `UndoAction::BatchRename`.
pub fn apply_batch_rename(previews: &[BatchRenamePreview]) -> Result<UndoAction, String> {
    let active: Vec<&BatchRenamePreview> = previews.iter().filter(|p| p.changed).collect();
    if active.is_empty() {
        return Ok(UndoAction::BatchRename { pairs: Vec::new() });
    }

    for p in &active {
        if p.is_invalid {
            return Err(format!("Invalid target filename: '{}'", p.new_name));
        }
        if p.has_collision {
            return Err(format!("Filename collision for: '{}'", p.new_name));
        }
    }

    let salt = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    // Phase 1: move all sources to unique temp names in their respective parent dirs.
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::with_capacity(active.len());
    for (idx, p) in active.iter().enumerate() {
        let parent = p
            .original_path
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let tmp = make_temp_path(parent, idx, salt);
        if let Err(err) = fs::rename(&p.original_path, &tmp) {
            // Roll back any already-staged renames.
            for (orig, staged_tmp, _) in staged.into_iter().rev() {
                let _ = fs::rename(&staged_tmp, &orig);
            }
            return Err(format!(
                "Failed to stage rename '{}' -> '{}': {err}",
                p.original_path.display(),
                p.new_name
            ));
        }
        staged.push((p.original_path.clone(), tmp, p.new_path.clone()));
    }

    // Phase 2: move all staged temp paths to their final destinations.
    let mut completed_indices: Vec<usize> = Vec::with_capacity(staged.len());
    for (idx, (_, tmp, dest)) in staged.iter().enumerate() {
        if let Err(err) = fs::rename(tmp, dest) {
            let dest_display = dest.display().to_string();
            // Roll back completed Phase 2 items to temp, then all temp items back to original.
            for done_idx in completed_indices.into_iter().rev() {
                let (_, ref done_tmp, ref done_dest) = staged[done_idx];
                let _ = fs::rename(done_dest, done_tmp);
            }
            for (orig, staged_tmp, _) in staged.into_iter().rev() {
                let _ = fs::rename(&staged_tmp, &orig);
            }
            return Err(format!(
                "Failed to finalize rename '{dest_display}': {err}",
            ));
        }
        completed_indices.push(idx);
    }

    let pairs = staged
        .into_iter()
        .map(|(orig, _, dest)| (orig, dest))
        .collect();

    Ok(UndoAction::BatchRename { pairs })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EntryKind, FileAttributes};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_rename_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_entry(dir: &Path, name: &str) -> FileEntry {
        FileEntry {
            name: name.to_string(),
            path: dir.join(name),
            kind: EntryKind::File,
            size: 1,
            modified: None,
            created: None,
            extension: String::new(),
            attributes: FileAttributes::empty(),
            git_status: None,
            tag: None,
        }
    }

    #[test]
    fn regex_capture_groups_and_case_transforms() {
        let dir = temp_dir("regex_case");
        let entries = vec![
            make_entry(&dir, "IMG_001_SummerTrip.jpg"),
            make_entry(&dir, "IMG_002_WinterTrip.jpg"),
        ];

        let rules = vec![BatchRenameRule {
            find: r"^IMG_(\d+)_(.+)\.jpg$".into(),
            replace: "$2_$1.jpg".into(),
            use_regex: true,
            case_transform: CaseTransform::SnakeCase,
            ..Default::default()
        }];

        let previews = preview_batch_rename(&entries, &rules);
        assert_eq!(previews[0].new_name, "summer_trip_001.jpg");
        assert_eq!(previews[1].new_name, "winter_trip_002.jpg");
        assert!(!previews[0].has_collision);
        assert!(!previews[0].is_invalid);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn template_counter_and_invalid_windows_names() {
        let dir = temp_dir("template_invalid");
        let entries = vec![
            make_entry(&dir, "a.txt"),
            make_entry(&dir, "b.txt"),
        ];

        let template_rule = BatchRenameRule {
            template: "photo_{counter:03}.{ext}".into(),
            counter_start: 1,
            counter_step: 1,
            ..Default::default()
        };
        let previews = preview_batch_rename(&entries, &[template_rule]);
        assert_eq!(previews[0].new_name, "photo_001.txt");
        assert_eq!(previews[1].new_name, "photo_002.txt");

        let bad_rule = BatchRenameRule {
            template: "CON.{ext}".into(),
            ..Default::default()
        };
        let bad_previews = preview_batch_rename(&entries, &[bad_rule]);
        assert!(bad_previews[0].is_invalid);
        assert!(bad_previews[0].has_collision);

        let illegal_char_rule = BatchRenameRule {
            template: "bad:name.{ext}".into(),
            ..Default::default()
        };
        let illegal_previews = preview_batch_rename(&entries, &[illegal_char_rule]);
        assert!(illegal_previews[0].is_invalid);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn collision_detection_and_two_phase_swap_rename() {
        let dir = temp_dir("swap");
        fs::write(dir.join("alpha.txt"), b"ALPHA").unwrap();
        fs::write(dir.join("beta.txt"), b"BETA").unwrap();
        fs::write(dir.join("existing.txt"), b"EXIST").unwrap();

        // External collision check
        let entries_col = vec![make_entry(&dir, "alpha.txt")];
        let col_rule = BatchRenameRule {
            template: "existing.txt".into(),
            ..Default::default()
        };
        let col_previews = preview_batch_rename(&entries_col, &[col_rule]);
        assert!(col_previews[0].has_collision);
        assert!(apply_batch_rename(&col_previews).is_err());

        // Cycle / swap rename: alpha.txt <-> beta.txt
        let swap_previews = vec![
            BatchRenamePreview {
                original_path: dir.join("alpha.txt"),
                original_name: "alpha.txt".into(),
                new_name: "beta.txt".into(),
                new_path: dir.join("beta.txt"),
                has_collision: false,
                is_invalid: false,
                changed: true,
            },
            BatchRenamePreview {
                original_path: dir.join("beta.txt"),
                original_name: "beta.txt".into(),
                new_name: "alpha.txt".into(),
                new_path: dir.join("alpha.txt"),
                has_collision: false,
                is_invalid: false,
                changed: true,
            },
        ];

        let undo = apply_batch_rename(&swap_previews).unwrap();
        match undo {
            UndoAction::BatchRename { pairs } => assert_eq!(pairs.len(), 2),
            other => panic!("unexpected undo: {other:?}"),
        }
        assert_eq!(fs::read(dir.join("alpha.txt")).unwrap(), b"BETA");
        assert_eq!(fs::read(dir.join("beta.txt")).unwrap(), b"ALPHA");

        let _ = fs::remove_dir_all(&dir);
    }
}
