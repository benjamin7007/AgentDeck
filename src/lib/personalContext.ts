import { invoke, isTauri } from "@tauri-apps/api/core";

export interface ContextTarget {
  id: string; agents: string[]; path: string; revision: string; exists: boolean;
  content: string; shared_content: string | null; error: string | null; linked: boolean; changed: boolean;
}
export interface ContextProposal {
  id: string; kind: string; source_id: string; path: string; agents: string[];
  source_revision: string; active_revision: string; base_content: string;
  local_content?: string | null; source_content: string; proposed_content: string; error: string | null;
}
export interface ContextRepository {
  is_repo: boolean; remote_url: string | null; head: string; remote_head: string;
  published_content: string | null; incoming_content: string | null; matches_active: boolean;
  conflict: boolean; can_resume: boolean; worktree_changed: boolean; error: string | null;
}
export interface ContextSnapshot {
  revision: string; content: string; targets: ContextTarget[]; proposals: ContextProposal[];
  warnings: string[]; repository: ContextRepository;
}
export interface ContextEdit { id: string; revision: string; content?: string; replace_external: boolean }
export interface ContextPreviewItem { id: string; agents: string[]; path: string; revision: string; before_text: string; after_text: string; shared_content: string; error: string | null }
export interface ContextPreview { action?: string; id: string; active_revision: string; items: ContextPreviewItem[] }
export interface ContextResult { id: string; path: string; error: string | null }
export interface TargetBackup { id: string; target_id: string; path: string; before_text: string; after_text: string; status: string }
export interface ContextHistory { id: number; action: string; source: string; before_text: string; after_text: string; created_at: number }
export interface PublicationPreview { purpose: "publish" | "merge" | "remove"; id: string; revision: string; head: string; remote_head: string; worktree_revision: string; before_text: string; after_text: string; remote_url: string | null; first_publication: boolean }
export const emptyContext: ContextSnapshot = {
  revision: "missing", content: "", targets: [], proposals: [], warnings: [],
  repository: { is_repo: false, remote_url: null, head: "", remote_head: "", published_content: null, incoming_content: null, matches_active: false, conflict: false, can_resume: false, worktree_changed: false, error: null },
};
function native<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) return Promise.reject(new Error("Desktop app required"));
  return invoke<T>(command, args);
}
export const personalContextApi = {
  snapshot: () => isTauri() ? native<ContextSnapshot>("personal_context_snapshot") : Promise.resolve(emptyContext),
  save: (expectedRevision: string, content: string) => native<ContextSnapshot>("personal_context_save", { expectedRevision, content }),
  review: (proposalId: string, action: "accept" | "ignore", content?: string) => native<ContextSnapshot>("personal_context_review", { proposalId, action, content: content ?? null }),
  reviewRepository: (proposalId: string, action: "accept" | "ignore", content?: string) => native<ContextSnapshot>("personal_context_repository_review", { proposalId, action, content: content ?? null }),
  mergePublicationPreview: () => native<PublicationPreview>("personal_context_merge_preview"),
  removalPublicationPreview: () => native<PublicationPreview>("personal_context_removal_preview"),
  detach: (targetId: string, expectedRevision: string) => native<ContextSnapshot>("personal_context_detach", { targetId, expectedRevision }),
  unlinkPreview: (targetId: string) => native<ContextPreview>("personal_context_unlink_preview", { targetId }),
  preview: (edits: ContextEdit[]) => native<ContextPreview>("personal_context_preview", { edits }),
  apply: (previewId: string) => native<ContextResult[]>("personal_context_apply", { previewId }),
  history: () => native<ContextHistory[]>("personal_context_history"),
  targetBackups: () => native<TargetBackup[]>("personal_context_target_backups"),
  targetRestorePreview: (backupId: string) => native<ContextPreview>("personal_context_target_restore_preview", { backupId }),
  restore: (entryId: number, expectedRevision: string) => native<ContextSnapshot>("personal_context_restore", { entryId, expectedRevision }),
  publicationPreview: () => native<PublicationPreview>("personal_context_publication_preview"),
  publish: (previewId: string) => native<ContextSnapshot>("personal_context_publish", { previewId }),
};
// In-memory only: route changes and focus refresh keep a draft; no personal text goes to browser storage.
export const contextDraft: { content?: string; revision?: string } = {};
