use super::{
    model::render_target,
    service::{ProfileService, TargetDefinition, TargetEdit},
};
use std::fs;
use tempfile::TempDir;

fn fixture() -> (TempDir, std::path::PathBuf, Vec<TargetDefinition>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let agent = root.join("agent");
    fs::create_dir(&agent).unwrap();
    fs::write(agent.join("GEMINI.md"), "Only this agent\n").unwrap();
    let targets = vec![
        TargetDefinition::new("gemini_cli", agent.clone(), "GEMINI.md"),
        TargetDefinition::new("antigravity", agent, "GEMINI.md"),
    ];
    (tmp, root.join("base"), targets)
}

fn initial_distribution(s: &mut ProfileService) -> String {
    let snapshot = s.snapshot().unwrap();
    s.save(&snapshot.revision, "shared", "edit").unwrap();
    let target = s.snapshot().unwrap().targets.remove(0);
    let preview = s
        .preview(vec![TargetEdit::normal(&target.id, &target.revision)])
        .unwrap();
    let result = s.apply(&preview.id).unwrap();
    assert!(result.iter().all(|r| r.error.is_none()));
    target.id
}

#[test]
fn local_save_and_inspection_never_modify_agent_files_or_repository() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    let mut s = ProfileService::new(base.clone(), targets).unwrap();
    let snapshot = s.snapshot().unwrap();
    s.save(&snapshot.revision, "about me", "edit").unwrap();
    assert_eq!(s.snapshot().unwrap().content, "about me");
    assert_eq!(fs::read_to_string(path).unwrap(), "Only this agent\n");
    assert!(!base.join("skills/personal-context/PROFILE.md").exists());
    assert_eq!(s.history().unwrap().len(), 1);
}

#[test]
fn shared_physical_target_is_written_once_and_agent_changes_require_review() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    let mut s = ProfileService::new(base, targets).unwrap();
    let id = initial_distribution(&mut s);
    let snapshot = s.snapshot().unwrap();
    assert_eq!(snapshot.targets.len(), 1);
    assert_eq!(snapshot.targets[0].agents.len(), 2);
    let changed = render_target(&fs::read_to_string(&path).unwrap(), "agent learned").unwrap();
    fs::write(&path, changed).unwrap();
    let inspected = s.snapshot().unwrap();
    assert_eq!(inspected.content, "shared");
    assert_eq!(inspected.proposals.len(), 1);
    let target = &inspected.targets[0];
    assert!(s
        .preview(vec![TargetEdit::normal(&id, &target.revision)])
        .unwrap()
        .items[0]
        .error
        .is_some());
    s.review(
        &inspected.proposals[0].id,
        "accept",
        Some("reviewed learning"),
    )
    .unwrap();
    assert_eq!(s.snapshot().unwrap().content, "reviewed learning");
    assert!(fs::read_to_string(&path).unwrap().contains("agent learned"));
    let target = s.snapshot().unwrap().targets.remove(0);
    let preview = s
        .preview(vec![TargetEdit::normal(&id, &target.revision)])
        .unwrap();
    assert!(s.apply(&preview.id).unwrap()[0].error.is_none());
    assert!(fs::read_to_string(path)
        .unwrap()
        .starts_with("Only this agent\n"));
    assert!(s.snapshot().unwrap().proposals.is_empty());
}

#[test]
fn stale_source_master_and_distribution_are_rejected_without_writes() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    let mut s = ProfileService::new(base, targets).unwrap();
    initial_distribution(&mut s);
    let before = s.snapshot().unwrap();
    let preview = s
        .preview(vec![TargetEdit::normal(
            &before.targets[0].id,
            &before.targets[0].revision,
        )])
        .unwrap();
    s.save(&before.revision, "master changed", "edit").unwrap();
    assert!(s.apply(&preview.id).is_err());
    assert!(!fs::read_to_string(&path)
        .unwrap()
        .contains("master changed"));
    let current = fs::read_to_string(&path).unwrap();
    fs::write(&path, render_target(&current, "first learning").unwrap()).unwrap();
    let proposal = s.snapshot().unwrap().proposals.remove(0);
    fs::write(&path, render_target(&current, "second learning").unwrap()).unwrap();
    assert!(s
        .review(&proposal.id, "accept", Some("first learning"))
        .is_err());
    assert_eq!(s.snapshot().unwrap().content, "master changed");
    let stale = s.snapshot().unwrap();
    s.save(&stale.revision, "newer", "edit").unwrap();
    assert!(s.save(&stale.revision, "stale", "edit").is_err());
    assert_eq!(s.snapshot().unwrap().content, "newer");
}

#[test]
fn ignore_survives_restart_without_authorizing_overwrite_and_history_restores() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    {
        let mut s = ProfileService::new(base.clone(), targets.clone()).unwrap();
        initial_distribution(&mut s);
        fs::write(
            &path,
            render_target(&fs::read_to_string(&path).unwrap(), "unwanted").unwrap(),
        )
        .unwrap();
        let proposal = s.snapshot().unwrap().proposals.remove(0);
        s.review(&proposal.id, "ignore", None).unwrap();
    }
    let mut s = ProfileService::new(base, targets).unwrap();
    let snapshot = s.snapshot().unwrap();
    assert!(snapshot.proposals.is_empty());
    assert_eq!(snapshot.content, "shared");
    assert!(s
        .preview(vec![TargetEdit::normal(
            &snapshot.targets[0].id,
            &snapshot.targets[0].revision
        )])
        .unwrap()
        .items[0]
        .error
        .is_some());
    s.save(&snapshot.revision, "next", "edit").unwrap();
    let entry = s
        .history()
        .unwrap()
        .into_iter()
        .find(|h| h.after_text == "shared")
        .unwrap();
    let revision = s.snapshot().unwrap().revision;
    s.restore(entry.id, &revision).unwrap();
    assert_eq!(s.snapshot().unwrap().content, "shared");
    assert_eq!(s.history().unwrap()[0].action, "restore");
}

#[cfg(unix)]
#[test]
fn links_and_late_target_changes_are_not_followed_and_batch_results_are_per_target() {
    use std::os::unix::fs::symlink;
    let (tmp, base, mut targets) = fixture();
    let root = tmp.path().canonicalize().unwrap();
    let other = root.join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("CLAUDE.md"), "Claude only").unwrap();
    targets.push(TargetDefinition::new(
        "claude_code",
        other.clone(),
        "CLAUDE.md",
    ));
    let mut s = ProfileService::new(base, targets).unwrap();
    let snap = s.snapshot().unwrap();
    s.save(&snap.revision, "shared", "edit").unwrap();
    let edits = s
        .snapshot()
        .unwrap()
        .targets
        .iter()
        .map(|t| TargetEdit::normal(&t.id, &t.revision))
        .collect();
    let preview = s.preview(edits).unwrap();
    fs::remove_file(other.join("CLAUDE.md")).unwrap();
    let outside = root.join("outside.md");
    fs::write(&outside, "Do not touch").unwrap();
    symlink(&outside, other.join("CLAUDE.md")).unwrap();
    let results = s.apply(&preview.id).unwrap();
    assert_eq!(results.iter().filter(|r| r.error.is_none()).count(), 1);
    assert_eq!(results.iter().filter(|r| r.error.is_some()).count(), 1);
    assert_eq!(fs::read_to_string(outside).unwrap(), "Do not touch");
    assert!(
        s.apply(&preview.id).is_err(),
        "a preview cannot be replayed"
    );
}

#[test]
fn valid_large_context_is_distributed_without_backup_json_size_limit() {
    let (_tmp, base, targets) = fixture();
    let mut s = ProfileService::new(base, targets).unwrap();
    let snap = s.snapshot().unwrap();
    s.save(&snap.revision, &"x".repeat(150_000), "edit")
        .unwrap();
    let target = s.snapshot().unwrap().targets.remove(0);
    let preview = s
        .preview(vec![TargetEdit::normal(&target.id, &target.revision)])
        .unwrap();
    let result = s.apply(&preview.id).unwrap();
    assert!(result[0].error.is_none(), "{:?}", result[0].error);
    let snap = s.snapshot().unwrap();
    s.save(&snap.revision, &"y".repeat(150_000), "edit")
        .unwrap();
    let target = s.snapshot().unwrap().targets.remove(0);
    let preview = s
        .preview(vec![TargetEdit::normal(&target.id, &target.revision)])
        .unwrap();
    let result = s.apply(&preview.id).unwrap();
    assert!(result[0].error.is_none(), "{:?}", result[0].error);
}

#[test]
fn pending_active_journal_finishes_after_restart_once_without_overwriting_newer_edits() {
    let (_tmp, base, targets) = fixture();
    {
        let mut s = ProfileService::new(base.clone(), targets.clone()).unwrap();
        let rev = s.snapshot().unwrap().revision;
        s.save(&rev, "before crash", "edit").unwrap();
    }
    let path = base.join("personal-context/ACTIVE.md");
    let before = fs::read_to_string(&path).unwrap();
    let op = serde_json::json!({"id":"crash-test","kind":"active","target_id":"","before":before,"after":"after crash","before_revision":super::model::digest(before.as_bytes()),"action":"edit","source":"local","shared":""});
    {
        let db = rusqlite::Connection::open(base.join("personal-context/state/profile.sqlite3"))
            .unwrap();
        db.execute(
            "INSERT INTO operations(id,payload,status) VALUES('crash-test',?1,'pending')",
            [op.to_string()],
        )
        .unwrap();
    }
    fs::write(&path, "after crash").unwrap();
    {
        let mut s = ProfileService::new(base.clone(), targets.clone()).unwrap();
        assert_eq!(s.snapshot().unwrap().content, "after crash");
        assert_eq!(s.history().unwrap().len(), 2);
    }
    let s = ProfileService::new(base, targets).unwrap();
    assert_eq!(s.history().unwrap().len(), 2);
}

#[cfg(any(unix, windows))]
#[test]
fn hardlinked_agent_file_is_reported_as_unavailable_without_mutation() {
    let (tmp, base, targets) = fixture();
    let path = targets[0].path();
    let outside = tmp.path().join("linked.md");
    fs::hard_link(&path, &outside).unwrap();
    let mut s = ProfileService::new(base, targets).unwrap();
    let snap = s.snapshot().unwrap();
    assert!(snap.targets[0].error.is_some());
    assert_eq!(fs::read_to_string(outside).unwrap(), "Only this agent\n");
}

#[test]
fn target_backups_restore_the_complete_original_after_preview_and_revision_check() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    let original = fs::read_to_string(&path).unwrap();
    let mut s = ProfileService::new(base, targets).unwrap();
    initial_distribution(&mut s);
    let backup = s.target_backups().unwrap().remove(0);
    assert_eq!(backup.before_text, original);
    let preview = s.preview_target_restore(&backup.id).unwrap();
    fs::write(&path, "newer external edit").unwrap();
    assert!(s.apply(&preview.id).unwrap()[0].error.is_some());
    assert_eq!(fs::read_to_string(&path).unwrap(), "newer external edit");
    let preview = s.preview_target_restore(&backup.id).unwrap();
    assert_eq!(preview.items[0].after_text, original);
    assert!(s.apply(&preview.id).unwrap()[0].error.is_none());
    assert_eq!(fs::read_to_string(path).unwrap(), original);
    assert_eq!(s.active().unwrap().text, "shared");
}

#[test]
fn review_exclusive_only_change_never_rolls_back_a_newer_main_context() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    let mut s = ProfileService::new(base, targets).unwrap();
    initial_distribution(&mut s);
    let rev = s.active().unwrap().revision;
    s.save(&rev, "newer main", "edit").unwrap();
    fs::write(
        &path,
        fs::read_to_string(&path)
            .unwrap()
            .replace("Only this agent", "Only this agent changed"),
    )
    .unwrap();
    let snap = s.snapshot().unwrap();
    assert_eq!(snap.proposals[0].proposed_content, "newer main");
    assert!(snap.targets[0].changed);
}
#[test]
fn review_preview_rejects_silent_recreation_of_removed_managed_markers() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    let mut s = ProfileService::new(base, targets).unwrap();
    let id = initial_distribution(&mut s);
    fs::write(&path, "markers removed by agent").unwrap();
    let target = s.target(&id).unwrap();
    let mut edit = TargetEdit::normal(&id, &target.revision);
    edit.replace_external = true;
    assert!(s.preview(vec![edit.clone()]).unwrap().items[0]
        .error
        .is_some());
    edit.content = Some(render_target("markers removed by agent", "shared").unwrap());
    assert!(s.preview(vec![edit]).unwrap().items[0].error.is_none());
}
#[test]
fn review_dom_normalized_preview_preserves_unedited_mixed_line_endings() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    fs::write(&path, "prefix\r\nexclusive\nsuffix\r\n").unwrap();
    let mut s = ProfileService::new(base, targets).unwrap();
    initial_distribution(&mut s);
    let target = s.snapshot().unwrap().targets.remove(0);
    let full = fs::read_to_string(&path).unwrap();
    let draft = full
        .replace("\r\n", "\n")
        .replace("exclusive", "exclusive edited");
    let mut edit = TargetEdit::normal(&target.id, &target.revision);
    edit.content = Some(draft);
    let preview = s.preview(vec![edit]).unwrap();
    assert!(preview.items[0].error.is_none());
    assert!(s.apply(&preview.id).unwrap()[0].error.is_none());
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        full.replace("exclusive", "exclusive edited")
    );
}

#[test]
fn review_detach_keeps_file_and_unlink_requires_preview_preserving_exclusive_text() {
    let (_tmp, base, targets) = fixture();
    let path = targets[0].path();
    let mut s = ProfileService::new(base, targets).unwrap();
    let id = initial_distribution(&mut s);
    let target = s.target(&id).unwrap();
    let before = target.content.clone();
    s.detach_target(&id, &target.revision).unwrap();
    assert!(!s.target(&id).unwrap().linked);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    let p = s
        .preview(vec![TargetEdit::normal(&id, &target.revision)])
        .unwrap();
    s.apply(&p.id).unwrap();
    let p = s.preview_unlink(&id).unwrap();
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains(super::model::BEGIN));
    assert!(s.apply(&p.id).unwrap()[0].error.is_none());
    assert!(!s.target(&id).unwrap().linked);
    let after = fs::read_to_string(path).unwrap();
    assert!(after.contains("Only this agent"));
    assert!(!after.contains(super::model::BEGIN));
}
