//! Worker-local counters for one file. Return them with the job because the
//! coordinator's timing capture does not propagate to Rayon threads.
use serde::Serialize;
use std::{cell::RefCell, path::Path, time::Instant};

#[derive(Debug, Clone, Default, Serialize)]
pub struct FileProfile {
    pub file: String,
    pub start_ns: u64,
    pub end_ns: u64,
    pub tokens: usize,
    pub node_adds: usize,
    pub intern_calls: usize,
    pub read_ns: u64,
    pub utf8_ns: u64,
    pub source_ns: u64,
    /// Comment masking, lexing, filtering and position creation in one pass.
    pub lex_ns: u64,
    /// Wall time for combined lexing and parsing, including discarded attempts.
    pub streaming_ns: u64,
    /// Retained for clients summing old and new profiles. Now included in lex_ns.
    pub token_positions_ns: u64,
    pub arena_setup_ns: u64,
    pub parse_ns: u64,
    pub arena_finish_ns: u64,
    pub includes_ns: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Batch {
    pub wall_ns: u64,
    pub files: Vec<FileProfile>,
}

thread_local! {
    static FILE: RefCell<FileProfile> = RefCell::default();
}

pub(super) fn track<T>(start: Instant, path: &Path, run: impl FnOnce() -> T) -> (T, FileProfile) {
    let start_ns = start.elapsed().as_nanos() as u64;
    let (result, mut file) = isolated(run);
    file.end_ns = start.elapsed().as_nanos() as u64;
    file.start_ns = start_ns;
    file.file = path.to_string_lossy().into_owned();
    (result, file)
}

/// Nested Rayon work may run on a worker already profiling another file.
pub(super) fn isolated<T>(run: impl FnOnce() -> T) -> (T, FileProfile) {
    FILE.with(|cell| {
        let outer = cell.take();
        let result = run();
        (result, cell.replace(outer))
    })
}

pub(super) fn record(f: impl FnOnce(&mut FileProfile)) {
    FILE.with(|cell| f(&mut cell.borrow_mut()));
}

pub(super) fn elapsed(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_reuse_does_not_leak_counts() {
        let start = Instant::now();
        let (_, first) = track(start, Path::new("a"), || record(|f| f.tokens = 9));
        let (_, second) = track(start, Path::new("b"), || ());
        assert_eq!(first.tokens, 9);
        assert_eq!(second.tokens, 0);
        assert!(first.end_ns <= second.start_ns);
    }
}
