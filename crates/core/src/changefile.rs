//! Change files: header, records, footer; written once with temp-file-then-rename (PLAN.md section 4).

use crate::ids::{format_stamp, is_stamp};
use crate::record::{FORMAT_VERSION, Record, RecordError};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Longest accepted line.
pub const MAX_LINE: usize = 1 << 20;
/// Largest accepted change file.
pub const MAX_FILE: u64 = 256 << 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub l10nkit: u64,
    pub device: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub app: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Footer {
    end: bool,
    count: usize,
}

/// A complete, parsed change file.
#[derive(Clone, Debug)]
pub struct ChangeFile {
    pub header: Header,
    /// Every record line between header and footer, byte for byte (including unknown types).
    pub lines: Vec<String>,
    /// Records of known types that passed validation.
    pub records: Vec<Record>,
    /// Lines that failed validation and were skipped.
    pub invalid: Vec<(usize, RecordError)>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// No valid footer yet: probably still syncing. Try again on the next scan.
    #[error("incomplete change file")]
    Incomplete,
    /// Written by a newer app. The project must open read-only.
    #[error("change file format {0} is newer than this app supports")]
    TooNew(u64),
    #[error("invalid change file: {0}")]
    Invalid(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// True for `<16 hex>.jsonl`.
pub fn is_change_file_name(name: &str) -> bool {
    name.len() == 22 && name.ends_with(".jsonl") && is_stamp(&name[..16])
}

/// Writes `changes/<device>/<stamp>.jsonl` atomically and returns its path.
pub fn write_change_file(
    device_dir: &Path,
    stamp: u64,
    header: &Header,
    lines: &[String],
) -> io::Result<PathBuf> {
    fs::create_dir_all(device_dir)?;
    let stamp = format_stamp(stamp);
    let tmp = device_dir.join(format!(".{stamp}.tmp"));
    let path = device_dir.join(format!("{stamp}.jsonl"));
    {
        let mut f = io::BufWriter::new(File::create(&tmp)?);
        serde_json::to_writer(&mut f, header)?;
        f.write_all(b"\n")?;
        for line in lines {
            debug_assert!(!line.contains('\n'));
            f.write_all(line.as_bytes())?;
            f.write_all(b"\n")?;
        }
        serde_json::to_writer(
            &mut f,
            &Footer {
                end: true,
                count: lines.len(),
            },
        )?;
        f.write_all(b"\n")?;
        let f = f.into_inner().map_err(|e| e.into_error())?;
        f.sync_all()?;
    }
    fs::rename(&tmp, &path)?;
    #[cfg(unix)]
    if let Ok(dir) = File::open(device_dir) {
        let _ = dir.sync_all();
    }
    Ok(path)
}

/// Reads and validates a change file written by `device`.
pub fn read_change_file(path: &Path, device: &str) -> Result<ChangeFile, ReadError> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_FILE {
        return Err(ReadError::Invalid("file too large".into()));
    }
    let bytes = fs::read(path)?;
    parse_change_file(&bytes, device)
}

pub fn parse_change_file(bytes: &[u8], device: &str) -> Result<ChangeFile, ReadError> {
    // A file still being synced may be cut anywhere, so anything malformed at the end is "incomplete".
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err(ReadError::Incomplete);
    };
    if !text.ends_with('\n') {
        return Err(ReadError::Incomplete);
    }
    let all: Vec<&str> = text[..text.len() - 1].split('\n').collect();
    if all.len() < 2 || all.iter().any(|l| l.len() > MAX_LINE) {
        return Err(ReadError::Incomplete);
    }
    let footer: Footer =
        serde_json::from_str(all[all.len() - 1]).map_err(|_| ReadError::Incomplete)?;
    if !footer.end || footer.count != all.len() - 2 {
        return Err(ReadError::Incomplete);
    }
    let header: Header =
        serde_json::from_str(all[0]).map_err(|e| ReadError::Invalid(format!("bad header: {e}")))?;
    if header.l10nkit > FORMAT_VERSION {
        return Err(ReadError::TooNew(header.l10nkit));
    }
    if header.device != device {
        return Err(ReadError::Invalid(
            "header device does not match its folder".into(),
        ));
    }
    let lines: Vec<String> = all[1..all.len() - 1]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut records = Vec::with_capacity(lines.len());
    let mut invalid = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        match Record::parse(line, device) {
            Ok(Some(r)) => records.push(r),
            Ok(None) => {}
            Err(e) => invalid.push((i + 2, e)),
        }
    }
    Ok(ChangeFile {
        header,
        lines,
        records,
        invalid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: &str = "k3f7x2m7q2ab";

    fn header() -> Header {
        Header {
            l10nkit: 1,
            device: DEV.into(),
            author: "Ada".into(),
            app: "0.1.0".into(),
        }
    }

    #[test]
    fn write_then_read() {
        let dir = tempfile::tempdir().unwrap();
        let line =
            format!(r#"{{"t":"locale","id":"0193a5c2f1e80000-{DEV}","parents":[],"loc":"fr"}}"#);
        let unknown = r#"{"t":"future","x":1}"#.to_string();
        let path = write_change_file(
            dir.path(),
            0x0193a5c2f1e80001,
            &header(),
            &[line.clone(), unknown.clone()],
        )
        .unwrap();
        assert_eq!(path.file_name().unwrap(), "0193a5c2f1e80001.jsonl");
        assert!(is_change_file_name("0193a5c2f1e80001.jsonl"));
        let cf = read_change_file(&path, DEV).unwrap();
        assert_eq!(cf.lines, vec![line, unknown]);
        assert_eq!(cf.records.len(), 1);
        assert_eq!(cf.header.author, "Ada");
        // No temp file is left behind.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn truncated_is_incomplete() {
        let dir = tempfile::tempdir().unwrap();
        let line =
            format!(r#"{{"t":"locale","id":"0193a5c2f1e80000-{DEV}","parents":[],"loc":"fr"}}"#);
        let path = write_change_file(dir.path(), 1, &header(), &[line]).unwrap();
        let bytes = fs::read(&path).unwrap();
        for cut in 0..bytes.len() {
            assert!(
                matches!(
                    parse_change_file(&bytes[..cut], DEV),
                    Err(ReadError::Incomplete) | Err(ReadError::Invalid(_))
                ),
                "cut {cut}"
            );
        }
        assert!(parse_change_file(&bytes, DEV).is_ok());
        assert!(matches!(
            parse_change_file(&bytes, "aaaaaaaaaaaa"),
            Err(ReadError::Invalid(_))
        ));
    }

    #[test]
    fn newer_format_is_flagged() {
        let text =
            format!("{{\"l10nkit\":2,\"device\":\"{DEV}\"}}\n{{\"end\":true,\"count\":0}}\n");
        assert!(matches!(
            parse_change_file(text.as_bytes(), DEV),
            Err(ReadError::TooNew(2))
        ));
    }
}
