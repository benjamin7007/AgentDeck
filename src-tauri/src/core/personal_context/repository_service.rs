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
pub struct PublicationPreview {
    pub id: String,
    pub revision: String,
    pub head: String,
    pub remote_head: String,
    pub worktree_revision: String,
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

pub(super) fn worktree_revision(path: &std::path::Path) -> Result<String> {
    let path = repo::canonical_repo(path)?;
    let mut revisions = String::new();
    for relative in [
        repo::PROFILE_PATH,
        repo::META_PATH,
        merge::protocol::PROTOCOL_FILE_REL,
    ] {
        revisions.push_str(&files::read(&path.join(relative))?.revision);
        revisions.push(':');
    }
    Ok(digest(revisions.as_bytes()))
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
        if let Some(remote) = &incoming {
            let base = repository.merge_base(Oid::from_str(&h)?, Oid::from_str(remote)?)?;
            let base_object = repo::object_at(&repository, &base.to_string())?;
            info.conflict = repo::choose(
                base_object.as_ref(),
                local_object.as_ref(),
                source_object.as_ref(),
            )
            .is_err();
            info.can_resume = repo::resolution_for_merge(
                &path,
                &repository,
                Oid::from_str(&h)?,
                Oid::from_str(remote)?,
            )?
            .is_some();
        }
        let current_revision = worktree_revision(&path)?;
        for proposal in self.store.pending::<Proposal>("proposals")? {
            if proposal.kind != "target"
                && proposal.repository_data.as_ref().map_or(true, |data| {
                    data.head != h
                        || data.remote_head != remote
                        || data.worktree_revision != current_revision
                })
            {
                self.store.status("proposals", &proposal.id, "stale")?;
            }
        }
        let working = files::read(&repo::canonical_repo(&path)?.join(repo::PROFILE_PATH))?;
        let metadata = files::read(&repo::canonical_repo(&path)?.join(repo::META_PATH))?;
        let current_hash = if working.metadata.is_none() && metadata.metadata.is_none() {
            Some("absent".to_owned())
        } else {
            serde_json::from_str::<repo::Manifest>(&metadata.text)
                .ok()
                .filter(|m| m.content_sha256 == digest(working.text.as_bytes()))
                .map(|_| digest(working.text.as_bytes()))
        };
        info.worktree_changed = (local_object.is_some() || metadata.metadata.is_some())
            && current_hash.as_deref() != Some(repo::key(local_object.as_ref()));
        let state = self.repo_state()?;
        if info.worktree_changed && state.reviewed_worktree.as_deref() != Some(&current_revision) {
            let data = RepositoryProposalData {
                head: h.clone(),
                remote_head: remote.clone(),
                source_commit: h.clone(),
                source_hash: digest(working.text.as_bytes()),
                worktree_revision: current_revision.clone(),
            };
            let proposal=Proposal{id:digest(format!("worktree:{current_revision}:{}:{h}",active.revision).as_bytes()),kind:"worktree".into(),source_id:"repository-state".into(),path:path.join(repo::PROFILE_PATH).to_string_lossy().into_owned(),agents:Vec::new(),source_revision:current_revision,active_revision:active.revision.clone(),base_content:local_object.as_ref().map(|o|o.text.clone()).unwrap_or_default(),source_content:working.text.clone(),proposed_content:validate_body(&working.text).unwrap_or_else(|_|active.text.clone()),error:Some("PROFILE_REVIEW_REQUIRED: direct checkout edits are not backed up until explicitly reviewed and published".into()),repository_data:Some(data)};
            self.store
                .record("proposals", &proposal.id, &proposal, "pending")?;
        }
        if (source_object.is_some() || state.last_hash.as_deref().is_some_and(|v| v != "absent"))
            && source_hash != active.revision
            && state.last_hash.as_deref() != Some(&source_hash)
            && state.ignored_hash.as_deref() != Some(&source_hash)
            && !info.can_resume
        {
            let proposal = Proposal {
                id: digest(format!("repository:{source}:{}:{h}", active.revision).as_bytes()),
                kind: "repository".into(),
                source_id: "repository-state".into(),
                path: path.join(repo::PROFILE_PATH).to_string_lossy().into_owned(),
                agents: Vec::new(),
                source_revision: source.to_owned(),
                active_revision: active.revision.clone(),
                base_content: local_object
                    .as_ref()
                    .map(|o| o.text.clone())
                    .unwrap_or_default(),
                source_content: source_object
                    .as_ref()
                    .map(|o| o.text.clone())
                    .unwrap_or_default(),
                proposed_content: source_object
                    .as_ref()
                    .map(|o| o.text.clone())
                    .unwrap_or_default(),
                error: if info.conflict {
                    Some("PROFILE_SYNC_CONFLICT: review a final version before shared backup can continue".into())
                } else {
                    None
                },
                repository_data: Some(RepositoryProposalData {
                    head: h.clone(),
                    remote_head: remote.clone(),
                    source_commit: source.to_owned(),
                    source_hash,
                    worktree_revision: worktree_revision(&path)?,
                }),
            };
            self.store
                .record("proposals", &proposal.id, &proposal, "pending")?;
        }
        Ok(info)
    }
    pub fn publication_preview(&mut self) -> Result<PublicationPreview> {
        let active = self.active()?;
        if active.metadata.is_none() {
            bail!("PROFILE_EMPTY: save the main context first");
        }
        let info = self.repository_info()?;
        if !info.is_repo || info.remote_url.is_none() {
            bail!("PROFILE_BACKUP_REQUIRED: connect a Skill backup repository first");
        }
        if self
            .store
            .pending::<Proposal>("proposals")?
            .iter()
            .any(|p| p.kind != "target" && p.active_revision == active.revision)
        {
            bail!("PROFILE_REVIEW_REQUIRED: review repository changes before publication");
        }
        if info.conflict {
            bail!(
                "PROFILE_SYNC_CONFLICT: review the repository conflict and continue backup first"
            );
        }
        let path = self.repository_path();
        let current = files::read(&repo::canonical_repo(&path)?.join(repo::PROFILE_PATH))?;
        if info.published_content.is_none()
            && !repo::enabled_repo(&path)?
            && path.join("personal-context").exists()
        {
            bail!("PROFILE_TARGET_CONFLICT: reserved directory is already occupied");
        }
        let preview = PublicationPreview {
            id: format!("publish-{}", uuid::Uuid::new_v4()),
            revision: active.revision,
            head: info.head,
            remote_head: info.remote_head,
            worktree_revision: worktree_revision(&path)?,
            before_text: current.text,
            after_text: active.text,
            remote_url: info.remote_url,
            first_publication: !repo::enabled_repo(&path)?,
        };
        self.store.conn.execute(
            "INSERT INTO previews(id,payload) VALUES(?1,?2)",
            params![preview.id, serde_json::to_string(&preview)?],
        )?;
        Ok(preview)
    }
    pub fn approve_publication(&mut self, id: &str) -> Result<()> {
        let preview: PublicationPreview = self
            .store
            .get("previews", id)?
            .context("PROFILE_PREVIEW: publication preview unavailable")?;
        let path = self.repository_path();
        let repository = Repository::open(&path)?;
        if self.active()?.revision != preview.revision
            || repo::head(&repository) != preview.head
            || repo::remote_head(&repository) != preview.remote_head
            || worktree_revision(&path)? != preview.worktree_revision
        {
            bail!(
                "PROFILE_CONFLICT: main context or repository changed; preview publication again"
            );
        }
        if self
            .store
            .conn
            .execute("UPDATE previews SET used=1 WHERE id=?1 AND used=0", [id])?
            != 1
        {
            bail!("PROFILE_CONFLICT: publication preview already used");
        }
        repo::approved_export(&self.base, &path, &preview.revision)?;
        git_backup::commit_all_unlocked(&path, "publish reviewed personal context")?;
        let mut state = self.repo_state()?;
        state.last_hash = Some(digest(preview.after_text.as_bytes()));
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
        let proposal: Proposal = self
            .store
            .get("proposals", id)?
            .context("PROFILE_PROPOSAL: repository proposal unavailable")?;
        let data = proposal
            .repository_data
            .as_ref()
            .context("PROFILE_PROPOSAL: not a repository proposal")?;
        let pending: bool = self.store.conn.query_row(
            "SELECT status='pending' FROM proposals WHERE id=?1",
            [id],
            |r| r.get(0),
        )?;
        if !pending {
            bail!("PROFILE_CONFLICT: proposal was already reviewed");
        }
        let path = self.repository_path();
        let repository = Repository::open(&path)?;
        if self.active()?.revision != proposal.active_revision
            || repo::head(&repository) != data.head
            || repo::remote_head(&repository) != data.remote_head
            || worktree_revision(&path)? != data.worktree_revision
        {
            bail!("PROFILE_CONFLICT: repository or main context changed during review");
        }
        let mut state = self.repo_state()?;
        match action {
            "ignore" => {
                if proposal.kind == "worktree" {
                    state.reviewed_worktree = Some(data.worktree_revision.clone());
                } else {
                    state.ignored_hash = Some(data.source_hash.clone());
                }
            }
            "accept" => {
                self.save_from(
                    &proposal.active_revision,
                    content.unwrap_or(&proposal.proposed_content),
                    "merge",
                    &proposal.path,
                )?;
                if proposal.kind == "worktree" {
                    state.reviewed_worktree = Some(data.worktree_revision.clone());
                } else {
                    state.last_hash = Some(data.source_hash.clone());
                    state.ignored_hash = None;
                    if !data.remote_head.is_empty()
                        && data.source_commit == data.remote_head
                        && data.head != data.remote_head
                    {
                        repo::approve_merge(
                            &path,
                            &data.head,
                            &data.remote_head,
                            &self.active()?.revision,
                        )?;
                    }
                }
            }
            _ => bail!("PROFILE_PROPOSAL: unsupported review action"),
        }
        self.save_repo_state(&state)?;
        self.store.status("proposals", id, action)?;
        Ok(())
    }
}
