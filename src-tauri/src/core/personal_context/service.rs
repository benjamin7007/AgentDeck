use super::{
    files::{self, MISSING},
    model::{digest, managed_body, render_target, validate_body},
    store::Store,
};
use anyhow::{bail, Context, Result};
use fs2::FileExt;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    path::PathBuf,
};

#[derive(Clone, Debug)]
pub struct TargetDefinition {
    pub agents: Vec<String>,
    pub root: PathBuf,
    pub relative: String,
}
impl TargetDefinition {
    pub fn new(agent: &str, root: PathBuf, relative: &str) -> Self {
        Self {
            agents: vec![agent.into()],
            root,
            relative: relative.into(),
        }
    }
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.relative)
    }
    pub fn id(&self) -> String {
        let path = self.path();
        let key = if let Some(parent) = path.parent().and_then(|p| dunce::canonicalize(p).ok()) {
            parent.join(path.file_name().unwrap_or_default())
        } else {
            path
        };
        let key = key.to_string_lossy().into_owned();
        #[cfg(windows)]
        let key = key.to_lowercase();
        digest(key.as_bytes())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TargetInfo {
    pub id: String,
    pub agents: Vec<String>,
    pub path: String,
    pub revision: String,
    pub exists: bool,
    pub content: String,
    pub shared_content: Option<String>,
    pub error: Option<String>,
    pub linked: bool,
    pub changed: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proposal {
    pub id: String,
    pub kind: String,
    pub source_id: String,
    pub path: String,
    pub agents: Vec<String>,
    pub source_revision: String,
    pub active_revision: String,
    pub base_content: String,
    #[serde(default)]
    pub local_content: Option<String>,
    pub source_content: String,
    pub proposed_content: String,
    pub error: Option<String>,
    #[serde(default)]
    pub repository_data: Option<super::repository_service::RepositoryProposalData>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub revision: String,
    pub content: String,
    pub targets: Vec<TargetInfo>,
    pub proposals: Vec<Proposal>,
    pub warnings: Vec<String>,
    pub repository: super::repository_service::RepositoryInfo,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TargetEdit {
    pub id: String,
    pub revision: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub replace_external: bool,
}
impl TargetEdit {
    pub fn normal(id: &str, revision: &str) -> Self {
        Self {
            id: id.into(),
            revision: revision.into(),
            content: None,
            replace_external: false,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Preview {
    #[serde(default)]
    pub action: String,
    pub id: String,
    pub active_revision: String,
    pub items: Vec<PreviewItem>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreviewItem {
    pub id: String,
    pub agents: Vec<String>,
    pub path: String,
    pub revision: String,
    pub before_text: String,
    pub after_text: String,
    pub shared_content: String,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ApplyResult {
    pub id: String,
    pub path: String,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub action: String,
    pub before_text: String,
    pub after_text: String,
    pub source: String,
    pub created_at: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TargetBackup {
    pub id: String,
    pub target_id: String,
    pub path: String,
    pub before_text: String,
    pub after_text: String,
    pub status: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct TargetState {
    last_revision: String,
    last_full: String,
    last_shared: String,
    reviewed_revision: Option<String>,
    ignored_revision: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Operation {
    id: String,
    kind: String,
    target_id: String,
    before: String,
    after: String,
    before_revision: String,
    action: String,
    source: String,
    shared: String,
}

pub struct ProfileService {
    pub(crate) base: PathBuf,
    definitions: BTreeMap<String, TargetDefinition>,
    pub(crate) store: Store,
    pub(crate) repository_readable: bool,
    _lock: File,
}
impl Drop for ProfileService {
    fn drop(&mut self) {
        // Release explicitly, as RepoLock does: concurrently spawned Git
        // children can briefly inherit the descriptor before exec closes it.
        let _ = fs2::FileExt::unlock(&self._lock);
    }
}
impl ProfileService {
    pub fn new(base: PathBuf, targets: Vec<TargetDefinition>) -> Result<Self> {
        let state = base.join("personal-context/state");
        files::ensure_directory(&state)?;
        let lock_path = state.join(".lock");
        #[cfg(unix)]
        let lock = {
            use std::os::unix::fs::OpenOptionsExt;
            File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
                .mode(0o600)
                .open(&lock_path)?
        };
        #[cfg(not(unix))]
        let lock = {
            if std::fs::symlink_metadata(&lock_path).is_ok_and(|m| m.file_type().is_symlink()) {
                bail!("PROFILE_UNSAFE_PATH");
            }
            File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&lock_path)?
        };
        lock.try_lock_exclusive()
            .context("PROFILE_BUSY: another context operation is running")?;
        let store = Store::open(&state.join("profile.sqlite3"))?;
        let mut definitions: BTreeMap<String, TargetDefinition> = BTreeMap::new();
        for target in targets {
            let id = target.id();
            if let Some(existing) = definitions.get_mut(&id) {
                for agent in target.agents {
                    if !existing.agents.contains(&agent) {
                        existing.agents.push(agent);
                    }
                }
            } else {
                definitions.insert(id, target);
            }
        }
        let mut service = Self {
            base,
            definitions,
            store,
            _lock: lock,
            repository_readable: true,
        };
        service.recover()?;
        Ok(service)
    }
    pub fn active_path(&self) -> PathBuf {
        self.base.join("personal-context/ACTIVE.md")
    }
    pub fn active(&self) -> Result<files::TextFile> {
        files::read(&self.active_path())
    }
    fn definition(&self, id: &str) -> Result<&TargetDefinition> {
        self.definitions
            .get(id)
            .context("PROFILE_TARGET: unknown or moved target")
    }
    fn target_state(&self, id: &str) -> Result<Option<TargetState>> {
        self.store.get("targets", id)
    }
    pub fn target(&self, id: &str) -> Result<TargetInfo> {
        let def = self.definition(id)?;
        let state = self.target_state(id)?;
        let mut target = TargetInfo {
            id: id.into(),
            agents: def.agents.clone(),
            path: def.path().to_string_lossy().into_owned(),
            revision: "unavailable".into(),
            exists: false,
            content: String::new(),
            shared_content: None,
            error: None,
            linked: state.is_some(),
            changed: false,
        };
        match files::read(&def.path()) {
            Ok(current) => {
                target.exists = current.metadata.is_some();
                target.revision = current.revision;
                target.content = current.text;
                match managed_body(&target.content) {
                    Ok(body) => target.shared_content = body,
                    Err(error) => target.error = Some(error.to_string()),
                };
                target.changed = state.as_ref().is_some_and(|s| {
                    s.last_revision != target.revision
                        || self.active().is_ok_and(|a| s.last_shared != a.text)
                });
            }
            Err(error) => target.error = Some(error.to_string()),
        }
        Ok(target)
    }
    pub fn snapshot(&mut self) -> Result<Snapshot> {
        let active = self.active()?;
        let ids: Vec<_> = self.definitions.keys().cloned().collect();
        let mut targets = Vec::new();
        for id in ids {
            let target = self.target(&id)?;
            if let Some(state) = self.target_state(&id)? {
                if target.revision != "unavailable"
                    && target.revision != state.last_revision
                    && state.reviewed_revision.as_deref() != Some(&target.revision)
                    && state.ignored_revision.as_deref() != Some(&target.revision)
                {
                    let proposal = Proposal {
                        id: digest(
                            format!("target:{id}:{}:{}", target.revision, active.revision)
                                .as_bytes(),
                        ),
                        kind: "target".into(),
                        source_id: id.clone(),
                        path: target.path.clone(),
                        agents: target.agents.clone(),
                        source_revision: target.revision.clone(),
                        active_revision: active.revision.clone(),
                        base_content: state.last_full,
                        local_content: None,
                        source_content: target.content.clone(),
                        proposed_content: if target.shared_content.as_deref()
                            == Some(state.last_shared.as_str())
                        {
                            active.text.clone()
                        } else {
                            target
                                .shared_content
                                .clone()
                                .unwrap_or_else(|| active.text.clone())
                        },
                        error: target.error.clone(),
                        repository_data: None,
                    };
                    self.store
                        .record("proposals", &proposal.id, &proposal, "pending")?;
                }
            }
            targets.push(target);
        }
        let repository = (if self.repository_readable { self.repository_info() } else { Err(anyhow::anyhow!("PROFILE_REPOSITORY_BUSY: local operations remain available; refresh repository status after backup finishes")) }).unwrap_or_else(|error| {
            super::repository_service::RepositoryInfo {
                error: Some(error.to_string()),
                ..Default::default()
            }
        });
        let proposals: Vec<Proposal> = self.store.pending("proposals")?;
        let proposals = proposals
            .into_iter()
            .filter(|p| {
                p.active_revision == active.revision
                    && (p.kind != "target"
                        || targets
                            .iter()
                            .any(|t| t.id == p.source_id && t.revision == p.source_revision))
            })
            .collect();
        Ok(Snapshot {
            revision: active.revision,
            content: active.text,
            targets,
            proposals,
            warnings: {
                let count: i64 = self.store.conn.query_row(
                    "SELECT count(*) FROM operations WHERE status='needs_review'",
                    [],
                    |r| r.get(0),
                )?;
                if count > 0 {
                    vec![format!("PROFILE_RECOVERY_REQUIRED: {count} interrupted operations have newer file changes; inspect the files and local backups before continuing")]
                } else {
                    Vec::new()
                }
            },
            repository,
        })
    }
    pub fn save(&mut self, expected: &str, content: &str, action: &str) -> Result<()> {
        self.save_from(expected, content, action, "local")
    }
    pub(crate) fn save_from(
        &mut self,
        expected: &str,
        content: &str,
        action: &str,
        source: &str,
    ) -> Result<()> {
        let body = validate_body(content)?;
        let before = self.active()?;
        if before.revision != expected {
            bail!("PROFILE_CONFLICT: main context changed; preserve your draft and reload");
        }
        if before.text == body && before.metadata.is_some() && action != "restore" {
            return Ok(());
        }
        let op = Operation {
            id: uuid::Uuid::new_v4().to_string(),
            kind: "active".into(),
            target_id: String::new(),
            before: before.text,
            after: body,
            before_revision: expected.into(),
            action: action.into(),
            source: source.into(),
            shared: String::new(),
        };
        self.store.record("operations", &op.id, &op, "pending")?;
        if let Err(error) = files::replace(&self.active_path(), expected, &op.after) {
            self.store.status("operations", &op.id, "failed")?;
            return Err(error);
        }
        self.finish(&op)?;
        Ok(())
    }
    fn finish(&mut self, op: &Operation) -> Result<()> {
        if op.kind == "active" {
            self.store.conn.execute("INSERT OR IGNORE INTO history(operation_id,action,before_text,after_text,source,created_at) VALUES(?1,?2,?3,?4,?5,?6)",params![op.id,op.action,op.before,op.after,op.source,chrono::Utc::now().timestamp_millis()])?;
            self.store.conn.execute("DELETE FROM history WHERE id NOT IN(SELECT id FROM history ORDER BY id DESC LIMIT 100)",[])?;
        } else if op.kind == "detach" {
            self.detach_state(&op.target_id)?;
        } else if op.kind == "target" {
            let state = TargetState {
                last_revision: digest(op.after.as_bytes()),
                last_full: op.after.clone(),
                last_shared: op.shared.clone(),
                ..Default::default()
            };
            self.store.target(&op.target_id, &state)?;
        }
        self.store.status("operations", &op.id, "done")
    }
    fn recover(&mut self) -> Result<()> {
        for op in self.store.pending::<Operation>("operations")? {
            let path = if op.kind == "active" {
                Some(self.active_path())
            } else {
                self.definitions.get(&op.target_id).map(|d| d.path())
            };
            match path.and_then(|p| files::read(&p).ok()) {
                Some(current) if current.revision == digest(op.after.as_bytes()) => {
                    self.finish(&op)?
                }
                Some(current) if current.revision == op.before_revision => {
                    self.store.status("operations", &op.id, "cancelled")?
                }
                _ => self.store.status("operations", &op.id, "needs_review")?,
            }
        }
        Ok(())
    }
    pub fn review(&mut self, id: &str, action: &str, content: Option<&str>) -> Result<()> {
        let proposal: Proposal = self
            .store
            .get("proposals", id)?
            .context("PROFILE_PROPOSAL: unavailable proposal")?;
        let pending: bool = self.store.conn.query_row(
            "SELECT status='pending' FROM proposals WHERE id=?1",
            [id],
            |r| r.get(0),
        )?;
        if !pending {
            bail!("PROFILE_CONFLICT: proposal already reviewed");
        }
        if proposal.kind != "target" {
            bail!("PROFILE_PROPOSAL: use repository review for this proposal");
        }
        let active = self.active()?;
        let target = self.target(&proposal.source_id)?;
        if active.revision != proposal.active_revision
            || target.revision != proposal.source_revision
        {
            bail!("PROFILE_CONFLICT: source or main context changed; inspect again");
        }
        let mut state = self
            .target_state(&proposal.source_id)?
            .context("PROFILE_TARGET: no distribution baseline")?;
        match action {
            "ignore" => state.ignored_revision = Some(target.revision),
            "accept" => {
                let body = content.unwrap_or(&proposal.proposed_content);
                self.save_from(&active.revision, body, "merge", &proposal.path)?;
                state.reviewed_revision = Some(target.revision);
                state.ignored_revision = None;
            }
            _ => bail!("PROFILE_PROPOSAL: unknown review action"),
        }
        self.store.target(&proposal.source_id, &state)?;
        self.store.status("proposals", id, action)?;
        Ok(())
    }
    pub fn review_any(&mut self, id: &str, action: &str, content: Option<&str>) -> Result<()> {
        let proposal: Proposal = self
            .store
            .get("proposals", id)?
            .context("PROFILE_PROPOSAL: unavailable proposal")?;
        if proposal.kind == "target" {
            self.review(id, action, content)
        } else {
            self.review_repository(id, action, content)
        }
    }
    pub fn preview(&mut self, edits: Vec<TargetEdit>) -> Result<Preview> {
        let active = self.active()?;
        if active.metadata.is_none() {
            bail!("PROFILE_EMPTY: save the main context first");
        }
        let mut items = Vec::new();
        let mut seen = BTreeSet::new();
        for edit in edits {
            if !seen.insert(edit.id.clone()) {
                continue;
            }
            let target = self.target(&edit.id)?;
            let state = self.target_state(&edit.id)?;
            let rendered = (|| -> Result<String> {
                if target.revision != edit.revision {
                    bail!("PROFILE_CONFLICT: target changed; inspect again");
                }
                if target.revision == "unavailable" {
                    bail!("PROFILE_UNSAFE_PATH: target cannot be read");
                }
                let external = state.is_some_and(|s| {
                    s.last_revision != target.revision
                        && s.reviewed_revision.as_deref() != Some(&target.revision)
                });
                if external && !edit.replace_external {
                    bail!("PROFILE_REVIEW_REQUIRED: review target changes before replacement");
                }
                let rendered = match edit.content {
                    Some(ref content) => super::model::reconcile_editor(
                        &render_target(&target.content, &active.text)
                            .unwrap_or_else(|_| target.content.clone()),
                        content,
                    )?,
                    None => {
                        if target.exists
                            && self.target_state(&edit.id)?.is_some()
                            && managed_body(&target.content)?.is_none()
                        {
                            bail!("PROFILE_MARKERS: managed block was removed; explicitly repair the complete preview");
                        }
                        render_target(&target.content, &active.text)?
                    }
                };
                if managed_body(&rendered)?.as_deref() != Some(active.text.as_str()) {
                    bail!("PROFILE_MARKERS: preview must contain exactly the current main context");
                }
                Ok(rendered)
            })();
            let (after, error) = match rendered {
                Ok(after) => (after, None),
                Err(e) => (target.content.clone(), Some(e.to_string())),
            };
            items.push(PreviewItem {
                id: target.id,
                agents: target.agents,
                path: target.path,
                revision: target.revision,
                before_text: target.content,
                after_text: after,
                shared_content: active.text.clone(),
                error,
            });
        }
        if items.is_empty() {
            bail!("PROFILE_TARGET: select at least one target");
        }
        let preview = Preview {
            action: "distribute".into(),
            id: uuid::Uuid::new_v4().to_string(),
            active_revision: active.revision,
            items,
        };
        self.store.conn.execute(
            "INSERT INTO previews(id,payload) VALUES(?1,?2)",
            params![preview.id, serde_json::to_string(&preview)?],
        )?;
        Ok(preview)
    }
    pub fn apply(&mut self, id: &str) -> Result<Vec<ApplyResult>> {
        let preview: Preview = self
            .store
            .get("previews", id)?
            .context("PROFILE_PREVIEW: preview unavailable")?;
        if self.active()?.revision != preview.active_revision {
            bail!("PROFILE_CONFLICT: main context changed; create a new preview");
        }
        if self
            .store
            .conn
            .execute("UPDATE previews SET used=1 WHERE id=?1 AND used=0", [id])?
            != 1
        {
            bail!("PROFILE_CONFLICT: preview already applied");
        }
        let mut results = Vec::new();
        for item in &preview.items {
            let result = (|| -> Result<()> {
                if let Some(error) = &item.error {
                    bail!("{error}");
                }
                let path = self.definition(&item.id)?.path();
                let before = files::read(&path)?;
                if before.revision != item.revision {
                    bail!("PROFILE_CONFLICT: target changed after preview");
                }
                let op = Operation {
                    id: uuid::Uuid::new_v4().to_string(),
                    kind: if preview.action == "detach" {
                        "detach"
                    } else {
                        "target"
                    }
                    .into(),
                    target_id: item.id.clone(),
                    before: before.text,
                    after: item.after_text.clone(),
                    before_revision: item.revision.clone(),
                    action: "distribute".into(),
                    source: item.path.clone(),
                    shared: item.shared_content.clone(),
                };
                self.store.record("operations", &op.id, &op, "pending")?;
                // Operation metadata stays in SQLite; keep the original raw text
                // separately so JSON escaping/duplicated fields cannot exceed the
                // agent-file size limit for an otherwise valid context.
                let backup = self
                    .base
                    .join("personal-context/backups")
                    .join(format!("{}.md", op.id));
                files::replace(&backup, MISSING, &op.before)?;
                files::replace(&path, &item.revision, &item.after_text)?;
                if files::read(&path)?.revision != digest(item.after_text.as_bytes()) {
                    bail!("PROFILE_CONFLICT: target changed after writing");
                }
                self.finish(&op)
            })();
            results.push(ApplyResult {
                id: item.id.clone(),
                path: item.path.clone(),
                error: result.err().map(|e| e.to_string()),
            });
        }
        Ok(results)
    }
    fn detach_state(&mut self, id: &str) -> Result<()> {
        let pending = self.store.pending::<Proposal>("proposals")?;
        let tx = self.store.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM targets WHERE id=?1", [id])?;
        for p in pending {
            if p.kind == "target" && p.source_id == id {
                tx.execute("UPDATE proposals SET status='detached' WHERE id=?1", [p.id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn detach_target(&mut self, id: &str, expected: &str) -> Result<()> {
        if self.target(id)?.revision != expected {
            bail!("PROFILE_CONFLICT: target changed before detaching");
        }
        self.detach_state(id)
    }
    pub fn preview_unlink(&mut self, id: &str) -> Result<Preview> {
        let target = self.target(id)?;
        if target.revision == "unavailable" {
            bail!("PROFILE_UNSAFE_PATH");
        }
        let after = super::model::remove_managed(&target.content)?;
        let preview = Preview {
            action: "detach".into(),
            id: uuid::Uuid::new_v4().to_string(),
            active_revision: self.active()?.revision,
            items: vec![PreviewItem {
                id: target.id,
                agents: target.agents,
                path: target.path,
                revision: target.revision,
                before_text: target.content,
                after_text: after,
                shared_content: String::new(),
                error: None,
            }],
        };
        self.store.conn.execute(
            "INSERT INTO previews(id,payload) VALUES(?1,?2)",
            params![preview.id, serde_json::to_string(&preview)?],
        )?;
        Ok(preview)
    }
    pub fn target_backups(&self) -> Result<Vec<TargetBackup>> {
        let mut stmt = self
            .store
            .conn
            .prepare("SELECT payload,status FROM operations ORDER BY rowid DESC LIMIT 200")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut result = Vec::new();
        for (raw, status) in rows {
            let op: Operation = serde_json::from_str(&raw)?;
            if op.kind == "target" || op.kind == "detach" {
                result.push(TargetBackup {
                    id: op.id,
                    target_id: op.target_id,
                    path: op.source,
                    before_text: op.before,
                    after_text: op.after,
                    status,
                });
            }
        }
        Ok(result)
    }
    pub fn preview_target_restore(&mut self, id: &str) -> Result<Preview> {
        let op: Operation = self
            .store
            .get("operations", id)?
            .context("PROFILE_BACKUP: target backup unavailable")?;
        if op.kind != "target" {
            bail!("PROFILE_BACKUP: not a target backup");
        }
        let target = self.target(&op.target_id)?;
        if target.revision == "unavailable" {
            bail!("PROFILE_UNSAFE_PATH: target cannot be read");
        }
        let preview = Preview {
            action: "distribute".into(),
            id: uuid::Uuid::new_v4().to_string(),
            active_revision: self.active()?.revision,
            items: vec![PreviewItem {
                id: target.id,
                agents: target.agents,
                path: target.path,
                revision: target.revision,
                before_text: target.content,
                after_text: op.before.clone(),
                shared_content: managed_body(&op.before)?.unwrap_or_default(),
                error: None,
            }],
        };
        self.store.conn.execute(
            "INSERT INTO previews(id,payload) VALUES(?1,?2)",
            params![preview.id, serde_json::to_string(&preview)?],
        )?;
        Ok(preview)
    }
    pub fn history(&self) -> Result<Vec<HistoryEntry>> {
        let mut stmt=self.store.conn.prepare("SELECT id,action,before_text,after_text,source,created_at FROM history ORDER BY id DESC LIMIT 100")?;
        let result = stmt
            .query_map([], |r| {
                Ok(HistoryEntry {
                    id: r.get(0)?,
                    action: r.get(1)?,
                    before_text: r.get(2)?,
                    after_text: r.get(3)?,
                    source: r.get(4)?,
                    created_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(result)
    }
    pub fn restore(&mut self, id: i64, expected: &str) -> Result<()> {
        let content: Option<String> = self
            .store
            .conn
            .query_row("SELECT after_text FROM history WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        self.save_from(
            expected,
            &content.context("PROFILE_HISTORY: entry unavailable")?,
            "restore",
            &format!("history:{id}"),
        )
    }
}
