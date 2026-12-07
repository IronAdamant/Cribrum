//! The on-disk store, outside the model's context.
//!
//! Layout under the Cribrum directory (`.cribrum` in the project):
//!
//! ```text
//! inbox.md                          owner notes, picked up on the next prompt
//! inbox/<stamp>.md                  notes already picked up
//! store/sessions/<session>/
//!   items.jsonl                     constraints and decisions found so far
//!   spills.jsonl                    tool output that was spilled
//!   spills.reported                 how many spills earlier receipts covered
//!   originals/                      spilled output and item originals
//!   pending.json                    what PreCompact saw, for PostCompact
//!   compacts/<stamp>/transcript.jsonl and receipt.json
//!   receipt.json                    the latest receipt
//! ```
//!
//! Paths written into receipts are relative to the Cribrum directory, such
//! as `store/sessions/abc/originals/c1.txt`.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn at(root: impl Into<PathBuf>) -> Store {
        Store { root: root.into() }
    }

    /// `CRIBRUM_DIR` if set, else `.cribrum` in `CLAUDE_PROJECT_DIR`, else in
    /// the hook's `cwd`, else in the current directory.
    pub fn locate(cwd: Option<&str>) -> Store {
        if let Some(dir) = env::var_os("CRIBRUM_DIR").filter(|d| !d.is_empty()) {
            return Store::at(PathBuf::from(dir));
        }
        let base = env::var_os("CLAUDE_PROJECT_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| cwd.filter(|c| !c.is_empty()).map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        Store::at(base.join(".cribrum"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `store/sessions/<session>`, with the id made safe for a file name.
    pub fn session_rel(&self, session_id: &str) -> String {
        format!("store/sessions/{}", safe_name(session_id))
    }

    /// The absolute path of a store-relative path. Absolute paths pass through.
    pub fn abs(&self, rel: &str) -> PathBuf {
        let p = Path::new(rel);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.root.join(p)
        }
    }

    pub fn display(&self, rel: &str) -> String {
        self.abs(rel).display().to_string()
    }

    /// Writes the whole file through a temporary name, so readers never see half.
    pub fn write(&self, rel: &str, contents: &[u8]) -> io::Result<()> {
        let path = self.abs(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension(format!("tmp{}", std::process::id()));
        fs::write(&tmp, contents)?;
        fs::rename(&tmp, &path)
    }

    pub fn read(&self, rel: &str) -> io::Result<Option<String>> {
        match fs::read(self.abs(rel)) {
            Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Appends one line in a single write, so concurrent hooks do not interleave.
    pub fn append_line(&self, rel: &str, line: &str) -> io::Result<()> {
        let path = self.abs(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut f = OpenOptions::new().create(true).append(true).open(path)?;
        let mut buf = String::with_capacity(line.len() + 1);
        buf.push_str(line);
        buf.push('\n');
        f.write_all(buf.as_bytes())
    }

    pub fn read_lines(&self, rel: &str) -> io::Result<Vec<String>> {
        Ok(self
            .read(rel)?
            .map(|t| {
                t.lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn copy_in(&self, from: &Path, rel: &str) -> io::Result<()> {
        let to = self.abs(rel);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(from, to).map(|_| ())
    }
}

/// Keeps letters, digits, `-` and `_`; anything else becomes `_`.
pub fn safe_name(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        "unknown".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names() {
        assert_eq!(safe_name("ab-12_c"), "ab-12_c");
        assert_eq!(safe_name("../x y"), "___x_y");
        assert_eq!(safe_name(""), "unknown");
    }
}
