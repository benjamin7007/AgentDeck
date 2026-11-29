use super::{
    files,
    model::{digest, validate_body},
    repository as repo,
    service::{ProfileService, Proposal},
};
use crate::core::{git_backup, merge};
use anyhow::{bail, Context, Result};
use git2::{Oid, Repository};
use rusqlite::params;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct RepositoryInfo {
    pub is_repo: bool,
    pub remote_url: Option<String>,
    pub head: String,
    pub remote_head: String,
    pub published_content: Option<String>,
    pub incoming_content: Option<String>,
    pub matches_active: bool,
    pub conflict: bool,
    pub can_resume: bool,
    pub worktree_changed: bool,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileRevision {
    pub path: String,
    pub revision: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublicationPreview {
    pub id: String,
    pub purpose: String,
    pub revision: String,
    pub head: String,
    pub remote_head: String,
    pub worktree_revision: String,
    pub before_files: Vec<FileRevision>,
    pub transport: String,
    pub before_text: String,
    pub after_text: String,
    pub remote_url: Option<String>,
    pub first_publication: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepositoryProposalData {
    pub head: String,
    pub remote_head: String,
    pub source_commit: String,
    pub source_hash: String,
    pub worktree_revision: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct RepositoryState {
    last_hash: Option<String>,
    ignored_hash: Option<String>,
    reviewed_worktree: Option<String>,
}

fn file_revisions(path: &std::path::Path) -> Result<Vec<FileRevision>> {
    let path = repo::canonical_repo(path)?;
    [
        repo::PROFILE_PATH,
        repo::META_PATH,
        merge::protocol::PROTOCOL_FILE_REL,
    ]
    .iter()
    .map(|name| {
        Ok(FileRevision {
            path: (*name).into(),
            revision: files::read(&path.join(name))?.revision,
        })
    })
    .collect()
}
pub(super) fn worktree_revision(path: &std::path::Path) -> Result<String> {
    Ok(digest(
        file_revisions(path)?
            .iter()
            .map(|v| format!("{}:", v.revision))
            .collect::<String>()
            .as_bytes(),
    ))
}
impl ProfileService {
    pub fn repository_path(&self) -> std::path::PathBuf {
        self.base.join("skills")
    }
    fn repo_state(&self) -> Result<RepositoryState> {
        Ok(self
            .store
            .get("targets", "repository-state")?
            .unwrap_or_default())
    }
    fn save_repo_state(&self, state: &RepositoryState) -> Result<()> {
        self.store.target("repository-state", state)
    }
    fn resumable_export(&self) -> Result<Option<PublicationPreview>> {
        let Some(id) = self.store.get::<String>("targets", "pending-publication")? else {
            return Ok(None);
        };
        let Some(p) = self.store.get::<PublicationPreview>("previews", &id)? else {
            return Ok(None);
        };
        if p.purpose != "publish" && p.purpose != "remove" {
            return Ok(None);
        }
        let path = self.repository_path();
        let repository = Repository::open(&path)?;
        if repo::head(&repository) != p.head
            || repo::remote_head(&repository) != p.remote_head
            || self.active()?.revision != p.revision
            || repo::transport_fingerprint(&path)? != p.transport
        {
            return Ok(None);
        }
        let used: bool =
            self.store
                .conn
                .query_row("SELECT used!=0 FROM previews WHERE id=?1", [&id], |r| {
                    r.get(0)
                })?;
        if used {
            return Ok(None);
        }
        let Some(permit) = repo::permit(&path)? else {
            return Ok(None);
        };
        if permit.purpose != p.purpose
            || permit.repository != repo::canonical_repo(&path)?.to_string_lossy()
            || permit.head != p.head
            || permit.remote_head != p.remote_head
            || permit.active_revision != p.revision
            || permit.profile_hash
                != if p.purpose == "remove" {
                    "absent".into()
                } else {
                    digest(p.after_text.as_bytes())
                }
        {
            return Ok(None);
        }
        let capability = merge::protocol::ProtocolFile {
            schema_version: 1,
            merge_protocol: 3,
            required_features: vec![repo::FEATURE.into()],
        };
        let desired = if p.purpose == "remove" {
            [
                files::MISSING.into(),
                files::MISSING.into(),
                p.before_files
                    .get(2)
                    .context("PROFILE_PREVIEW: missing protocol revision")?
                    .revision
                    .clone(),
            ]
        } else {
            [
                digest(p.after_text.as_bytes()),
                digest(&repo::manifest_bytes(&p.after_text)?),
                digest(&merge::protocol::protocol_file_bytes(&capability)?),
            ]
        };
        let current = file_revisions(&path)?;
        if current.len() == p.before_files.len()
            && current
                .iter()
                .zip(&p.before_files)
                .zip(desired)
                .all(|((now, before), after)| {
                    now.path == before.path
                        && (now.revision == before.revision || now.revision == after)
                })
        {
            Ok(Some(p))
        } else {
            Ok(None)
        }
    }
    pub fn repository_info(&mut self) -> Result<RepositoryInfo> {
        let path = self.repository_path();
        if !path.join(".git").exists() {
            return Ok(RepositoryInfo::default());
        }
        let repository = Repository::open(&path)?;
        let active = self.active()?;
        let h = repo::head(&repository);
        let remote = repo::remote_head(&repository);
        let local_object = repo::object_at(&repository, &h)?;
        let incoming = if !remote.is_empty()
            && !h.is_empty()
            && remote != h
            && !repository.graph_descendant_of(Oid::from_str(&h)?, Oid::from_str(&remote)?)?
        {
            Some(remote.clone())
        } else {
            None
        };
        let source = incoming.as_deref().unwrap_or(&h);
        let source_object = repo::object_at(&repository, source)?;
        let source_hash = repo::key(source_object.as_ref()).to_owned();
        let status = git_backup::get_status(&path)?;
        let mut info = RepositoryInfo {
            is_repo: true,
            remote_url: status.remote_url,
            head: h.clone(),
            remote_head: remote.clone(),
            published_content: local_object.as_ref().map(|o| o.text.clone()),
            incoming_content: incoming
                .as_ref()
                .and_then(|_| source_object.as_ref().map(|o| o.text.clone())),
            matches_active: local_object
                .as_ref()
                .is_some_and(|o| o.hash == active.revision),
            ..Default::default()
        };
        let mut ancestor = local_object
            .as_ref()
            .map(|o| o.text.clone())
            .unwrap_or_default();
        if let Some(remote) = &incoming {
            let base = repository.merge_base(Oid::from_str(&h)?, Oid::from_str(remote)?)?;
            let base_object = repo::object_at(&repository, &base.to_string())?;
            ancestor = base_object
                .as_ref()
                .map(|o| o.text.clone())
                .unwrap_or_default();
            info.conflict = repo::choose(
                base_object.as_ref(),
                local_object.as_ref(),
                source_object.as_ref(),
            )
            .is_err()
                || repo::inspect_old_writes(&path, &repository, base, Oid::from_str(remote)?)
                    .is_err();
            info.can_resume = match repo::resolution_for_merge(
                &path,
                &repository,
                Oid::from_str(&h)?,
                Oid::from_str(remote)?,
            ) {
                Ok(value) => value.is_some(),
                Err(_) => {
                    repo::expire_merge_permit(&path)?;
                    false
                }
            };
        }
        let current_revision = worktree_revision(&path)?;
        for proposal in self.store.pending::<Proposal>("proposals")? {
            if proposal.kind != "target"
                && proposal.repository_data.as_ref().map_or(true, |v| {
                    v.head != h
                        || v.remote_head != remote
                        || v.worktree_revision != current_revision
                })
            {
                self.store.status("proposals", &proposal.id, "stale")?;
            }
        }
        let root = repo::canonical_repo(&path)?;
        let working = files::read(&root.join(repo::PROFILE_PATH))?;
        let metadata = files::read(&root.join(repo::META_PATH))?;
        let canonical = working.text.replace("\r\n", "\n");
        let current_hash = if working.metadata.is_none() && metadata.metadata.is_none() {
            Some("absent".to_owned())
        } else {
            serde_json::from_str::<repo::Manifest>(&metadata.text)
                .ok()
                .filter(|m| m.content_sha256 == digest(canonical.as_bytes()))
                .map(|_| digest(canonical.as_bytes()))
        };
        info.worktree_changed =
            (local_object.is_some() || working.metadata.is_some() || metadata.metadata.is_some())
                && current_hash.as_deref() != Some(repo::key(local_object.as_ref()));
        let state = self.repo_state()?;
        if info.worktree_changed
            && state.reviewed_worktree.as_deref() != Some(&current_revision)
            && self.resumable_export()?.is_none()
        {
            let proposal = Proposal {
                id: digest(
                    format!("worktree:{current_revision}:{}:{h}", active.revision).as_bytes(),
                ),
                kind: "worktree".into(),
                source_id: "repository-state".into(),
                path: path.join(repo::PROFILE_PATH).to_string_lossy().into_owned(),
                agents: Vec::new(),
                source_revision: current_revision.clone(),
                active_revision: active.revision.clone(),
                base_content: local_object
                    .as_ref()
                    .map(|o| o.text.clone())
                    .unwrap_or_default(),
                local_content: None,
                source_content: working.text.clone(),
                proposed_content: validate_body(&working.text)
                    .unwrap_or_else(|_| active.text.clone()),
                error: Some(
                    "PROFILE_REVIEW_REQUIRED: review direct checkout edits before publishing"
                        .into(),
                ),
                repository_data: Some(RepositoryProposalData {
                    head: h.clone(),
                    remote_head: remote.clone(),
                    source_commit: h.clone(),
                    source_hash: digest(working.text.as_bytes()),
                    worktree_revision: current_revision.clone(),
                }),
            };
            self.store
                .record("proposals", &proposal.id, &proposal, "pending")?;
        }
        let adoption = (source_object.is_some()
            || state.last_hash.as_deref().is_some_and(|v| v != "absent"))
            && source_hash != active.revision
            && state.last_hash.as_deref() != Some(&source_hash)
            && state.ignored_hash.as_deref() != Some(&source_hash);
        if (info.conflict || adoption) && !info.can_resume {
            let proposal = Proposal {
                id: digest(
                    format!(
                        "repository:{source}:{}:{h}:{}",
                        active.revision, info.conflict
                    )
                    .as_bytes(),
                ),
                kind: if info.conflict {
                    "repository_conflict"
                } else {
                    "repository"
                }
                .into(),
                source_id: "repository-state".into(),
                path: path.join(repo::PROFILE_PATH).to_string_lossy().into_owned(),
                agents: Vec::new(),
                source_revision: source.to_owned(),
                active_revision: active.revision.clone(),
                base_content: ancestor,
                local_content: local_object.as_ref().map(|o| o.text.clone()),
                source_content: source_object
                    .as_ref()
                    .map(|o| o.text.clone())
                    .unwrap_or_default(),
                proposed_content: source_object
                    .as_ref()
                    .map(|o| o.text.clone())
                    .unwrap_or_default(),
                error: if info.conflict {
                    Some("PROFILE_SYNC_CONFLICT: shared merge requires a separate publication confirmation".into())
                } else {
                    None
                },
                repository_data: Some(RepositoryProposalData {
                    head: h.clone(),
                    remote_head: remote.clone(),
                    source_commit: source.to_owned(),
                    source_hash,
                    worktree_revision: current_revision,
                }),
            };
            self.store
                .record("proposals", &proposal.id, &proposal, "pending")?;
        }
        Ok(info)
    }
    fn make_publication_preview(&mut self, purpose: &str) -> Result<PublicationPreview> {
        if let Some(p) = self.resumable_export()? {
            if p.purpose == purpose {
                return Ok(p);
            }
        }
        let active = self.active()?;
        let info = self.repository_info()?;
        if !info.is_repo || info.remote_url.is_none() {
            bail!("PROFILE_BACKUP_REQUIRED: connect a Skill backup repository first");
        }
        if active.metadata.is_none() && purpose != "remove" {
            bail!("PROFILE_EMPTY: save the main context first");
        }
        if purpose == "merge" {
            if !info.conflict || info.worktree_changed {
                bail!("PROFILE_SYNC_CONFLICT: repository conflict is no longer current or checkout has unreviewed edits");
            }
        } else {
            if info.conflict {
                bail!(
                    "PROFILE_SYNC_CONFLICT: preview and confirm a shared conflict resolution first"
                );
            }
            if self
                .store
                .pending::<Proposal>("proposals")?
                .iter()
                .any(|p| p.kind != "target" && p.active_revision == active.revision)
            {
                bail!("PROFILE_REVIEW_REQUIRED: review repository changes before publication");
            }
        }
        let path = self.repository_path();
        let first = !repo::enabled_repo(&path)?;
        if purpose == "publish" && first && path.join("personal-context").exists() {
            bail!("PROFILE_TARGET_CONFLICT: reserved directory is already occupied");
        }
        if purpose == "remove" && info.published_content.is_none() {
            bail!("PROFILE_EMPTY: no published profile to remove");
        }
        let preview = PublicationPreview {
            id: format!("publish-{}", uuid::Uuid::new_v4()),
            purpose: purpose.into(),
            revision: active.revision,
            head: info.head,
            remote_head: info.remote_head,
            worktree_revision: worktree_revision(&path)?,
            before_files: file_revisions(&path)?,
            transport: repo::transport_fingerprint(&path)?,
            before_text: if purpose == "merge" {
                info.incoming_content.unwrap_or_default()
            } else {
                info.published_content.unwrap_or_default()
            },
            after_text: if purpose == "remove" {
                String::new()
            } else {
                active.text
            },
            remote_url: info.remote_url,
            first_publication: first,
        };
        self.store.conn.execute(
            "INSERT INTO previews(id,payload) VALUES(?1,?2)",
            params![preview.id, serde_json::to_string(&preview)?],
        )?;
        Ok(preview)
    }
    pub fn publication_preview(&mut self) -> Result<PublicationPreview> {
        self.make_publication_preview("publish")
    }
    pub fn merge_publication_preview(&mut self) -> Result<PublicationPreview> {
        self.make_publication_preview("merge")
    }
    pub fn removal_publication_preview(&mut self) -> Result<PublicationPreview> {
        self.make_publication_preview("remove")
    }
    pub fn approve_publication(&mut self, id: &str) -> Result<()> {
        let p: PublicationPreview = self
            .store
            .get("previews", id)?
            .context("PROFILE_PREVIEW: publication preview unavailable")?;
        let path = self.repository_path();
        let repository = Repository::open(&path)?;
        let resuming = self.resumable_export()?.is_some_and(|v| v.id == id);
        if self.active()?.revision != p.revision
            || repo::head(&repository) != p.head
            || repo::remote_head(&repository) != p.remote_head
            || repo::transport_fingerprint(&path)? != p.transport
            || (!resuming && worktree_revision(&path)? != p.worktree_revision)
        {
            bail!("PROFILE_CONFLICT: context, repository or upload destination changed; preview again");
        }
        let used: bool =
            self.store
                .conn
                .query_row("SELECT used!=0 FROM previews WHERE id=?1", [id], |r| {
                    r.get(0)
                })?;
        if used {
            bail!("PROFILE_CONFLICT: publication preview already used");
        }
        match p.purpose.as_str() {
            "merge" => {
                repo::bind_transport(&path)?;
                repo::approve_merge(&path, &p.head, &p.remote_head, &p.revision)?;
            }
            "publish" => {
                self.store.target("pending-publication", &p.id)?;
                repo::approved_export(&self.base, &path, &p.revision)?;
                if git_backup::has_uncommitted_changes(&path)? {
                    git_backup::commit_all_unlocked(&path, "publish reviewed personal context")?;
                }
            }
            "remove" => {
                self.store.target("pending-publication", &p.id)?;
                repo::approved_remove(&path, &p.revision)?;
                if git_backup::has_uncommitted_changes(&path)? {
                    git_backup::commit_all_unlocked(&path, "remove published personal context")?;
                }
            }
            _ => bail!("PROFILE_PREVIEW: unknown publication purpose"),
        }
        self.store
            .conn
            .execute("UPDATE previews SET used=1 WHERE id=?1", [id])?;
        let mut state = self.repo_state()?;
        state.last_hash = Some(if p.purpose == "remove" {
            "absent".into()
        } else {
            digest(p.after_text.as_bytes())
        });
        state.ignored_hash = None;
        state.reviewed_worktree = Some(worktree_revision(&path)?);
        self.save_repo_state(&state)?;
        for proposal in self.store.pending::<Proposal>("proposals")? {
            if proposal.kind != "target" {
                self.store.status("proposals", &proposal.id, "published")?;
            }
        }
        Ok(())
    }
    pub fn review_repository(
        &mut self,
        id: &str,
        action: &str,
        content: Option<&str>,
    ) -> Result<()> {
        let p: Proposal = self
            .store
            .get("proposals", id)?
            .context("PROFILE_PROPOSAL: repository proposal unavailable")?;
        let data = p
            .repository_data
            .as_ref()
            .context("PROFILE_PROPOSAL: not a repository proposal")?;
        let pending: bool = self.store.conn.query_row(
            "SELECT status='pending' FROM proposals WHERE id=?1",
            [id],
            |r| r.get(0),
        )?;
        if !pending {
            bail!("PROFILE_CONFLICT: proposal already reviewed");
        }
        let path = self.repository_path();
        let repository = Repository::open(&path)?;
        if self.active()?.revision != p.active_revision
            || repo::head(&repository) != data.head
            || repo::remote_head(&repository) != data.remote_head
            || worktree_revision(&path)? != data.worktree_revision
        {
            bail!("PROFILE_CONFLICT: repository or main context changed during review");
        }
        let mut state = self.repo_state()?;
        match action {
            "ignore" => {
                if p.kind == "worktree" {
                    state.reviewed_worktree = Some(data.worktree_revision.clone());
                } else if p.kind != "repository_conflict" {
                    state.ignored_hash = Some(data.source_hash.clone());
                }
            }
            "accept" => {
                self.save_from(
                    &p.active_revision,
                    content.unwrap_or(&p.proposed_content),
                    "merge",
                    &p.path,
                )?;
                if p.kind == "worktree" {
                    state.reviewed_worktree = Some(data.worktree_revision.clone());
                } else {
                    state.last_hash = Some(data.source_hash.clone());
                    state.ignored_hash = None;
                }
                // Adoption is local only. A separate destination/content preview grants upload permission.
            }
            _ => bail!("PROFILE_PROPOSAL: unsupported review action"),
        }
        self.save_repo_state(&state)?;
        self.store.status("proposals", id, action)?;
        Ok(())
    }
}
