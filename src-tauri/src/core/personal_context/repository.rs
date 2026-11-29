//! Shared repository profile object and guards. ACTIVE.md never lives here.
use super::{
    files,
    model::{digest, validate_body},
};
use crate::core::merge::{
    protocol::{self, ProtocolFile},
    snapshot::FileEntry,
};
use anyhow::{bail, Context, Result};
use git2::{ObjectType, Oid, Repository, Tree};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const PROFILE_PATH: &str = "personal-context/PROFILE.md";
pub const META_PATH: &str = ".skills-manager/personal-context.json";
pub const FEATURE: &str = "personal_context_v1";
pub const REVIEW_TRAILER: &str = "AgentDeck-Profile-Reviewed";
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileObject {
    pub text: String,
    pub hash: String,
    pub content: FileEntry,
    pub metadata: FileEntry,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub profile_id: String,
    pub content_path: String,
    pub content_sha256: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Permit {
    pub repository: String,
    pub head: String,
    pub remote_head: String,
    pub active_revision: String,
    pub profile_hash: String,
    pub purpose: String,
}

pub fn key(profile: Option<&ProfileObject>) -> &str {
    profile.map(|o| o.hash.as_str()).unwrap_or("absent")
}
pub fn canonical_repo(path: &Path) -> Result<PathBuf> {
    dunce::canonicalize(path).context("PROFILE_REPOSITORY: repository not available")
}
pub fn state_root(path: &Path) -> PathBuf {
    let configured = crate::core::central_repo::skills_dir();
    let base = if dunce::canonicalize(path).ok() == dunce::canonicalize(&configured).ok()
        && path.exists()
    {
        crate::core::central_repo::base_dir()
    } else {
        path.parent().unwrap_or(path).to_owned()
    };
    dunce::canonicalize(&base)
        .unwrap_or(base)
        .join("personal-context/state")
}
pub fn active_path(path: &Path) -> PathBuf {
    state_root(path).parent().unwrap().join("ACTIVE.md")
}
pub fn head(repo: &Repository) -> String {
    repo.head()
        .ok()
        .and_then(|h| h.target())
        .map(|o| o.to_string())
        .unwrap_or_default()
}
pub fn remote_head(repo: &Repository) -> String {
    let branch = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().map(str::to_owned))
        .unwrap_or_else(|| "main".into());
    repo.refname_to_id(&format!("refs/remotes/origin/{branch}"))
        .map(|o| o.to_string())
        .unwrap_or_default()
}
fn blob<'a>(
    repo: &'a Repository,
    tree: &Tree,
    path: &str,
) -> Result<Option<(git2::Blob<'a>, FileEntry)>> {
    let entry = match tree.get_path(Path::new(path)) {
        Ok(e) => e,
        Err(e) if e.code() == git2::ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if entry.kind() != Some(ObjectType::Blob) || ![0o100644, 0o100755].contains(&entry.filemode()) {
        bail!("PROFILE_REPOSITORY_INVALID: {path} is not a regular blob");
    }
    Ok(Some((
        repo.find_blob(entry.id())?,
        FileEntry {
            oid: entry.id(),
            mode: entry.filemode(),
        },
    )))
}
pub fn tree_protocol(repo: &Repository, tree: &Tree) -> Result<Option<ProtocolFile>> {
    blob(repo, tree, protocol::PROTOCOL_FILE_REL)?
        .map(|(b, _)| {
            let value: ProtocolFile = serde_json::from_slice(b.content())
                .context("PROFILE_PROTOCOL: invalid repository protocol")?;
            protocol::validate_supported(&value)?;
            Ok(value)
        })
        .transpose()
}
pub fn enabled(protocol: Option<&ProtocolFile>) -> bool {
    protocol.is_some_and(|p| p.required_features.iter().any(|v| v == FEATURE))
}
pub fn enabled_repo(path: &Path) -> Result<bool> {
    let repo = Repository::open(path)?;
    let mut value = false;
    if let Ok(tree) = repo.head().and_then(|h| h.peel_to_tree()) {
        value = enabled(tree_protocol(&repo, &tree)?.as_ref());
    }
    let marker = files::read(&canonical_repo(path)?.join(protocol::PROTOCOL_FILE_REL))?;
    if marker.metadata.is_some() {
        let p: ProtocolFile = serde_json::from_str(&marker.text)?;
        protocol::validate_supported(&p)?;
        value |= enabled(Some(&p));
    }
    Ok(value)
}
fn validate(text: &str, raw: &[u8]) -> Result<String> {
    let body = validate_body(text)?;
    if body != text {
        bail!("PROFILE_REPOSITORY_INVALID: shared profile must use LF");
    }
    let manifest: Manifest = serde_json::from_slice(raw)
        .context("PROFILE_REPOSITORY_INVALID: invalid profile metadata")?;
    let hash = digest(text.as_bytes());
    if manifest.schema_version != 1
        || manifest.profile_id != "global"
        || manifest.content_path != PROFILE_PATH
        || manifest.content_sha256 != hash
    {
        bail!("PROFILE_REPOSITORY_INVALID: profile metadata/path/hash do not match");
    }
    Ok(hash)
}
pub fn manifest_bytes(text: &str) -> Result<Vec<u8>> {
    let value = Manifest {
        schema_version: 1,
        profile_id: "global".into(),
        content_path: PROFILE_PATH.into(),
        content_sha256: digest(text.as_bytes()),
    };
    let mut bytes = serde_json::to_vec_pretty(&value)?;
    bytes.push(b'\n');
    Ok(bytes)
}
fn legacy_profile_skill(repo: &Repository, tree: &Tree) -> bool {
    let Ok(folder) = tree.get_path(Path::new("personal-context")) else {
        return false;
    };
    let Ok(folder) = repo.find_tree(folder.id()) else {
        return false;
    };
    if folder.get_name("SKILL.md").is_none() && folder.get_name("skill.md").is_none() {
        return false;
    }
    let Ok(meta) = tree.get_path(Path::new(".skills-manager/skills")) else {
        return false;
    };
    let Ok(meta) = repo.find_tree(meta.id()) else {
        return false;
    };
    meta.iter().any(|entry| {
        repo.find_blob(entry.id())
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(b.content()).ok())
            .is_some_and(|v| v.get("path").and_then(|p| p.as_str()) == Some("personal-context"))
    })
}
pub fn read_tree(repo: &Repository, tree: &Tree) -> Result<Option<ProfileObject>> {
    let capability = tree_protocol(repo, tree)?;
    let metadata = blob(repo, tree, META_PATH)?;
    if metadata.is_none() && !enabled(capability.as_ref()) {
        if blob(repo, tree, PROFILE_PATH)?.is_some() && !legacy_profile_skill(repo, tree) {
            bail!("PROFILE_REVIEW_REQUIRED: reserved profile content has no publication manifest");
        }
        return Ok(None);
    }
    if !enabled(capability.as_ref()) || capability.as_ref().is_some_and(|p| p.merge_protocol < 3) {
        bail!("PROFILE_PROTOCOL: profile object requires personal_context_v1 / protocol 3");
    }
    let content = blob(repo, tree, PROFILE_PATH)?;
    if content.is_none() && metadata.is_none() {
        return Ok(None);
    }
    let (content, content_entry) =
        content.context("PROFILE_REPOSITORY_INVALID: profile content missing")?;
    let (metadata, metadata_entry) =
        metadata.context("PROFILE_REPOSITORY_INVALID: profile metadata missing")?;
    let text = std::str::from_utf8(content.content())?;
    let hash = validate(text, metadata.content())?;
    let folder = tree.get_path(Path::new("personal-context"))?;
    let folder = repo.find_tree(folder.id())?;
    if folder.len() != 1 || folder.get_name("PROFILE.md").is_none() {
        bail!("PROFILE_REPOSITORY_INVALID: unexpected content in reserved profile directory");
    }
    Ok(Some(ProfileObject {
        text: text.into(),
        hash,
        content: content_entry,
        metadata: metadata_entry,
    }))
}
pub fn object_from_text(repo: &Repository, text: &str) -> Result<ProfileObject> {
    let text = validate_body(text)?;
    let bytes = manifest_bytes(&text)?;
    Ok(ProfileObject {
        hash: digest(text.as_bytes()),
        content: FileEntry {
            oid: repo.blob(text.as_bytes())?,
            mode: 0o100644,
        },
        metadata: FileEntry {
            oid: repo.blob(&bytes)?,
            mode: 0o100644,
        },
        text,
    })
}
pub fn choose(
    base: Option<&ProfileObject>,
    ours: Option<&ProfileObject>,
    theirs: Option<&ProfileObject>,
) -> Result<Option<ProfileObject>> {
    if key(ours) == key(theirs) {
        Ok(ours.cloned())
    } else if key(ours) == key(base) {
        Ok(theirs.cloned())
    } else if key(theirs) == key(base) {
        Ok(ours.cloned())
    } else {
        bail!("PROFILE_SYNC_CONFLICT: both repositories changed personal context; review it in Personal context before syncing");
    }
}
pub fn object_at(repo: &Repository, revision: &str) -> Result<Option<ProfileObject>> {
    if revision.is_empty() {
        return Ok(None);
    }
    read_tree(repo, &repo.find_commit(Oid::from_str(revision)?)?.tree()?)
}
fn working_object(path: &Path) -> Result<Option<String>> {
    let root = canonical_repo(path)?;
    let content = files::read(&root.join(PROFILE_PATH))?;
    let metadata = files::read(&root.join(META_PATH))?;
    if content.metadata.is_none() && metadata.metadata.is_none() {
        return Ok(None);
    }
    if content.metadata.is_none() || metadata.metadata.is_none() {
        bail!("PROFILE_REPOSITORY_INVALID: profile content/metadata pair incomplete");
    }
    let canonical = content.text.replace("\r\n", "\n");
    let hash = validate(&canonical, metadata.text.as_bytes())?;
    let names =
        std::fs::read_dir(root.join("personal-context"))?.collect::<std::io::Result<Vec<_>>>()?;
    if names.len() != 1 || names[0].file_name() != "PROFILE.md" {
        bail!("PROFILE_REPOSITORY_INVALID: unapproved files in reserved profile directory");
    }
    Ok(Some(hash))
}
pub fn permit(path: &Path) -> Result<Option<Permit>> {
    let file = files::read(&state_root(path).join("repository-approval.json"))?;
    if file.metadata.is_none() {
        Ok(None)
    } else {
        Ok(Some(serde_json::from_str(&file.text)?))
    }
}
fn write_permit(path: &Path, value: &Permit) -> Result<()> {
    let file = state_root(path).join("repository-approval.json");
    let previous = files::read(&file)?;
    files::replace(&file, &previous.revision, &serde_json::to_string(value)?)
}
fn valid_permit(path: &Path, repo: &Repository, value: &Permit, hash: &str) -> Result<()> {
    if value.repository != canonical_repo(path)?.to_string_lossy()
        || value.head != head(repo)
        || value.profile_hash != hash
    {
        bail!("PROFILE_CONFLICT: repository review is stale");
    }
    if value.purpose != "restore"
        && files::read(&active_path(path))?.revision != value.active_revision
    {
        bail!("PROFILE_CONFLICT: reviewed main context changed");
    }
    Ok(())
}
fn backup_unreviewed(path: &Path) -> Result<()> {
    let root = canonical_repo(path)?;
    for relative in [PROFILE_PATH, META_PATH] {
        if let Ok(file) = files::read(&root.join(relative)) {
            if file.metadata.is_some() {
                let dest = state_root(path)
                    .join("unreviewed")
                    .join(format!("{}.txt", file.revision));
                if files::read(&dest)?.metadata.is_none() {
                    files::replace(&dest, files::MISSING, &file.text)?;
                }
            }
        }
    }
    Ok(())
}
pub fn guard_worktree(path: &Path) -> Result<()> {
    if !path.join(".git").exists() {
        if path.join(META_PATH).exists() || path.join(PROFILE_PATH).exists() {
            bail!("PROFILE_REVIEW_REQUIRED: configure backup before publishing context");
        }
        return Ok(());
    }
    let repo = Repository::open(path)?;
    let h = head(&repo);
    let original = object_at(&repo, &h)?;
    let active = enabled_repo(path)?;
    if !active && !path.join(META_PATH).exists() {
        let legacy = repo
            .head()
            .and_then(|h| h.peel_to_tree())
            .ok()
            .is_some_and(|t| legacy_profile_skill(&repo, &t));
        if !path.join(PROFILE_PATH).exists() || legacy {
            return Ok(());
        }
    }
    let result = (|| -> Result<()> {
        let working = working_object(path)?;
        let expected = key(original.as_ref());
        let hash = working.as_deref().unwrap_or("absent");
        if expected != hash {
            let permit=permit(path)?.context("PROFILE_REVIEW_REQUIRED: unreviewed profile worktree change; open Personal context")?;
            valid_permit(path, &repo, &permit, hash)?;
        }
        Ok(())
    })();
    if result.is_err() {
        backup_unreviewed(path)?;
    }
    result
}
pub fn approved_export(base: &Path, path: &Path, expected: &str) -> Result<()> {
    let repo = Repository::open(path)?;
    let active = files::read(&dunce::canonicalize(base)?.join("personal-context/ACTIVE.md"))?;
    if active.revision != expected || active.metadata.is_none() {
        bail!("PROFILE_CONFLICT: main context changed before publication");
    }
    let body = validate_body(&active.text)?;
    let old = object_at(&repo, &head(&repo))?;
    let existing_permit = permit(path)?;
    if old.is_none()
        && !enabled_repo(path)?
        && path.join("personal-context").exists()
        && !existing_permit
            .as_ref()
            .is_some_and(|p| p.head == head(&repo) && p.active_revision == expected)
    {
        bail!("PROFILE_TARGET_CONFLICT: personal-context is already occupied; move it before enabling profile backup");
    }
    backup_unreviewed(path)?;
    let value = Permit {
        repository: canonical_repo(path)?.to_string_lossy().into_owned(),
        head: head(&repo),
        remote_head: remote_head(&repo),
        active_revision: expected.into(),
        profile_hash: digest(body.as_bytes()),
        purpose: "publish".into(),
    };
    bind_transport(path)?;
    write_permit(path, &value)?;
    let root = canonical_repo(path)?;
    for (relative, text) in [
        (PROFILE_PATH, body),
        (META_PATH, String::from_utf8(manifest_bytes(&active.text)?)?),
    ] {
        let dest = root.join(relative);
        let previous = files::read(&dest)?;
        files::replace(&dest, &previous.revision, &text)?;
    }
    protocol::enable_personal_context(path)?;
    Ok(())
}
pub fn reviewed_message(path: &Path, message: &str) -> Result<String> {
    if !enabled_repo(path)? {
        return Ok(if protocol::has_protocol_trailer(message) {
            message.to_owned()
        } else {
            protocol::app_commit_message(message)
        });
    }
    let working = working_object(path)?;
    let body = message
        .lines()
        .filter(|line| {
            !line.starts_with("Skills-Manager-Protocol:") && !line.starts_with(REVIEW_TRAILER)
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(format!(
        "{}\n\nSkills-Manager-Protocol: 3\n{REVIEW_TRAILER}: {}",
        body.trim_end(),
        working.as_deref().unwrap_or("absent")
    ))
}
fn unreviewed_change(repo: &Repository, commit: &git2::Commit) -> Result<bool> {
    let object = read_tree(repo, &commit.tree()?)?;
    let mut changed = commit.parent_count() == 0 && object.is_some();
    for parent in commit.parents() {
        let old = read_tree(repo, &parent.tree()?)?;
        changed |= key(old.as_ref()) != key(object.as_ref());
    }
    if !changed {
        return Ok(false);
    }
    let message = commit.message().unwrap_or_default();
    let required = format!("{REVIEW_TRAILER}: {}", key(object.as_ref()));
    let version = message.lines().rev().find_map(|s| {
        s.strip_prefix("Skills-Manager-Protocol:")
            .and_then(|v| v.trim().parse::<u32>().ok())
    });
    Ok(version != Some(3) || !message.lines().any(|s| s == required))
}
pub fn guard_push(path: &Path) -> Result<()> {
    guard_worktree(path)?;
    let repo = Repository::open(path)?;
    let h = head(&repo);
    if h.is_empty() {
        return Ok(());
    }
    if enabled_repo(path)? {
        guard_transport(path)?;
    }
    let mut walk = repo.revwalk()?;
    walk.push(Oid::from_str(&h)?)?;
    let remote = remote_head(&repo);
    if !remote.is_empty() {
        walk.hide(Oid::from_str(&remote)?)?;
    }
    for oid in walk {
        let commit = repo.find_commit(oid?)?;
        if unreviewed_change(&repo, &commit)? {
            bail!("PROFILE_REVIEW_REQUIRED: unpublished commit {} changes context without an app review; inspect repository history",commit.id());
        }
    }
    Ok(())
}
pub fn prepare_restore(path: &Path, revision: &str) -> Result<()> {
    let repo = Repository::open(path)?;
    let commit = repo.revparse_single(revision)?.peel_to_commit()?;
    let target = read_tree(&repo, &commit.tree()?)?;
    if !enabled_repo(path)? && target.is_none() {
        return Ok(());
    }
    let value = Permit {
        repository: canonical_repo(path)?.to_string_lossy().into_owned(),
        head: head(&repo),
        remote_head: remote_head(&repo),
        active_revision: String::new(),
        profile_hash: key(target.as_ref()).into(),
        purpose: "restore".into(),
    };
    write_permit(path, &value)
}
pub fn resolution_for_merge(
    path: &Path,
    repo: &Repository,
    ours: Oid,
    theirs: Oid,
) -> Result<Option<Option<ProfileObject>>> {
    let Some(value) = permit(path)? else {
        return Ok(None);
    };
    if value.purpose != "merge" || value.head != ours.to_string() {
        return Ok(None);
    }
    valid_permit(path, repo, &value, &value.profile_hash)?;
    if value.head != ours.to_string() || value.remote_head != theirs.to_string() {
        bail!("PROFILE_CONFLICT: repository advanced after review");
    }
    let active = files::read(&active_path(path))?;
    let object = object_from_text(repo, &active.text)?;
    if object.hash != value.profile_hash {
        bail!("PROFILE_CONFLICT: merge content changed after review");
    }
    Ok(Some(Some(object)))
}
pub fn approve_merge(
    path: &Path,
    expected_head: &str,
    expected_remote: &str,
    active_revision: &str,
) -> Result<()> {
    let repo = Repository::open(path)?;
    if head(&repo) != expected_head || remote_head(&repo) != expected_remote {
        bail!("PROFILE_CONFLICT: repository advanced after review");
    }
    let active = files::read(&active_path(path))?;
    if active.revision != active_revision {
        bail!("PROFILE_CONFLICT: main context changed");
    }
    write_permit(
        path,
        &Permit {
            repository: canonical_repo(path)?.to_string_lossy().into_owned(),
            head: expected_head.into(),
            remote_head: expected_remote.into(),
            active_revision: active_revision.into(),
            profile_hash: digest(active.text.as_bytes()),
            purpose: "merge".into(),
        },
    )
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ConflictRecord {
    pub base: String,
    pub local: String,
    pub remote: String,
}
pub fn record_conflict(
    path: &Path,
    repo: &Repository,
    base: Oid,
    local: Oid,
    remote: Oid,
) -> Result<()> {
    let id = digest(format!("{base}:{local}:{remote}").as_bytes());
    for (name, value) in [("base", base), ("local", local), ("remote", remote)] {
        repo.reference(
            &format!("refs/agentdeck/personal-context/{id}/{name}"),
            value,
            true,
            "pin pending profile review",
        )?;
    }
    let record = ConflictRecord {
        base: base.to_string(),
        local: local.to_string(),
        remote: remote.to_string(),
    };
    let dest = state_root(path).join("repository-conflict.json");
    let old = files::read(&dest)?;
    files::replace(&dest, &old.revision, &serde_json::to_string(&record)?)
}

pub fn tag_publishable(repo: &Repository, tip: Oid) -> Result<bool> {
    let mut walk = repo.revwalk()?;
    walk.push(tip)?;
    for oid in walk {
        if unreviewed_change(repo, &repo.find_commit(oid?)?)? {
            return Ok(false);
        }
    }
    Ok(true)
}
pub fn safe_snapshot_tag(path: &Path, tag: &str) -> bool {
    let result = (|| -> Result<bool> {
        let repo = Repository::open(path)?;
        let commit = repo
            .revparse_single(&format!("refs/tags/{tag}"))?
            .peel_to_commit()?;
        tag_publishable(&repo, commit.id())
    })();
    match result {
        Ok(true) => true,
        Ok(false) => {
            log::warn!("profile: skipped unreviewed snapshot tag {tag}");
            false
        }
        Err(error) => {
            log::warn!("profile: skipped unsupported snapshot tag {tag}: {error}");
            false
        }
    }
}
pub fn inspect_old_writes(path: &Path, repo: &Repository, base: Oid, tip: Oid) -> Result<()> {
    if let Some(value) = permit(path)? {
        if value.purpose == "merge" && value.remote_head == tip.to_string() {
            valid_permit(path, repo, &value, &value.profile_hash)?;
            return Ok(());
        }
    }
    let mut walk = repo.revwalk()?;
    walk.push(tip)?;
    walk.hide(base)?;
    for oid in walk {
        let commit = repo.find_commit(oid?)?;
        if unreviewed_change(repo, &commit)? {
            bail!("PROFILE_OLD_CLIENT_REVIEW_REQUIRED: a client changed profile without the current review protocol; review repository context first");
        }
    }
    Ok(())
}
pub fn validate_tip(path: &Path) -> Result<()> {
    let repo = Repository::open(path)?;
    if let Ok(tree) = repo.head().and_then(|h| h.peel_to_tree()) {
        read_tree(&repo, &tree)?;
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TransportBinding {
    pub repository: String,
    pub fingerprint: String,
}
/// The app always transports a profile on origin's same-named branch. Reject
/// hidden/multiple push destinations; the displayed remote must be the recipient.
pub fn transport_fingerprint(path: &Path) -> Result<String> {
    let fetch = crate::core::git_backup::run_git(path, &["remote", "get-url", "origin"])?;
    let push = crate::core::git_backup::run_git(
        path,
        &["remote", "get-url", "--push", "--all", "origin"],
    )?;
    let destinations: Vec<_> = push.lines().collect();
    if destinations.len() != 1 || destinations[0] != fetch.trim() {
        bail!("PROFILE_DESTINATION: context publication requires one push URL matching the displayed origin URL");
    }
    let branch = crate::core::git_backup::run_git(path, &["symbolic-ref", "--short", "HEAD"])?;
    Ok(digest(
        format!(
            "{}:{}:refs/heads/{}",
            canonical_repo(path)?.display(),
            push.trim(),
            branch.trim()
        )
        .as_bytes(),
    ))
}
pub fn bind_transport(path: &Path) -> Result<()> {
    let value = TransportBinding {
        repository: canonical_repo(path)?.to_string_lossy().into_owned(),
        fingerprint: transport_fingerprint(path)?,
    };
    let dest = state_root(path).join("repository-transport.json");
    let current = files::read(&dest)?;
    files::replace(&dest, &current.revision, &serde_json::to_string(&value)?)
}
pub fn guard_transport(path: &Path) -> Result<()> {
    let current = transport_fingerprint(path)?;
    let record = files::read(&state_root(path).join("repository-transport.json"))?;
    if record.metadata.is_none() {
        return bind_transport(path);
    }
    let binding: TransportBinding = serde_json::from_str(&record.text)?;
    if binding.repository != canonical_repo(path)?.to_string_lossy()
        || binding.fingerprint != current
    {
        bail!("PROFILE_DESTINATION: backup destination or branch changed; preview publication again before uploading context");
    }
    Ok(())
}

pub fn expire_merge_permit(path: &Path) -> Result<()> {
    if let Some(mut value) = permit(path)? {
        if value.purpose == "merge" {
            value.purpose = "expired".into();
            write_permit(path, &value)?;
        }
    }
    Ok(())
}
pub fn approved_remove(path: &Path, active_revision: &str) -> Result<()> {
    let repo = Repository::open(path)?;
    let resuming =
        permit(path)?.filter(|p| p.purpose == "remove" && p.active_revision == active_revision);
    if let Some(value) = resuming {
        valid_permit(path, &repo, &value, "absent")?;
    } else {
        guard_worktree(path)?;
    }
    bind_transport(path)?;
    write_permit(
        path,
        &Permit {
            repository: canonical_repo(path)?.to_string_lossy().into_owned(),
            head: head(&repo),
            remote_head: remote_head(&repo),
            active_revision: active_revision.into(),
            profile_hash: "absent".into(),
            purpose: "remove".into(),
        },
    )?;
    let root = canonical_repo(path)?;
    for name in [PROFILE_PATH, META_PATH] {
        let dest = root.join(name);
        let before = files::read(&dest)?;
        files::remove(&dest, &before.revision)?;
    }
    protocol::ensure_protocol_file(path)
}
