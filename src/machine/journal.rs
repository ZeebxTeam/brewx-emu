//! The runtime journal: the game's own messages and, when asked, the API calls it makes.
//!
//! **Why it is a file and not only stderr.** The Qt interface has no terminal, and the line that
//! matters is the one right before a game stops or draws the wrong thing. Each line goes to disk
//! immediately (`LineWriter`): a buffer would keep exactly that line in memory.
//!
//! The library does not decide when to record. `brewx-headless` opens it from the command line and
//! the Qt interface from a button while the game runs; both only call [`Journal`] through
//! [`Machine`](super::Machine).

use std::io::{self, LineWriter, Write};
use std::path::{Path, PathBuf};

/// Where the game's output goes, and which API calls are traced.
pub struct Journal {
    /// `None` turns the call trace off. `Some("")` traces every call; otherwise the call name
    /// must contain the text — `IDisplay`, `IFileMgr`, `vsnprintf`.
    trace: Option<String>,
    file: Option<LineWriter<std::fs::File>>,
    path: Option<PathBuf>,
}

/// `*`, `all` and the empty string all mean "every call". The sentinel exists because an empty
/// argument is not preserved by every shell (PowerShell drops it).
fn normalize_filter(filter: Option<String>) -> Option<String> {
    filter.map(|f| {
        if f.is_empty()
            || f == "*"
            || f.eq_ignore_ascii_case("all")
            || f.eq_ignore_ascii_case("tudo")
        {
            String::new()
        } else {
            f
        }
    })
}

impl Journal {
    pub fn new(trace: Option<String>) -> Self {
        Self {
            trace: normalize_filter(trace),
            file: None,
            path: None,
        }
    }

    /// The active filter, or `None` when calls are not being traced.
    pub fn trace(&self) -> Option<&str> {
        self.trace.as_deref()
    }

    pub fn set_trace(&mut self, filter: Option<String>) {
        self.trace = normalize_filter(filter);
    }

    pub fn is_recording(&self) -> bool {
        self.file.is_some()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Starts (or restarts) the file at `path`, writing `header` first.
    pub fn open(&mut self, path: &Path, header: &str) -> io::Result<()> {
        self.close();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = LineWriter::new(std::fs::File::create(path)?);
        file.write_all(header.as_bytes())?;
        self.file = Some(file);
        self.path = Some(path.to_path_buf());
        Ok(())
    }

    /// Closes the file. A failed flush is deliberate silence: the log is an instrument, and an
    /// instrument that fails must not take the game down with it.
    pub fn close(&mut self) {
        if let Some(mut file) = self.file.take() {
            let _ = file.flush();
        }
        self.path = None;
    }

    /// Writes one already-formatted line, if a file is open.
    pub fn write(&mut self, line: &str) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        let _ = writeln!(file, "{line}");
    }

    /// Writes one line prefixed with the frame it happened in.
    pub fn write_at(&mut self, frame: u32, line: &str) {
        self.write(&format!("[{frame}] {line}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("brewx-journal-{}-{name}", std::process::id()))
    }

    /// The file is created with the header, receives the lines and is closed; writing after
    /// closing does nothing instead of failing.
    #[test]
    fn writes_the_header_and_the_lines_and_survives_a_closed_file() {
        let dir = temp_dir("basico");
        let path = dir.join("nested").join("jogo.log");
        let mut journal = Journal::new(Some("IDisplay".into()));
        journal.open(&path, "cabecalho\n---\n").unwrap();
        assert!(journal.is_recording());
        assert_eq!(journal.path(), Some(path.as_path()));
        journal.write("primeira");
        journal.write_at(7, "segunda");
        journal.close();
        assert!(!journal.is_recording());
        journal.write("depois de fechar");
        assert_eq!(journal.path(), None);

        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "cabecalho\n---\nprimeira\n[7] segunda\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The filter is data, not a switch: `Some("")` traces everything and `None` nothing.
    #[test]
    fn the_filter_is_kept_apart_from_the_file() {
        let mut journal = Journal::new(None);
        assert_eq!(journal.trace(), None);
        journal.set_trace(Some(String::new()));
        assert_eq!(journal.trace(), Some(""));
        journal.set_trace(Some("IFileMgr".into()));
        assert_eq!(journal.trace(), Some("IFileMgr"));
    }

    /// Shells that drop an empty argument can ask for every call with `*` or `all`.
    #[test]
    fn the_all_sentinels_become_the_empty_filter() {
        for text in ["*", "all", "ALL", "tudo", ""] {
            let mut journal = Journal::new(Some(text.into()));
            assert_eq!(journal.trace(), Some(""), "{text:?}");
            journal.set_trace(Some(text.into()));
            assert_eq!(journal.trace(), Some(""), "{text:?}");
        }
    }
}
