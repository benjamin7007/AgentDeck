# Personal Context Sync Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Deliver global personal context editing, reviewed bidirectional agent-file synchronization, and reviewed publication in the existing Skill backup repository.

**Architecture:** Keep local ACTIVE.md, proposals, target baselines and recovery records outside the Git worktree. Export only an explicitly approved PROFILE.md/manifest object into the Skill repository; teach every application merge/commit entry about this object and prevent time-based selection on conflicts. Native React/Tauri screens expose save, inspect, review, preview, distribute, history and publish.

**Tech Stack:** Existing React/TypeScript/Tauri/Rust/rusqlite/git2, no new dependencies.

**Spec:** ../specs/2026-11-29-personal-context-sync-design.md

## Global Constraints

- Agent edits always require human confirmation; no LLM merging or auto-memory collection.
- First adapters: Codex, Claude Code, Gemini CLI, Antigravity. Physical shared paths are one target.
- UTF-8 text, 256 KiB maximum, canonical LF, original target newline style and exclusive content preserved.
- Protect stale revisions, malformed markers, links, missing files, partial batch failures and restart recovery.
- Common Skill backup remote, branch and RepoLock; local ACTIVE.md/state/backups never enter Git.
- Protocol v3 only when profile feature enabled; no false promise that already-installed v2 clients reject v3.
- English and Chinese UI strings, existing theme tokens. Tests operate on temp fixtures, never real profiles/remotes.

## Review Focus

- Shared Gemini/Antigravity target must not be duplicated or falsely attributed; task 2 tests canonical grouping.
- CRLF/BOM and no final newline preserve unmanaged bytes; task 1 tests exact prefix/suffix and managed-block round trip.
- Symlink/hardlink and parent swaps cannot become arbitrary writes; task 2 tests link and stale-file rejection.
- Incoming profile changes during fast-forward/restore never replace ACTIVE.md; task 3 tests local/remote separation and capability guards.
- Direct worktree profile edits must not ride automatic git add -A/push; task 3 tests app commit, resolution and legacy merge entry guards.

## Files and task interfaces

New Rust feature modules: `core/personal_context/{mod,model,files,store,targets,repository,tests}.rs`; commands: `commands/personal_context.rs`. Repository integration: `core/merge/{snapshot,decision,apply,protocol,validate,mod}.rs`, `core/git_backup.rs`, `core/auto_backup.rs`, `core/sync_metadata.rs` and relevant path validation. Existing commands and CLI use shared guards, not parallel Git implementations.

New frontend: `lib/personalContext.ts`, `views/PersonalContext.tsx`, focused feature components as needed, adjacent tests. Route/sidebar in App.tsx and Sidebar.tsx; strings in en.json/zh.json.

### Task 1: Managed text and revision model

**Files:** create model.rs/files.rs and module registration, unit tests beside implementation.
**Interfaces:** `digest(&[u8])->String`; `managed_body(&str)->Result<Option<String>>`; `render_target(original:&str, body:&str)->Result<String>`; serialized snapshot/target/proposal/preview/history DTOs shared by subsequent tasks.
- [x] Write tests for preserving CRLF, exclusive text, missing/duplicate/nested markers, reserved marker rejection, size limit and stale revisions.
- [x] Run `cargo test --release --lib personal_context` and observe missing behavior.
- [x] Implement minimal pure text model; rerun same tests, expect zero failures.
- [x] Commit `feat(profile): add managed context text model`.

### Task 2: Local state, targets and reviewed distribution

**Files:** store.rs/targets.rs/files.rs, commands/personal_context.rs, core/mod.rs, commands/mod.rs, lib.rs; extract only necessary agent_config helpers.
**Interfaces:** `ProfileService::new(base_dir, targets)`; `snapshot`, `save(expected_revision, content)`, `inspect`, `review(proposal_id, action, content)`, `preview(target_ids, edits)`, `apply(preview_id)`, `history`, `restore(id, expected_revision)` returning shared DTOs. Service owns paths and persistent SQLite records; frontend supplies IDs, never arbitrary filesystem paths.
- [x] Write failing temp-fixture tests: edits do not change master until review; stale source/master/preview rejected; duplicate target once; ignored revisions stay ignored; missing/link targets and partial batch errors; recovery and history preserve edits.
- [x] Implement SQLite state/journals and checked read/atomic writes; use actual source metadata and file handles, not just string path checks.
- [x] Add known global target discovery including environment roots and Codex override. Register Tauri wrappers using blocking workers.
- [x] Run `cargo test --release --lib personal_context`, expect all feature tests pass.
- [x] Commit `feat(profile): manage reviewed context and agent distribution`.

### Task 3: Shared backup publication and profile merge object

**Files:** repository.rs and merge/backups/path-validation integration files listed above; real temporary Git integration tests.
**Interfaces:** `ProfileObject` read/write/validate; `repository_guard(skills_dir)`; protocol capability checks; reviewed publication and merge-resolution permit bound to HEAD/remote/active revisions; service snapshot includes published/repository versions and pending proposals.
- [x] Write failing bare-remote tests: profile-only/skill+profile transport, remote-only fast-forward leaves ACTIVE untouched, two-sided profile conflict blocks before mutation, user resolution preserves Skill changes, stale decision/NFF rejected, malformed/unknown objects and legacy-mode fallback blocked.
- [x] Write failing tests that unapproved worktree profile edits cannot pass manual/auto/CLI commit or push; future protocol and clone/restore paths stay guarded; inactive repositories remain v2.
- [x] Add typed object to Snapshot/MergePlan/validation/tree edits, excluding its paths from residual merging; preserve manual conflict resolution and record proposals/ref pins before returning typed errors.
- [x] Make protocol and all app write/merge entrypoints profile-aware. Reserve namespace in Skill writes. Tie active/target state reconciliation to repo changes and recovery.
- [x] Implement explicit previewed publication and resolution in existing backup service; never force-push or auto-adopt into ACTIVE.
- [x] Run feature plus merge/backup regression tests; report pre-existing failures separately.
- [x] Commit `feat(profile): sync reviewed context through skill backups`.

### Task 4: User interface and bridge

**Files:** frontend feature files, App.tsx, Sidebar.tsx, en.json, zh.json, component tests.
**Interfaces:** `personalContextApi` typed wrappers matching Rust DTOs and commands. Separate local save, review, distribution preview and publication actions.
- [x] Write failing UI tests that save does not distribute/publish, proposal review preserves draft and stale errors, distribution requires final preview, shared targets appear once, browser mode has no native file side effects.
- [x] Add editor, agent targets/diff review, editable complete-file preview, per-target results, history, repository review/publication and existing Backup link. Keep drafts through refresh/focus/error.
- [x] Run `npm test`, `npm run lint`, `npm run build`; expect frontend pass.
- [x] Commit `feat(profile): add personal context workspace`.

### Task 5: End-to-end verification and review

**Files:** documentation and regression fixes identified by actual checks.
- [x] Run full frontend suite, lint/build and `cargo test --release --manifest-path src-tauri/Cargo.toml`; compare named baseline failures (5 known failures in spec).
- [x] Inspect browser UI without writing real global files; attempt native UI inspection and document that automation could not acquire its window. Exercise real file writes and bare Git in isolated fixtures, build and deploy the desktop app.
- [x] Request fresh whole-branch code review against spec; fix important findings with failing regression tests then green feature/full suites.
- [x] Update README with feature usage and real verification limits, commit final changes. Leave remote publication/real profile synchronization for explicit product actions.

Implementation and verification recorded in `docs/verification/2026-11-29-personal-context-sync.md`. The five original backend failures remain explicitly excluded from the final green regression; Windows/Linux runtime and agent-session loading are not claimed verified.
