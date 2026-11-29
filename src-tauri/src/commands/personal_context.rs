use crate::core::{
    central_repo,
    personal_context::{
        service::{ApplyResult, HistoryEntry, Preview, ProfileService, Snapshot, TargetEdit},
        targets,
    },
    skill_store::SkillStore,
};
use std::sync::Arc;
use tauri::State;

async fn run<T: Send + 'static>(
    store: Arc<SkillStore>,
    op: impl FnOnce(&mut ProfileService) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut service = ProfileService::new(central_repo::base_dir(), targets::discover(&store))?;
        op(&mut service)
    })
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
