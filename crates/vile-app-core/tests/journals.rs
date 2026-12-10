//! Journal names, listing and the trash guard. Nothing here moves a file to the real Trash.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use vile_app_core::journals::{
    is_journal_name, list_journals, next_journal_dir, read_journal, trash_journals,
};

/// A fresh folder under the system temp dir, removed on drop.
struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> TempRoot {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "vile-app-core-journals-{}-{tag}-{nanos}-{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        TempRoot(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn journal_folder(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const PLAN: &str = r#"{"format":"vile.journal","plan_digest":"d1",
    "plan":{"target":{"product":"Corne v4","uid":"501abc","serial":"s"},
            "steps":[{"write":1},{"write":2},{"write":3}]},
    "before":{},"intended":{},"created_unix_ms":1796401590888}"#;

/// tauri: journal_names_accept_only_the_writer_forms
#[test]
fn journal_names_accept_only_the_writer_forms() {
    assert!(is_journal_name("apply-1796401590888"));
    assert!(is_journal_name("apply-1796401590888-2"));
    assert!(!is_journal_name("apply-"));
    assert!(!is_journal_name("apply-12/../x"));
    assert!(!is_journal_name("../apply-1"));
    assert!(!is_journal_name("apply-1x"));
    assert!(!is_journal_name("apply-1-"));
    assert!(!is_journal_name("apply-1-2-3"));
    assert!(!is_journal_name("backup"));
}

/// tauri: finished_journal_is_described_from_its_plan
#[test]
fn finished_journal_is_described_from_its_plan() {
    let temp = TempRoot::new("finished");
    let dir = journal_folder(temp.path(), "apply-1796401590888");
    std::fs::write(dir.join("plan.json"), PLAN).unwrap();
    std::fs::write(dir.join("backup.vil"), vec![0u8; 10]).unwrap();
    let events = "{\"event\":\"started\"}\n{\"event\":\"finished\"}\n\n";
    std::fs::write(dir.join("events.jsonl"), events).unwrap();
    let journal = read_journal(&dir);
    assert_eq!(journal.name, "apply-1796401590888");
    assert_eq!(journal.created_ms, 1796401590888);
    assert_eq!(journal.product, "Corne v4");
    assert_eq!(journal.uid, "501abc");
    assert_eq!(journal.steps, 3);
    assert!(journal.finished);
    assert!(journal.readable);
    assert_eq!(journal.bytes, (PLAN.len() + 10 + events.len()) as u64);
}

/// tauri: unfinished_journal_is_not_finished
#[test]
fn unfinished_journal_is_not_finished() {
    let temp = TempRoot::new("unfinished");
    let dir = journal_folder(temp.path(), "apply-1796401590888-2");
    std::fs::write(dir.join("plan.json"), PLAN).unwrap();
    std::fs::write(dir.join("events.jsonl"), "{\"event\":\"written\"}\n").unwrap();
    let journal = read_journal(&dir);
    assert!(!journal.finished);
    assert!(journal.readable);
}

/// tauri: journal_with_unreadable_plan_is_listed_as_unreadable
#[test]
fn journal_with_unreadable_plan_is_listed_as_unreadable() {
    let temp = TempRoot::new("unreadable");
    let dir = journal_folder(temp.path(), "apply-1796401590888");
    std::fs::write(dir.join("plan.json"), "{ not json").unwrap();
    let journal = read_journal(&dir);
    assert!(!journal.readable);
    assert_eq!(journal.product, "Unreadable journal");
    assert_eq!(journal.created_ms, 1796401590888);
    assert_eq!(journal.steps, 0);
    assert!(!journal.finished);
}

/// Not in tauri: a missing journals root lists as empty, not as an error.
#[test]
fn missing_root_lists_nothing() {
    let temp = TempRoot::new("missing");
    let root = temp.path().join("not-there");
    assert_eq!(list_journals(&root), Ok(Vec::new()));
}

/// Not in tauri: listing skips other folders and sorts newest first, then by name.
#[test]
fn listing_keeps_only_journal_folders_newest_first() {
    let temp = TempRoot::new("listing");
    let root = temp.path();
    journal_folder(root, "apply-1796401590888");
    journal_folder(root, "apply-1796401590999");
    journal_folder(root, "apply-1796401590999-2");
    journal_folder(root, "backup-1796401591000");
    std::fs::write(root.join("apply-file"), "not a folder").unwrap();
    let names: Vec<String> = list_journals(root)
        .unwrap()
        .into_iter()
        .map(|j| j.name)
        .collect();
    assert_eq!(
        names,
        vec![
            "apply-1796401590999-2".to_string(),
            "apply-1796401590999".to_string(),
            "apply-1796401590888".to_string(),
        ]
    );
}

/// Not in tauri: a bad name stops the trash before any folder is touched.
#[test]
fn trash_rejects_a_bad_name_before_moving_anything() {
    let temp = TempRoot::new("bad-name");
    let root = temp.path();
    let good = journal_folder(root, "apply-1796401590888");
    let names = vec!["apply-1796401590888".to_string(), "../apply-1".to_string()];
    assert_eq!(
        trash_journals(root, &names),
        Err("not a journal name: ../apply-1".to_string())
    );
    assert!(good.is_dir());
}

/// Not in tauri: a name that is not a folder in the root is refused, and nothing moves.
#[test]
fn trash_rejects_a_missing_journal_folder() {
    let temp = TempRoot::new("missing-folder");
    let names = vec!["apply-1796401590888".to_string()];
    assert_eq!(
        trash_journals(temp.path(), &names),
        Err("journal apply-1796401590888 is not a folder in the journals folder".to_string())
    );
}

#[test]
fn next_journal_dir_picks_a_valid_non_colliding_name() {
    let temp = TempRoot::new("next-dir");
    let first = next_journal_dir(temp.path());
    let first_name = first.file_name().unwrap().to_str().unwrap();
    assert!(is_journal_name(first_name), "got {first_name}");
    std::fs::create_dir_all(&first).unwrap();

    let second = next_journal_dir(temp.path());
    let second_name = second.file_name().unwrap().to_str().unwrap();
    assert!(is_journal_name(second_name), "got {second_name}");
    assert_ne!(first, second);
}
