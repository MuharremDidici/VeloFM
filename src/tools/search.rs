use crate::model::{FileEntry, SearchHit, SearchQuery};
use ignore::{WalkBuilder, WalkState};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use rayon::prelude::*;
use regex::{Regex, RegexBuilder};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

thread_local! {
    static FILTER_MATCHER: RefCell<Matcher> = RefCell::new(Matcher::new(Config::DEFAULT));
}

#[inline]
fn ascii_subseq_match(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let mut ni = 0usize;
    let nlen = needle_lower.len();
    for &b in haystack {
        if b.to_ascii_lowercase() == needle_lower[ni] {
            ni += 1;
            if ni == nlen {
                return true;
            }
        }
    }
    false
}

/// Optional metadata filters applied during deep recursive search.
#[derive(Debug, Clone, Default)]
pub struct SearchFilters {
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub extensions: Vec<String>,
}

/// Instant fuzzy filter helper over `FileEntry` names using `nucleo-matcher`.
/// Returns matching indices into `entries` ordered by descending fuzzy score.
pub fn fuzzy_filter_entries(entries: &[FileEntry], pattern: &str) -> Vec<usize> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return (0..entries.len()).collect();
    }

    let pat = Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart);
    let ascii_needle: Option<Vec<u8>> = if trimmed.is_ascii()
        && !trimmed
            .bytes()
            .any(|b| matches!(b, b'\'' | b'^' | b'$' | b'!' | b'|' | b' ' | b'\t'))
    {
        Some(trimmed.bytes().map(|b| b.to_ascii_lowercase()).collect())
    } else {
        None
    };

    let mut scored: Vec<(u32, usize)> = if entries.len() >= 4_096 {
        entries
            .par_chunks(2048)
            .enumerate()
            .map_init(
                || (Matcher::new(Config::DEFAULT), Vec::<char>::with_capacity(128)),
                |(matcher, buf), (chunk_idx, chunk)| {
                    let base = chunk_idx * 2048;
                    let mut local = Vec::with_capacity(64);
                    for (offset, entry) in chunk.iter().enumerate() {
                        if let Some(ref needle) = ascii_needle {
                            if entry.name.is_ascii()
                                && !ascii_subseq_match(entry.name.as_bytes(), needle)
                            {
                                continue;
                            }
                        }
                        buf.clear();
                        let haystack = Utf32Str::new(&entry.name, buf);
                        if let Some(score) = pat.score(haystack, matcher) {
                            local.push((score, base + offset));
                        }
                    }
                    local
                },
            )
            .reduce(Vec::new, |mut acc, mut part| {
                acc.append(&mut part);
                acc
            })
    } else {
        let mut buf = Vec::with_capacity(128);
        let mut local = Vec::with_capacity(entries.len().min(512));
        FILTER_MATCHER.with(|cell| {
            let mut matcher = cell.borrow_mut();
            for (idx, entry) in entries.iter().enumerate() {
                if let Some(ref needle) = ascii_needle {
                    if entry.name.is_ascii() && !ascii_subseq_match(entry.name.as_bytes(), needle) {
                        continue;
                    }
                }
                buf.clear();
                let haystack = Utf32Str::new(&entry.name, &mut buf);
                if let Some(score) = pat.score(haystack, &mut matcher) {
                    local.push((score, idx));
                }
            }
        });
        local
    };

    scored.sort_unstable_by_key(|&(score, idx)| (Reverse(score), idx));
    scored.into_iter().map(|(_, idx)| idx).collect()
}

#[derive(Clone)]
enum TextMatcher {
    All,
    Substring {
        needle: String,
        case_sensitive: bool,
    },
    Regex(Regex),
}

impl TextMatcher {
    fn from_pattern(pattern: &str, use_regex: bool, case_sensitive: bool, is_filename: bool) -> Result<Self, String> {
        let trimmed = pattern.trim();
        if trimmed.is_empty() {
            return Ok(Self::All);
        }

        if use_regex {
            let re = RegexBuilder::new(trimmed)
                .case_insensitive(!case_sensitive)
                .build()
                .map_err(|e| format!("Invalid regex '{trimmed}': {e}"))?;
            return Ok(Self::Regex(re));
        }

        if is_filename && (trimmed.contains('*') || trimmed.contains('?')) {
            let regex_str = glob_to_regex(trimmed);
            let re = RegexBuilder::new(&regex_str)
                .case_insensitive(!case_sensitive)
                .build()
                .map_err(|e| format!("Invalid glob '{trimmed}': {e}"))?;
            return Ok(Self::Regex(re));
        }

        if !case_sensitive {
            if let Ok(re) = RegexBuilder::new(&regex::escape(trimmed))
                .case_insensitive(true)
                .build()
            {
                return Ok(Self::Regex(re));
            }
        }

        let needle = if case_sensitive {
            trimmed.to_string()
        } else {
            trimmed.to_lowercase()
        };
        Ok(Self::Substring {
            needle,
            case_sensitive,
        })
    }

    fn matches(&self, text: &str) -> bool {
        match self {
            Self::All => true,
            Self::Substring {
                needle,
                case_sensitive,
            } => {
                if *case_sensitive {
                    text.contains(needle)
                } else {
                    text.to_lowercase().contains(needle)
                }
            }
            Self::Regex(re) => re.is_match(text),
        }
    }
}

fn glob_to_regex(glob: &str) -> String {
    let mut out = String::with_capacity(glob.len() * 2 + 2);
    out.push('^');
    for ch in glob.chars() {
        match ch {
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '[' | ']' | '{' | '}' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push('$');
    out
}

fn try_reserve_hit(counter: &AtomicUsize, max_results: usize) -> bool {
    if max_results == 0 {
        counter.fetch_add(1, Ordering::Relaxed);
        return true;
    }
    counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
            if cur < max_results {
                Some(cur + 1)
            } else {
                None
            }
        })
        .is_ok()
}

fn truncate_snippet(line: &str, max_chars: usize) -> String {
    let trimmed = line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut s: String = trimmed.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

fn matches_extension(path: &Path, normalized_exts: &[String]) -> bool {
    if normalized_exts.is_empty() {
        return true;
    }
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    normalized_exts
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(ext))
}

#[allow(clippy::too_many_arguments)]
fn grep_file(
    path: &Path,
    size: u64,
    name: &str,
    matcher: &TextMatcher,
    cancel: &AtomicBool,
    hit_count: &AtomicUsize,
    max_results: usize,
    on_hit: &(impl Fn(SearchHit) + Sync),
) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };

    // Sniff up to 8 KiB to cleanly skip binary files containing NUL bytes.
    let mut sniff = vec![0u8; 8192];
    let Ok(n) = file.read(&mut sniff) else {
        return false;
    };
    sniff.truncate(n);
    if sniff.contains(&0) {
        return false;
    }

    let combined = Cursor::new(sniff).chain(file);
    let mut reader = BufReader::new(combined);
    let mut line_buf = Vec::with_capacity(512);
    let mut line_number = 0usize;

    loop {
        if line_number & 63 == 0 && cancel.load(Ordering::Relaxed) {
            return true;
        }
        line_buf.clear();
        match reader.read_until(b'\n', &mut line_buf) {
            Ok(0) => break,
            Ok(_) => {
                line_number += 1;
                while matches!(line_buf.last(), Some(b'\n' | b'\r')) {
                    line_buf.pop();
                }
                let line = String::from_utf8_lossy(&line_buf);
                if matcher.matches(&line) {
                    if !try_reserve_hit(hit_count, max_results) {
                        return true;
                    }
                    on_hit(SearchHit {
                        path: path.to_path_buf(),
                        name: name.to_string(),
                        is_dir: false,
                        size,
                        line_number: Some(line_number),
                        line_snippet: Some(truncate_snippet(&line, 200)),
                    });
                    if max_results > 0 && hit_count.load(Ordering::Relaxed) >= max_results {
                        return true;
                    }
                }
            }
            Err(_) => break,
        }
    }

    false
}

/// Executes a parallel recursive filename & content search, streaming hits via `on_hit`.
pub fn run_search(
    query: &SearchQuery,
    cancel: &AtomicBool,
    on_hit: impl Fn(SearchHit) + Sync + Send,
) -> Result<usize, String> {
    run_search_with_filters(query, &SearchFilters::default(), cancel, on_hit)
}

/// Executes a parallel recursive search with additional size and extension filters.
pub fn run_search_with_filters(
    query: &SearchQuery,
    filters: &SearchFilters,
    cancel: &AtomicBool,
    on_hit: impl Fn(SearchHit) + Sync + Send,
) -> Result<usize, String> {
    if !query.root.exists() {
        return Err(format!("Search root does not exist: {}", query.root.display()));
    }

    let name_matcher = TextMatcher::from_pattern(
        &query.name_pattern,
        query.use_regex,
        query.case_sensitive,
        true,
    )?;

    let content_matcher = match query.content_pattern.as_deref() {
        Some(pat) if !pat.trim().is_empty() => Some(TextMatcher::from_pattern(
            pat,
            query.use_regex,
            query.case_sensitive,
            false,
        )?),
        _ => None,
    };

    let normalized_exts: Vec<String> = filters
        .extensions
        .iter()
        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
        .collect();

    let hit_count = AtomicUsize::new(0);
    let threads = rayon::current_num_threads().clamp(2, 8);

    let mut builder = WalkBuilder::new(&query.root);
    builder
        .hidden(false)
        .follow_links(false)
        .git_ignore(query.respect_gitignore)
        .git_global(query.respect_gitignore)
        .git_exclude(query.respect_gitignore)
        .ignore(query.respect_gitignore)
        .threads(threads);

    let walker = builder.build_parallel();
    walker.run(|| {
        let name_matcher = &name_matcher;
        let content_matcher = &content_matcher;
        let normalized_exts = &normalized_exts;
        let hit_count = &hit_count;
        let on_hit = &on_hit;

        Box::new(move |entry_res| {
            if cancel.load(Ordering::Relaxed) {
                return WalkState::Quit;
            }
            if query.max_results > 0 && hit_count.load(Ordering::Relaxed) >= query.max_results {
                return WalkState::Quit;
            }

            let Ok(entry) = entry_res else {
                return WalkState::Continue;
            };
            if entry.depth() == 0 {
                return WalkState::Continue;
            }

            let path = entry.path();
            let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);

            if content_matcher.is_some() && is_dir {
                return WalkState::Continue;
            }

            let name = entry.file_name().to_string_lossy();
            if !name_matcher.matches(&name) {
                return WalkState::Continue;
            }

            if !normalized_exts.is_empty() && (is_dir || !matches_extension(path, normalized_exts)) {
                return WalkState::Continue;
            }

            let size = if is_dir {
                0
            } else {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            };

            if !is_dir {
                if let Some(min_sz) = filters.min_size {
                    if size < min_sz {
                        return WalkState::Continue;
                    }
                }
                if let Some(max_sz) = filters.max_size {
                    if size > max_sz {
                        return WalkState::Continue;
                    }
                }
            } else if filters.min_size.is_some() || filters.max_size.is_some() {
                return WalkState::Continue;
            }

            if let Some(cm) = content_matcher {
                #[cfg(windows)]
                {
                    use crate::model::FileAttributes;
                    use std::os::windows::fs::MetadataExt;
                    if entry.metadata().is_ok_and(|m| {
                        FileAttributes::from_bits_truncate(m.file_attributes()).is_cloud_only()
                    }) {
                        return WalkState::Continue;
                    }
                }
                let stop = grep_file(
                    path,
                    size,
                    &name,
                    cm,
                    cancel,
                    hit_count,
                    query.max_results,
                    on_hit,
                );
                if stop {
                    return WalkState::Quit;
                }
            } else {
                if !try_reserve_hit(hit_count, query.max_results) {
                    return WalkState::Quit;
                }
                on_hit(SearchHit {
                    path: path.to_path_buf(),
                    name: name.into_owned(),
                    is_dir,
                    size,
                    line_number: None,
                    line_snippet: None,
                });
            }

            WalkState::Continue
        })
    });

    Ok(hit_count.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EntryKind, FileAttributes};
    use std::fs;
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "velofm_search_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_entry(name: &str) -> FileEntry {
        FileEntry {
            name: name.to_string(),
            path: std::path::PathBuf::from(name),
            kind: EntryKind::File,
            size: 10,
            modified: None,
            created: None,
            extension: String::new(),
            attributes: FileAttributes::empty(),
            git_status: None,
            tag: None,
        }
    }

    #[test]
    fn fuzzy_filter_ranks_best_matches() {
        let entries = vec![
            make_entry("notes.txt"),
            make_entry("batch_rename.rs"),
            make_entry("README.md"),
            make_entry("rename_helper.rs"),
        ];
        let matched = fuzzy_filter_entries(&entries, "rnm");
        assert!(matched.contains(&1));
        assert!(matched.contains(&3));
        assert!(!matched.contains(&0));
    }

    #[test]
    fn glob_and_content_grep_skips_binary() {
        let dir = temp_dir("glob_grep");
        let sub = dir.join("nested");
        fs::create_dir_all(&sub).unwrap();
        fs::write(dir.join("alpha.rs"), "fn main() {\n    println!(\"needle\");\n}\n").unwrap();
        fs::write(sub.join("beta.rs"), "// no match here\n").unwrap();
        fs::write(dir.join("notes.txt"), "needle in txt\n").unwrap();
        fs::write(dir.join("bin.rs"), b"\x00\x01\x02needle\x00").unwrap();

        let hits = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let query = SearchQuery {
            root: dir.clone(),
            name_pattern: "*.rs".to_string(),
            content_pattern: Some("needle".to_string()),
            use_regex: false,
            case_sensitive: false,
            respect_gitignore: false,
            max_results: 50,
        };
        let count = run_search(&query, &cancel, |hit| {
            hits.lock().unwrap().push(hit);
        })
        .unwrap();

        let hits = hits.into_inner().unwrap();
        assert_eq!(count, 1);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "alpha.rs");
        assert_eq!(hits[0].line_number, Some(2));
        assert!(hits[0].line_snippet.as_deref().unwrap().contains("needle"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_respects_cancel_immediately() {
        let dir = temp_dir("cancel");
        fs::write(dir.join("a.txt"), "hello").unwrap();
        let cancel = AtomicBool::new(true);
        let hits = Mutex::new(Vec::new());
        let query = SearchQuery {
            root: dir.clone(),
            name_pattern: "*.txt".to_string(),
            content_pattern: None,
            use_regex: false,
            case_sensitive: false,
            respect_gitignore: false,
            max_results: 100,
        };
        let count = run_search(&query, &cancel, |hit| hits.lock().unwrap().push(hit)).unwrap();
        assert_eq!(count, 0);
        assert!(hits.into_inner().unwrap().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_filters_size_and_extensions() {
        let dir = temp_dir("filters");
        fs::write(dir.join("small.rs"), "12").unwrap();
        fs::write(dir.join("big.rs"), "0123456789abcdef").unwrap();
        fs::write(dir.join("big.toml"), "0123456789abcdef").unwrap();

        let hits = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let query = SearchQuery {
            root: dir.clone(),
            name_pattern: String::new(),
            content_pattern: None,
            use_regex: false,
            case_sensitive: false,
            respect_gitignore: false,
            max_results: 100,
        };
        let filters = SearchFilters {
            min_size: Some(8),
            max_size: Some(32),
            extensions: vec!["rs".to_string()],
        };
        let count = run_search_with_filters(&query, &filters, &cancel, |h| {
            hits.lock().unwrap().push(h);
        })
        .unwrap();

        let hits = hits.into_inner().unwrap();
        assert_eq!(count, 1);
        assert_eq!(hits[0].name, "big.rs");
        let _ = fs::remove_dir_all(&dir);
    }
}
