use crate::core::{
    central_repo, git_backup,
    personal_context::{
        repository_service::PublicationPreview,
        service::{
            ApplyResult, HistoryEntry, Preview, ProfileService, Snapshot, TargetBackup, TargetEdit,
        },
        targets,
    },
    skill_store::SkillStore,
    sync_metadata,
};
use std::sync::Arc;
use tauri::State;

fn local_blocking<T>(
    store: &SkillStore,
    op: impl FnOnce(&mut ProfileService) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let repository_lock =
        crate::core::repo_lock::RepoLock::acquire("personal context inspection").ok();
    let mut service = ProfileService::new(central_repo::base_dir(), targets::discover(store))?;
    service.repository_readable = repository_lock.is_some();
    op(&mut service)
}
async fn run_locked<T: Send + 'static>(
    store: Arc<SkillStore>,
    op: impl FnOnce(&mut ProfileService) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        git_backup::with_repo_lock("personal context repository", || {
            let mut s = ProfileService::new(central_repo::base_dir(), targets::discover(&store))?;
            op(&mut s)
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

async fn run<T: Send + 'static>(
    store: Arc<SkillStore>,
    op: impl FnOnce(&mut ProfileService) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || local_blocking(&store, op))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn personal_context_snapshot(
    store: State<'_, Arc<SkillStore>>,
) -> Result<Snapshot, String> {
    run(store.inner().clone(), |s| s.snapshot()).await
}
#[tauri::command]
pub async fn personal_context_save(
    store: State<'_, Arc<SkillStore>>,
    expected_revision: String,
    content: String,
) -> Result<Snapshot, String> {
    run(store.inner().clone(), move |s| {
        s.save(&expected_revision, &content, "edit")?;
        s.snapshot()
    })
    .await
}
#[tauri::command]
pub async fn personal_context_review(
    store: State<'_, Arc<SkillStore>>,
    proposal_id: String,
    action: String,
    content: Option<String>,
) -> Result<Snapshot, String> {
    run(store.inner().clone(), move |s| {
        s.review(&proposal_id, &action, content.as_deref())?;
        s.snapshot()
    })
    .await
}

#[tauri::command]
pub async fn personal_context_publication_preview(
    store: State<'_, Arc<SkillStore>>,
) -> Result<PublicationPreview, String> {
    run_locked(store.inner().clone(), |s| s.publication_preview()).await
}

#[tauri::command]
pub async fn personal_context_publish(
    store: State<'_, Arc<SkillStore>>,
    preview_id: String,
) -> Result<Snapshot, String> {
    let owned = store.inner().clone();
    run_locked(store.inner().clone(), move |s| {
        super::git_backup::apply_device_identity(&owned, &s.repository_path());
        sync_metadata::write_all_from_db_unlocked(&owned)?;
        s.approve_publication(&preview_id)?;
        s.snapshot()
    })
    .await
}
#[tauri::command]
pub async fn personal_context_preview(
    store: State<'_, Arc<SkillStore>>,
    edits: Vec<TargetEdit>,
) -> Result<Preview, String> {
    run(store.inner().clone(), move |s| s.preview(edits)).await
}
#[tauri::command]
pub async fn personal_context_apply(
    store: State<'_, Arc<SkillStore>>,
    preview_id: String,
) -> Result<Vec<ApplyResult>, String> {
    run(store.inner().clone(), move |s| s.apply(&preview_id)).await
}
#[tauri::command]
pub async fn personal_context_history(
    store: State<'_, Arc<SkillStore>>,
) -> Result<Vec<HistoryEntry>, String> {
    run(store.inner().clone(), |s| s.history()).await
}
#[tauri::command]
pub async fn personal_context_restore(
    store: State<'_, Arc<SkillStore>>,
    entry_id: i64,
    expected_revision: String,
) -> Result<Snapshot, String> {
    run(store.inner().clone(), move |s| {
        s.restore(entry_id, &expected_revision)?;
        s.snapshot()
    })
    .await
}

#[tauri::command]
pub async fn personal_context_target_backups(
    store: State<'_, Arc<SkillStore>>,
) -> Result<Vec<TargetBackup>, String> {
    run(store.inner().clone(), |s| s.target_backups()).await
}
#[tauri::command]
pub async fn personal_context_target_restore_preview(
    store: State<'_, Arc<SkillStore>>,
    backup_id: String,
) -> Result<Preview, String> {
    run(store.inner().clone(), move |s| {
        s.preview_target_restore(&backup_id)
    })
    .await
}

#[cfg(test)]
#[test]
fn review_local_save_is_available_during_a_network_repository_lock() {
    let _global = central_repo::test_base_dir_lock();
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    central_repo::set_test_base_dir_override(Some(base.clone()));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            central_repo::set_test_base_dir_override(None);
        }
    }
    let _reset = Reset;
    let store = SkillStore::new(&base.join("db.sqlite")).unwrap();
    let _network =
        crate::core::repo_lock::RepoLock::acquire("test long network operation").unwrap();
    let result = local_blocking(&store, |s| {
        let revision = s.active()?.revision;
        s.save(&revision, "local despite network", "edit")?;
        Ok(s.active()?.text)
    });
    assert_eq!(result.unwrap(), "local despite network");
}

#[tauri::command]
pub async fn personal_context_repository_review(
    store: State<'_, Arc<SkillStore>>,
    proposal_id: String,
    action: String,
    content: Option<String>,
) -> Result<Snapshot, String> {
    run_locked(store.inner().clone(), move |s| {
        s.review_repository(&proposal_id, &action, content.as_deref())?;
        s.snapshot()
    })
    .await
}
#[tauri::command]
pub async fn personal_context_merge_preview(
    store: State<'_, Arc<SkillStore>>,
) -> Result<PublicationPreview, String> {
    run_locked(store.inner().clone(), |s| s.merge_publication_preview()).await
}
#[tauri::command]
pub async fn personal_context_removal_preview(
    store: State<'_, Arc<SkillStore>>,
) -> Result<PublicationPreview, String> {
    run_locked(store.inner().clone(), |s| s.removal_publication_preview()).await
}
#[tauri::command]
pub async fn personal_context_detach(
    store: State<'_, Arc<SkillStore>>,
    target_id: String,
    expected_revision: String,
) -> Result<Snapshot, String> {
    run(store.inner().clone(), move |s| {
        s.detach_target(&target_id, &expected_revision)?;
        s.snapshot()
    })
    .await
}
#[tauri::command]
pub async fn personal_context_unlink_preview(
    store: State<'_, Arc<SkillStore>>,
    target_id: String,
) -> Result<Preview, String> {
    run(store.inner().clone(), move |s| s.preview_unlink(&target_id)).await
}
