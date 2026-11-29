use super::{model::digest, repository::*, service::ProfileService};
use crate::core::{
    git_backup,
    merge::{self, snapshot},
    skill_store::SkillStore,
};
use git2::Repository;
use std::{fs, path::Path, process::Command};
fn git(dir: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Profile Test",
            "-c",
            "user.email=p@example.test",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8_lossy(&result.stdout).trim().into()
}
fn seed(dir: &Path, body: &str) {
    fs::create_dir_all(dir.join("personal-context")).unwrap();
    fs::create_dir_all(dir.join(".skills-manager/skills")).unwrap();
    fs::write(dir.join(PROFILE_PATH), body).unwrap();
    fs::write(
        dir.join(META_PATH),
        serde_json::to_string(&Manifest {
            schema_version: 1,
            profile_id: "global".into(),
            content_path: PROFILE_PATH.into(),
            content_sha256: digest(body.as_bytes()),
        })
        .unwrap(),
    )
    .unwrap();
    fs::write(
        dir.join(".skills-manager/protocol.json"),
        r#"{"schema_version":1,"merge_protocol":3,"required_features":["personal_context_v1"]}"#,
    )
    .unwrap();
    fs::write(
        dir.join(".skills-manager/schema.json"),
        r#"{"schema_version":1,"app_min_version":"2.0.0","created_by":"skills-manager"}"#,
    )
    .unwrap();
}
fn init() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let dir = base.join("skills");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-b", "main"]);
    let remote = base.join("remote.git");
    Repository::init_bare(&remote).unwrap();
    git(&dir, &["remote", "add", "origin", remote.to_str().unwrap()]);
    (tmp, base, dir)
}
fn commit(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", message]);
}
#[test]
fn profile_is_not_residual_and_hash_mismatch_is_rejected() {
    let (_tmp, _base, dir) = init();
    seed(&dir, "shared");
    commit(&dir, "seed");
    let repo = Repository::open(&dir).unwrap();
    let tree = repo.head().unwrap().peel_to_tree().unwrap();
    let object = read_tree(&repo, &tree).unwrap().unwrap();
    assert_eq!(object.text, "shared");
    let snap = snapshot::read_snapshot(&repo, &tree).unwrap();
    assert!(!snap.residual.contains_key(PROFILE_PATH));
    assert!(!snap.residual.contains_key(META_PATH));
    fs::write(dir.join(PROFILE_PATH), "tampered").unwrap();
    commit(&dir, "tampered");
    let tree = repo.head().unwrap().peel_to_tree().unwrap();
    assert!(read_tree(&repo, &tree).is_err());
}
#[test]
fn profile_three_way_never_selects_a_newer_timestamp_on_conflict() {
    let (_tmp, _base, dir) = init();
    let repo = Repository::open(&dir).unwrap();
    let mut objects = Vec::new();
    for text in ["base", "left", "right"] {
        seed(&dir, text);
        commit(&dir, text);
        objects.push(
            read_tree(&repo, &repo.head().unwrap().peel_to_tree().unwrap())
                .unwrap()
                .unwrap(),
        );
    }
    assert!(choose(Some(&objects[0]), Some(&objects[1]), Some(&objects[2])).is_err());
    assert!(choose(Some(&objects[0]), None, Some(&objects[2])).is_err());
    assert_eq!(
        choose(Some(&objects[0]), Some(&objects[0]), Some(&objects[2]))
            .unwrap()
            .unwrap()
            .text,
        "right"
    );
}
#[test]
fn unreviewed_worktree_profile_cannot_be_committed_by_backup() {
    let (_tmp, _base, dir) = init();
    seed(&dir, "published");
    commit(&dir, "seed");
    fs::write(dir.join(PROFILE_PATH), "unreviewed").unwrap();
    assert!(git_backup::commit_all_unlocked(&dir, "backup").is_err());
    assert_eq!(
        git(&dir, &["show", "HEAD:personal-context/PROFILE.md"]),
        "published"
    );
}
#[test]
fn approved_export_is_explicit_and_legacy_merge_cannot_bypass_profile_review() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    let mut service = ProfileService::new(base.clone(), Vec::new()).unwrap();
    let rev = service.snapshot().unwrap().revision;
    service.save(&rev, "local main", "edit").unwrap();
    let rev = service.snapshot().unwrap().revision;
    drop(service);
    assert!(!dir.join(PROFILE_PATH).exists());
    approved_export(&base, &dir, &rev).unwrap();
    guard_worktree(&dir).unwrap();
    git_backup::configure_device_identity(&dir, "test").unwrap();
    git_backup::commit_all_unlocked(&dir, "publish profile").unwrap();
    assert_eq!(
        git(&dir, &["show", "HEAD:personal-context/PROFILE.md"]),
        "local main"
    );
    assert!(git(&dir, &["log", "-1", "--format=%B"]).contains("Skills-Manager-Protocol: 3"));
    let store = SkillStore::new(&base.join("test.sqlite")).unwrap();
    store.set_setting("merge_engine", "system").unwrap();
    assert!(merge::gated_pull_unlocked(&store, &dir)
        .unwrap_err()
        .to_string()
        .contains("PROFILE"));
}
#[test]
fn future_protocol_does_not_get_silently_downgraded() {
    let (_tmp, _base, dir) = init();
    seed(&dir, "old");
    fs::write(
        dir.join(".skills-manager/protocol.json"),
        r#"{"schema_version":1,"merge_protocol":99,"required_features":["future"]}"#,
    )
    .unwrap();
    assert!(crate::core::merge::protocol::ensure_protocol_file(&dir).is_err());
    assert!(
        fs::read_to_string(dir.join(".skills-manager/protocol.json"))
            .unwrap()
            .contains("99")
    );
}
#[test]
fn manually_committed_unreviewed_profile_cannot_hitchhike_on_push() {
    let (_tmp, _base, dir) = init();
    seed(&dir, "one");
    commit(&dir, "manual content without human review in app");
    assert!(guard_push(&dir).is_err());
}

#[test]
fn snapshot_tags_containing_unreviewed_profile_are_not_publishable() {
    let (_tmp, _base, dir) = init();
    seed(&dir, "unreviewed rescue");
    commit(&dir, "rescue without approval");
    let repo = Repository::open(&dir).unwrap();
    let tip = repo.head().unwrap().target().unwrap();
    assert!(!tag_publishable(&repo, tip).unwrap());
}

#[test]
fn publication_requires_its_own_preview_and_stale_master_is_not_exported() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut service = ProfileService::new(base, Vec::new()).unwrap();
    let rev = service.snapshot().unwrap().revision;
    service.save(&rev, "first", "edit").unwrap();
    let preview = service.publication_preview().unwrap();
    assert!(!dir.join(PROFILE_PATH).exists());
    let rev = service.snapshot().unwrap().revision;
    service.save(&rev, "second", "edit").unwrap();
    assert!(service.approve_publication(&preview.id).is_err());
    assert!(!dir.join(PROFILE_PATH).exists());
    let preview = service.publication_preview().unwrap();
    service.approve_publication(&preview.id).unwrap();
    assert_eq!(
        git(&dir, &["show", "HEAD:personal-context/PROFILE.md"]),
        "second"
    );
    guard_push(&dir).unwrap();
}
#[test]
fn incoming_repository_profile_becomes_a_proposal_and_review_does_not_distribute() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut service = ProfileService::new(base, Vec::new()).unwrap();
    let rev = service.snapshot().unwrap().revision;
    service.save(&rev, "local", "edit").unwrap();
    let preview = service.publication_preview().unwrap();
    service.approve_publication(&preview.id).unwrap();
    seed(&dir, "remote version");
    commit(
        &dir,
        &format!(
            "external reviewed\n\nSkills-Manager-Protocol: 3\nAgentDeck-Profile-Reviewed: {}",
            digest(b"remote version")
        ),
    );
    service.repository_info().unwrap();
    let snapshot = service.snapshot().unwrap();
    assert_eq!(snapshot.content, "local");
    let p = snapshot
        .proposals
        .iter()
        .find(|p| p.kind == "repository")
        .unwrap();
    service
        .review_repository(&p.id, "accept", Some("reviewed combined"))
        .unwrap();
    assert_eq!(service.snapshot().unwrap().content, "reviewed combined");
    assert_eq!(
        fs::read_to_string(dir.join(PROFILE_PATH)).unwrap(),
        "remote version"
    );
}
#[test]
fn unreviewed_worktree_content_can_be_reviewed_then_explicitly_published() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut service = ProfileService::new(base, Vec::new()).unwrap();
    let rev = service.snapshot().unwrap().revision;
    service.save(&rev, "local", "edit").unwrap();
    let preview = service.publication_preview().unwrap();
    service.approve_publication(&preview.id).unwrap();
    fs::write(dir.join(PROFILE_PATH), "edited in checkout").unwrap();
    assert!(guard_worktree(&dir).is_err());
    let info = service.repository_info().unwrap();
    assert!(info.worktree_changed);
    let snapshot = service.snapshot().unwrap();
    let p = snapshot
        .proposals
        .iter()
        .find(|p| p.kind == "worktree")
        .unwrap();
    service
        .review_repository(&p.id, "accept", Some("approved checkout edit"))
        .unwrap();
    assert!(guard_worktree(&dir).is_err());
    let preview = service.publication_preview().unwrap();
    service.approve_publication(&preview.id).unwrap();
    guard_worktree(&dir).unwrap();
    assert_eq!(
        git(&dir, &["show", "HEAD:personal-context/PROFILE.md"]),
        "approved checkout edit"
    );
}

#[test]
fn repository_proposals_are_refreshed_when_the_commit_changes() {
    let (_tmp, base, dir) = init();
    seed(&dir, "first");
    commit(&dir, "first");
    let mut service = ProfileService::new(base, Vec::new()).unwrap();
    assert_eq!(service.snapshot().unwrap().proposals.len(), 1);
    seed(&dir, "second");
    commit(&dir, "second");
    let snapshot = service.snapshot().unwrap();
    assert_eq!(snapshot.proposals.len(), 1);
    assert_eq!(snapshot.proposals[0].source_content, "second");
}
#[test]
fn completed_merge_approval_does_not_poison_subsequent_syncs() {
    let (_tmp, base, dir) = init();
    seed(&dir, "first");
    commit(&dir, "first");
    let mut service = ProfileService::new(base, Vec::new()).unwrap();
    let rev = service.snapshot().unwrap().revision;
    service.save(&rev, "reviewed", "edit").unwrap();
    let h = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["update-ref", "refs/remotes/origin/main", &h]);
    approve_merge(&dir, &h, &h, &service.active().unwrap().revision).unwrap();
    fs::write(dir.join("skill.txt"), "new unrelated commit").unwrap();
    commit(&dir, "next");
    let repo = Repository::open(&dir).unwrap();
    assert!(resolution_for_merge(
        &dir,
        &repo,
        repo.head().unwrap().target().unwrap(),
        git2::Oid::from_str(&h).unwrap()
    )
    .unwrap()
    .is_none());
}
#[test]
fn restoring_pre_profile_backup_preserves_local_active_and_capability() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git(&dir, &["tag", "sm-v-before-profile"]);
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut service = ProfileService::new(base, Vec::new()).unwrap();
    let rev = service.snapshot().unwrap().revision;
    service.save(&rev, "local active", "edit").unwrap();
    let preview = service.publication_preview().unwrap();
    service.approve_publication(&preview.id).unwrap();
    git_backup::restore_snapshot_version_unlocked(&dir, "sm-v-before-profile").unwrap();
    assert_eq!(service.active().unwrap().text, "local active");
    assert!(enabled_repo(&dir).unwrap());
    guard_worktree(&dir).unwrap();
}

#[test]
fn publication_requires_review_of_a_new_repository_version_first() {
    let (_tmp, base, dir) = init();
    seed(&dir, "incoming");
    commit(&dir, "incoming");
    let mut service = ProfileService::new(base, Vec::new()).unwrap();
    let revision = service.active().unwrap().revision;
    service.save(&revision, "my version", "edit").unwrap();
    assert!(service.publication_preview().is_err());
    let snapshot = service.snapshot().unwrap();
    let p = snapshot
        .proposals
        .iter()
        .find(|p| p.kind == "repository")
        .unwrap();
    service.review_repository(&p.id, "ignore", None).unwrap();
    assert!(service.publication_preview().is_ok());
}

#[test]
fn review_pre_activation_profile_file_cannot_enter_backup_or_push() {
    let (_tmp, _base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    fs::create_dir(dir.join("personal-context")).unwrap();
    fs::write(dir.join(PROFILE_PATH), "private unreviewed").unwrap();
    assert!(git_backup::commit_all_unlocked(&dir, "ordinary backup").is_err());
    commit(&dir, "manually committed without review");
    assert!(guard_push(&dir).is_err());
}
#[test]
fn review_publication_is_bound_to_remote_destination_before_commit_and_push() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut s = ProfileService::new(base.clone(), vec![]).unwrap();
    s.save("missing", "private main", "edit").unwrap();
    let p = s.publication_preview().unwrap();
    let other = base.join("other.git");
    Repository::init_bare(&other).unwrap();
    git(
        &dir,
        &["remote", "set-url", "origin", other.to_str().unwrap()],
    );
    assert!(s.approve_publication(&p.id).is_err());
    assert!(!dir.join(PROFILE_PATH).exists());
    let p = s.publication_preview().unwrap();
    s.approve_publication(&p.id).unwrap();
    git(
        &dir,
        &[
            "config",
            "remote.origin.pushurl",
            base.join("remote.git").to_str().unwrap(),
        ],
    );
    assert!(guard_push(&dir).is_err());
}
#[test]
fn review_clean_autocrlf_checkout_keeps_profile_valid() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut s = ProfileService::new(base, vec![]).unwrap();
    s.save("missing", "first\nsecond\n", "edit").unwrap();
    let p = s.publication_preview().unwrap();
    s.approve_publication(&p.id).unwrap();
    git(&dir, &["config", "core.autocrlf", "true"]);
    fs::remove_file(dir.join(PROFILE_PATH)).unwrap();
    git(&dir, &["checkout", "HEAD", "--", PROFILE_PATH]);
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    guard_worktree(&dir).unwrap();
    assert!(!s.snapshot().unwrap().repository.worktree_changed);
}
#[test]
fn review_reclone_preserves_uncommitted_profile_when_remote_has_no_profile() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git(&dir, &["push", "-u", "origin", "main"]);
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut s = ProfileService::new(base.clone(), vec![]).unwrap();
    s.save("missing", "published", "edit").unwrap();
    let p = s.publication_preview().unwrap();
    s.approve_publication(&p.id).unwrap();
    drop(s);
    fs::write(dir.join(PROFILE_PATH), "only remaining private edit").unwrap();
    let result = git_backup::reclone_from_remote_unlocked(
        &dir,
        base.join("remote.git").to_str().unwrap(),
        &[],
    );
    assert!(result.is_err());
    assert_eq!(
        fs::read_to_string(dir.join(PROFILE_PATH)).unwrap(),
        "only remaining private edit"
    );
    assert!(dir.join(".git").exists());
}
#[test]
fn review_system_merge_refuses_new_remote_capabilities_before_mutation() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    let old = git(&dir, &["rev-parse", "HEAD"]);
    seed(&dir, "incoming profile");
    commit(&dir, "remote v3");
    let new = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["update-ref", "refs/remotes/origin/main", &new]);
    git(&dir, &["reset", "--hard", &old]);
    assert!(git_backup::merge_branch_system(&dir, "main").is_err());
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), old);
    assert!(!base.join("personal-context/ACTIVE.md").exists());
}
fn diverged_review_fixture() -> (
    tempfile::TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    String,
    String,
) {
    let (tmp, base, dir) = init();
    seed(&dir, "base");
    commit(&dir, "base");
    let original = git(&dir, &["rev-parse", "HEAD"]);
    seed(&dir, "theirs");
    commit(&dir, "theirs");
    let theirs = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["reset", "--hard", &original]);
    seed(&dir, "ours");
    commit(&dir, "ours");
    let ours = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["update-ref", "refs/remotes/origin/main", &theirs]);
    (tmp, base, dir, ours, theirs)
}
#[test]
fn review_conflict_is_visible_even_if_active_matches_incoming_and_after_ignore() {
    let (_tmp, base, _dir, _ours, _theirs) = diverged_review_fixture();
    let mut s = ProfileService::new(base, vec![]).unwrap();
    s.save("missing", "theirs", "edit").unwrap();
    let snap = s.snapshot().unwrap();
    assert!(snap.repository.conflict);
    assert_eq!(snap.proposals.len(), 1);
    let p = &snap.proposals[0];
    assert_eq!(p.base_content, "base");
    s.review_repository(&p.id, "ignore", None).unwrap();
    assert!(!s.snapshot().unwrap().proposals.is_empty());
}
#[test]
fn review_adopting_incoming_never_grants_permission_to_publish_private_master() {
    let (_tmp, base, dir) = init();
    seed(&dir, "base");
    commit(&dir, "base");
    let old = git(&dir, &["rev-parse", "HEAD"]);
    seed(&dir, "incoming");
    commit(&dir, "incoming");
    let incoming = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["reset", "--hard", &old]);
    git(&dir, &["update-ref", "refs/remotes/origin/main", &incoming]);
    let mut s = ProfileService::new(base, vec![]).unwrap();
    s.save("missing", "base", "edit").unwrap();
    let snap = s.snapshot().unwrap();
    let p = snap.proposals.iter().find(|p| p.kind != "target").unwrap();
    s.review_repository(&p.id, "accept", Some("private local selection"))
        .unwrap();
    assert!(permit(&dir).unwrap().is_none());
}
#[test]
fn review_stale_merge_permit_regenerates_a_reviewable_conflict() {
    let (_tmp, base, dir, ours, theirs) = diverged_review_fixture();
    let mut s = ProfileService::new(base, vec![]).unwrap();
    s.save("missing", "reviewed", "edit").unwrap();
    approve_merge(&dir, &ours, &theirs, &s.active().unwrap().revision).unwrap();
    let rev = s.active().unwrap().revision;
    s.save(&rev, "new local main", "edit").unwrap();
    let snap = s.snapshot().unwrap();
    assert!(snap.repository.error.is_none());
    assert!(snap.repository.conflict);
    assert!(!snap.proposals.is_empty());
}

#[test]
fn review_interrupted_first_publication_can_be_previewed_and_completed_again() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut s = ProfileService::new(base.clone(), vec![]).unwrap();
    s.save("missing", "approved text", "edit").unwrap();
    let preview = s.publication_preview().unwrap();
    s.store.target("pending-publication", &preview.id).unwrap();
    approved_export(&base, &dir, &preview.revision).unwrap();
    fs::remove_file(dir.join(META_PATH)).unwrap();
    fs::remove_file(dir.join(".skills-manager/protocol.json")).unwrap();
    drop(s);
    let mut s = ProfileService::new(base, vec![]).unwrap();
    let next = s.publication_preview().unwrap();
    assert_eq!(next.id, preview.id);
    s.approve_publication(&next.id).unwrap();
    guard_worktree(&dir).unwrap();
    assert_eq!(
        git(&dir, &["show", "HEAD:personal-context/PROFILE.md"]),
        "approved text"
    );
}

#[test]
fn review_removing_published_profile_keeps_active_and_sticky_protocol_after_confirmation() {
    let (_tmp, base, dir) = init();
    fs::write(dir.join(".gitignore"), "").unwrap();
    commit(&dir, "initial");
    git_backup::configure_device_identity(&dir, "test").unwrap();
    let mut s = ProfileService::new(base, vec![]).unwrap();
    s.save("missing", "keep local", "edit").unwrap();
    let p = s.publication_preview().unwrap();
    s.approve_publication(&p.id).unwrap();
    let p = s.removal_publication_preview().unwrap();
    assert!(dir.join(PROFILE_PATH).exists());
    s.approve_publication(&p.id).unwrap();
    assert!(!dir.join(PROFILE_PATH).exists());
    assert_eq!(s.active().unwrap().text, "keep local");
    assert!(enabled_repo(&dir).unwrap());
    guard_push(&dir).unwrap();
}
