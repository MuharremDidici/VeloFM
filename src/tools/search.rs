use crate::model::{SearchHit, SearchQuery};
use std::sync::atomic::AtomicBool;

/// Executes a parallel recursive filename & content search, streaming hits via `on_hit`.
pub fn run_search(
    _query: &SearchQuery,
    _cancel: &AtomicBool,
    _on_hit: impl Fn(SearchHit) + Sync + Send,
) -> Result<usize, String> {
    Ok(0)
}
