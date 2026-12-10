//! Recovery journals: one folder per apply under the journals root. Lists
//! them and moves them to the Trash, from `app/src-tauri/src/main.rs`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde::Serialize;
use serde::de::IgnoredAny;

/// One journal folder, as the clean-up sheet lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalDto {
    pub name: String,
    pub created_ms: u64,
    pub product: String,
    pub uid: String,
    pub steps: usize,
    pub finished: bool,
    pub bytes: u64,
    pub readable: bool,
}

/// The fields of `plan.json` that the list needs. Other fields are ignored.
#[derive(Deserialize)]
struct JournalFile {
    created_unix_ms: u64,
    plan: JournalPlan,
}

#[derive(Deserialize)]
struct JournalPlan {
    target: JournalTarget,
    steps: Vec<IgnoredAny>,
}

#[derive(Deserialize)]
struct JournalTarget {
    product: Option<String>,
    uid: String,
}

/// The number after `apply-` in a journal folder name, if it has one.
fn folder_stamp(name: &str) -> Option<u64> {
    name.strip_prefix("apply-")?.split('-').next()?.parse().ok()
}

/// Whether `name` is `apply-<ms>` or `apply-<ms>-<n>`, with nothing else.
/// Only names the writer produces pass, so a name cannot leave the root.
pub fn is_journal_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("apply-") else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut parts = rest.splitn(2, '-');
    let stamp = parts.next().unwrap_or("");
    let copy = parts.next();
    digits(stamp) && copy.is_none_or(digits)
}

/// Whether the last non-empty line of `events.jsonl` is a `finished` event.
fn journal_finished(dir: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join("events.jsonl")) else {
        return false;
    };
    text.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .and_then(|event| event.get("event")?.as_str().map(|s| s == "finished"))
        .unwrap_or(false)
}

/// The total size of the files directly inside `dir`.
fn journal_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

/// Next unused journal folder path under `root`: `apply-<unix_ms>`, or
/// `apply-<unix_ms>-<n>` when that folder already exists.
pub fn next_journal_dir(root: &Path) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let mut dir = root.join(format!("apply-{stamp}"));
    let mut n = 1usize;
    while dir.exists() {
        dir = root.join(format!("apply-{stamp}-{n}"));
        n += 1;
    }
    dir
}

/// Describes one journal folder. A folder whose `plan.json` cannot be read is still listed.
pub fn read_journal(dir: &Path) -> JournalDto {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let finished = journal_finished(dir);
    let bytes = journal_bytes(dir);
    let plan = std::fs::read(dir.join("plan.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<JournalFile>(&raw).ok());
    match plan {
        Some(file) => JournalDto {
            name,
            created_ms: file.created_unix_ms,
            product: file
                .plan
                .target
                .product
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| "Unknown keyboard".to_string()),
            uid: file.plan.target.uid,
            steps: file.plan.steps.len(),
            finished,
            bytes,
            readable: true,
        },
        None => JournalDto {
            created_ms: folder_stamp(&name).unwrap_or(0),
            name,
            product: "Unreadable journal".to_string(),
            uid: String::new(),
            steps: 0,
            finished,
            bytes,
            readable: false,
        },
    }
}

/// Lists the journal folders in `root`, newest first. A missing root is an empty list.
pub fn list_journals(root: &Path) -> Result<Vec<JournalDto>, String> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("could not read the journals folder: {e}")),
    };
    let mut journals: Vec<JournalDto> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("apply-"))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .map(|path| read_journal(&path))
        .collect();
    journals.sort_by(|a, b| {
        b.created_ms
            .cmp(&a.created_ms)
            .then_with(|| b.name.cmp(&a.name))
    });
    Ok(journals)
}

/// Moves the named journal folders in `root` to the system Trash. Returns how many moved.
/// Every name is checked before the first move. A failed move stops the rest;
/// the moves before it stay done.
pub fn trash_journals(root: &Path, names: &[String]) -> Result<usize, String> {
    if let Some(bad) = names.iter().find(|name| !is_journal_name(name)) {
        return Err(format!("not a journal name: {bad}"));
    }
    let mut moved = 0;
    for name in names {
        let path = root.join(name);
        if !path.is_dir() {
            return Err(format!(
                "journal {name} is not a folder in the journals folder"
            ));
        }
        trash::delete(&path).map_err(|e| format!("could not move {name} to the Trash: {e}"))?;
        moved += 1;
    }
    Ok(moved)
}
