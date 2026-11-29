import { useCallback, useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { UserRound, RefreshCw, Save, History, CloudUpload, ArrowRightLeft, X } from "lucide-react";
import { DocumentDiffViewer } from "../components/DocumentDiffViewer";
import { personalContextApi as api, contextDraft, type ContextSnapshot, type ContextProposal, type ContextPreview, type ContextResult, type ContextHistory, type PublicationPreview, type TargetBackup } from "../lib/personalContext";
import { gitBackupFetch, gitBackupSync } from "../lib/tauri";

const button = "inline-flex items-center justify-center gap-1.5 rounded-lg border border-border px-3 py-2 text-[13px] font-medium hover:bg-surface-hover disabled:opacity-50";
const primary = "inline-flex items-center justify-center gap-1.5 rounded-lg bg-accent-dark px-3 py-2 text-[13px] font-medium text-white hover:bg-accent disabled:opacity-50";
const input = "w-full rounded-lg border border-border bg-background p-3 font-mono text-[13px] text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const card = "rounded-xl border border-border bg-surface p-5";
const errorText = (error: unknown) => error instanceof Error ? error.message : typeof error === "string" ? error : JSON.stringify(error);

export function PersonalContext() {
  const { t } = useTranslation();
  const desktop = isTauri();
  const [data, setData] = useState<ContextSnapshot>();
  const [draft, setDraft] = useState(contextDraft.content);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [replace, setReplace] = useState<string[]>([]);
  const [inspecting, setInspecting] = useState<string>();
  const [review, setReview] = useState<ContextProposal>();
  const [reviewText, setReviewText] = useState("");
  const [preview, setPreview] = useState<ContextPreview>();
  const [previewEdits, setPreviewEdits] = useState<Record<string, string>>({});
  const [results, setResults] = useState<ContextResult[]>([]);
  const [publication, setPublication] = useState<PublicationPreview>();
  const [targetBackups, setTargetBackups] = useState<TargetBackup[]>([]);
  const [restoringTarget, setRestoringTarget] = useState(false);
  const [history, setHistory] = useState<ContextHistory[]>();
  const [restore, setRestore] = useState<ContextHistory>();
  const content = draft ?? data?.content ?? "";
  const dirty = draft !== undefined;
  const reload = useCallback(async () => { setData(await api.snapshot()); }, []);
  useEffect(() => {
    let alive = true;
    const refresh = () => { void api.snapshot().then(next => { if (alive) setData(next); }, e => { if (alive) setError(errorText(e)); }); };
    refresh(); window.addEventListener("focus", refresh);
    return () => { alive = false; window.removeEventListener("focus", refresh); };
  }, []);
  function edit(value: string) {
    contextDraft.content = value;
    contextDraft.revision ??= data?.revision;
    setDraft(value);
  }
  function adopt(next: ContextSnapshot) {
    setData(next); delete contextDraft.content; delete contextDraft.revision; setDraft(undefined);
  }
  async function run(work: () => Promise<void>) {
    setBusy(true); setError(""); setNotice("");
    try { await work(); } catch (e) { setError(errorText(e)); } finally { setBusy(false); }
  }
  async function distributePreview() {
    const next = await api.preview((data?.targets ?? []).filter(target => selected.includes(target.id)).map(target => ({ id: target.id, revision: target.revision, replace_external: replace.includes(target.id) })));
    setPreview(next); setPreviewEdits({}); setRestoringTarget(false);
  }
  const previewChanged = preview?.items.some(item => previewEdits[item.id] !== undefined && previewEdits[item.id] !== item.after_text);
  const closeDialog = () => { if (!busy) { setReview(undefined); setPreview(undefined); setPublication(undefined); setHistory(undefined); setRestore(undefined); } };
  const modal = review || preview || publication || history;
  useEffect(() => {
    if (!modal || busy) return;
    const close = (event: KeyboardEvent) => { if (event.key === "Escape") { setReview(undefined); setPreview(undefined); setPublication(undefined); setHistory(undefined); setRestore(undefined); } };
    window.addEventListener("keydown", close); return () => window.removeEventListener("keydown", close);
  }, [modal, busy]);

  return <div className="mx-auto max-w-6xl space-y-5 p-6 text-[13px] text-primary">
    <header className="flex flex-wrap items-start justify-between gap-3">
      <div><h1 className="flex items-center gap-2 text-[17px] font-semibold"><UserRound className="h-5 w-5 text-accent" />{t("personalContext.title")}</h1><p className="mt-1 max-w-2xl text-secondary">{t("personalContext.subtitle")}</p></div>
      <button className={button} disabled={busy} onClick={() => void run(reload)}><RefreshCw className="h-4 w-4" />{t("personalContext.refresh")}</button>
    </header>
    {!desktop && <p className="rounded-lg border border-border p-3 text-secondary">{t("personalContext.browser")}</p>}
    {!modal && error && <p role="alert" className="whitespace-pre-wrap break-words rounded-lg border border-border bg-danger-bg p-3 text-danger">{error}</p>}
    {notice && <p role="status" className="rounded-lg border border-border p-3 text-secondary">{notice}</p>}
    {data?.warnings.map(warning => <p key={warning} role="alert">{warning}</p>)}
    <div className="grid items-start gap-5 lg:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
      <section className={card}>
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2"><h2 className="text-[14px] font-semibold">{t("personalContext.main")}</h2><span className="text-[12px] text-muted">{t(dirty ? "personalContext.unsaved" : "personalContext.saved")}</span></div>
        <textarea aria-label={t("personalContext.editor")} className={`${input} min-h-80 resize-y`} spellCheck={false} value={content} disabled={!data || busy} placeholder={t("personalContext.placeholder")} onChange={e => edit(e.target.value)} />
        {dirty && data && contextDraft.revision !== data.revision && <p role="alert" className="mt-2 text-danger">{t("personalContext.staleDraft")}</p>}
        <p className="mt-2 text-[12px] text-muted">{t("personalContext.localOnly")}</p>
        <div className="mt-4 flex flex-wrap gap-2">
          <button className={primary} disabled={!desktop || !data || !dirty || busy} onClick={() => void run(async () => { adopt(await api.save(contextDraft.revision ?? data!.revision, content)); setNotice(t("personalContext.saveSuccess")); })}><Save className="h-4 w-4" />{t("personalContext.save")}</button>
          {dirty && <button className={button} disabled={busy} onClick={() => { delete contextDraft.content; delete contextDraft.revision; setDraft(undefined); }}>{t("personalContext.discard")}</button>}
          <button className={button} disabled={!desktop || busy} onClick={() => void run(async () => { const [entries, backups] = await Promise.all([api.history(), api.targetBackups()]); setHistory(entries); setTargetBackups(backups); })}><History className="h-4 w-4" />{t("personalContext.history")}</button>
        </div>
        {dirty && data && contextDraft.revision !== data.revision && <details className="mt-3"><summary className="cursor-pointer text-secondary">{t("personalContext.diskVersion")}</summary><pre className="my-2 whitespace-pre-wrap break-words">{data.content}</pre><button className={button} disabled={busy} onClick={() => { contextDraft.revision = data.revision; setDraft(content); setNotice(t("personalContext.rebased")); }}>{t("personalContext.keepDraft")}</button></details>}
      </section>
      <section className={`${card} space-y-3`}>
        <h2 className="text-[14px] font-semibold">{t("personalContext.repository")}</h2>
        <p className="text-secondary">{t("personalContext.repositoryHint")}</p>
        <Link className="inline-block text-accent hover:underline" to="/backup">{t("personalContext.openBackup")}</Link>
        <p className="break-all text-[12px] text-muted">{data?.repository.remote_url ?? t("personalContext.noBackup")}</p>
        <p className="text-secondary">{t(data?.repository.matches_active ? "personalContext.publicationMatches" : "personalContext.publicationDiffers")}</p>
        {data?.repository.error && <p role="alert" className="break-words text-danger">{data.repository.error}</p>}
        {data?.repository.conflict && <p role="alert" className="text-danger">{t("personalContext.repoConflict")}</p>}
        <div className="flex flex-wrap gap-2">
          <button className={button} disabled={!desktop || busy || !data?.repository.remote_url} onClick={() => void run(async () => { await gitBackupFetch(); await reload(); })}>{t("personalContext.fetch")}</button>
          <button className={primary} disabled={!desktop || busy || dirty || !data?.repository.remote_url || data.revision === "missing" || data.repository.conflict || !!data.repository.error} onClick={() => void run(async () => setPublication(await api.publicationPreview()))}><CloudUpload className="h-4 w-4" />{t("personalContext.publishPreview")}</button>
          {data?.repository.conflict && !data.repository.can_resume && <button className={primary} disabled={!desktop || busy || dirty || data.revision === "missing"} onClick={() => void run(async () => setPublication(await api.mergePublicationPreview()))}>{t("personalContext.resolvePreview")}</button>}
          {data?.repository.published_content != null && <button className={button} disabled={!desktop || busy || dirty || data.repository.conflict || !!data.repository.error} onClick={() => void run(async () => setPublication(await api.removalPublicationPreview()))}>{t("personalContext.removePublished")}</button>}
          {data?.repository.can_resume && <button className={button} disabled={busy || dirty} onClick={() => void run(async () => { await gitBackupSync("sync reviewed personal context"); await reload(); setNotice(t("personalContext.syncSuccess")); })}>{t("personalContext.resume")}</button>}
        </div>
      </section>
    </div>
    <section className={card}>
      <div className="mb-3 flex flex-wrap items-center justify-between gap-3"><div><h2 className="text-[14px] font-semibold">{t("personalContext.targets")}</h2><p className="mt-1 text-secondary">{t("personalContext.targetsHint")}</p></div><button className={primary} disabled={!desktop || busy || dirty || !selected.length || data?.revision === "missing"} onClick={() => void run(distributePreview)}><ArrowRightLeft className="h-4 w-4" />{t("personalContext.distribute")}</button></div>
      <div className="divide-y divide-border">
        {data?.targets.map(target => <div key={target.id} className="py-3">
          <div className="flex flex-wrap items-start gap-3"><input type="checkbox" aria-label={target.agents.join(" / ")} checked={selected.includes(target.id)} disabled={busy || target.revision === "unavailable"} className="mt-1 accent-accent" onChange={e => setSelected(e.target.checked ? [...selected, target.id] : selected.filter(id => id !== target.id))} /><div className="min-w-0 flex-1"><p className="font-medium">{target.agents.join(" / ")}</p><p className="break-all text-[12px] text-muted">{target.path}</p><p className="mt-1 text-[12px] text-secondary">{t(target.changed ? "personalContext.targetChanged" : target.linked ? "personalContext.targetLinked" : target.exists ? "personalContext.targetUnlinked" : "personalContext.targetMissing")}</p></div><button className={button} onClick={() => setInspecting(inspecting === target.id ? undefined : target.id)}>{t("personalContext.inspect")}</button>{target.linked && <><button className={button} disabled={busy} onClick={() => void run(async () => setData(await api.detach(target.id, target.revision)))}>{t("personalContext.detach")}</button><button className={button} disabled={busy || dirty || !target.shared_content} onClick={() => void run(async () => { setPreview(await api.unlinkPreview(target.id)); setPreviewEdits({}); setRestoringTarget(true); })}>{t("personalContext.unlink")}</button></>}</div>
          {target.error && <p role="alert" className="mt-2 break-words text-danger">{target.error}</p>}
          {target.changed && <label className="mt-2 flex items-center gap-2 text-[12px] text-secondary"><input type="checkbox" checked={replace.includes(target.id)} onChange={e => setReplace(e.target.checked ? [...replace, target.id] : replace.filter(id => id !== target.id))} />{t("personalContext.replaceExternal")}</label>}
          {inspecting === target.id && <div className="mt-3 space-y-2"><pre className="max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-lg bg-background p-3 text-[12px]">{target.content || t("personalContext.emptyFile")}</pre><button className={button} disabled={busy || dirty || !!target.error || !target.content} onClick={() => { edit(target.shared_content ?? target.content); setNotice(t("personalContext.imported")); }}>{t("personalContext.import")}</button></div>}
        </div>)}
      </div>
      {results.map(result => <p key={result.id} role={result.error ? "alert" : "status"} className="mt-2 break-words text-[12px]">{result.path} — {result.error ?? t("personalContext.distributed")}</p>)}
    </section>
    <section className={card}>
      <h2 className="text-[14px] font-semibold">{t("personalContext.proposals")}{data?.proposals.length ? ` · ${data.proposals.length}` : ""}</h2>
      <p className="mb-3 mt-1 text-secondary">{t("personalContext.proposalsHint")}</p>
      {!data?.proposals.length && <p className="text-muted">{t("personalContext.noProposals")}</p>}
      {data?.proposals.map(proposal => <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border py-3" key={proposal.id}><div className="min-w-0"><p>{proposal.agents.join(" / ") || t("personalContext.repository")}</p><p className="break-all text-[12px] text-muted">{proposal.path}</p></div><button className={button} disabled={busy || dirty} onClick={() => { setError(""); setReview(proposal); setReviewText(proposal.proposed_content); }}>{t("personalContext.review")}</button></div>)}
      {dirty && <p className="mt-3 text-[12px] text-muted">{t("personalContext.saveFirst")}</p>}
    </section>
    {modal && <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4" onClick={closeDialog}>
      <section role="dialog" aria-modal="true" aria-label={t("personalContext.reviewDialog")} className="flex max-h-[calc(90vh/var(--app-scale))] w-full max-w-5xl flex-col rounded-xl border border-border bg-surface shadow-2xl" onClick={e => e.stopPropagation()}>
        <header className="flex items-center justify-between border-b border-border p-4"><h2 className="text-[14px] font-semibold">{t(review ? "personalContext.review" : preview ? "personalContext.distribute" : publication ? "personalContext.publishPreview" : "personalContext.history")}</h2><button className={button} aria-label={t("common.close")} disabled={busy} onClick={closeDialog}><X className="h-4 w-4" /></button></header>
        <div className="min-h-0 space-y-4 overflow-y-auto p-5">
          {error && <p role="alert" className="whitespace-pre-wrap break-words text-danger">{error}</p>}
          {review && <><p className="break-all text-muted">{review.path}</p>{review.error && <p className="text-secondary">{review.error}</p>}<p className="text-secondary">{t("personalContext.baseToIncoming")}</p><DocumentDiffViewer original={review.base_content} updated={review.source_content} />{review.local_content != null && <details><summary className="cursor-pointer text-secondary">{t("personalContext.localRepository")}</summary><pre className="whitespace-pre-wrap break-words">{review.local_content}</pre></details>}<p className="text-secondary">{t("personalContext.reviewHint")}</p><details><summary className="cursor-pointer text-secondary">{t("personalContext.main")}</summary><pre className="whitespace-pre-wrap break-words">{data?.content}</pre></details><textarea aria-label={t("personalContext.reviewEditor")} className={`${input} min-h-56`} value={reviewText} onChange={e => setReviewText(e.target.value)} disabled={busy} /><div className="flex gap-2"><button className={button} disabled={busy} onClick={() => void run(async () => { setData(await (review.kind === "target" ? api.review : api.reviewRepository)(review.id, "ignore")); setReview(undefined); })}>{t("personalContext.ignore")}</button><button className={primary} disabled={busy} onClick={() => void run(async () => { adopt(await (review.kind === "target" ? api.review : api.reviewRepository)(review.id, "accept", reviewText)); setReview(undefined); setNotice(t("personalContext.reviewSuccess")); })}>{t("personalContext.accept")}</button></div></>}
          {preview && <><p className="text-secondary">{t(preview.action === "detach" ? "personalContext.unlinkHint" : restoringTarget ? "personalContext.targetRestoreHint" : "personalContext.previewHint")}</p>{preview.items.map(item => <div key={item.id} className="space-y-2"><p className="break-all font-medium">{item.path}</p>{item.error && <p role="alert" className="text-danger">{item.error}</p>}<DocumentDiffViewer original={item.before_text} updated={previewEdits[item.id] ?? item.after_text} /><textarea className={`${input} min-h-48`} aria-label={item.path} value={previewEdits[item.id] ?? item.after_text} disabled={busy || item.revision === "unavailable" || restoringTarget} onChange={e => setPreviewEdits({ ...previewEdits, [item.id]: e.target.value })} /></div>)}<button className={primary} disabled={busy || (preview.items.every(item => !!item.error) && !previewChanged)} onClick={() => void run(async () => {
            if (previewChanged) { setPreview(await api.preview(preview.items.map(item => ({ id: item.id, revision: item.revision, content: previewEdits[item.id] ?? item.after_text, replace_external: replace.includes(item.id) })))); setPreviewEdits({}); return; }
            setResults(await api.apply(preview.id)); setPreview(undefined); await reload();
          })}>{t(previewChanged ? "personalContext.updatePreview" : "personalContext.confirmDistribution")}</button></>}
          {publication && <><p className="break-all text-secondary">{publication.remote_url}</p><p className="text-secondary">{t(publication.purpose === "merge" ? "personalContext.mergePublicationHint" : publication.purpose === "remove" ? "personalContext.removePublicationHint" : "personalContext.publicationHint")}</p>{publication.first_publication && <p role="alert" className="rounded-lg border border-border p-3 text-secondary">{t("personalContext.compatibility")}</p>}<DocumentDiffViewer original={publication.before_text} updated={publication.after_text} /><details><summary className="cursor-pointer text-secondary">{t("personalContext.fullPublishedText")}</summary><pre className="whitespace-pre-wrap break-words">{publication.after_text}</pre></details><button className={primary} disabled={busy} onClick={() => void run(async () => {
            adopt(await api.publish(publication.id)); setPublication(undefined);
            await gitBackupSync("publish reviewed personal context"); await reload(); setNotice(t("personalContext.syncSuccess"));
          })}>{t(publication.purpose === "remove" ? "personalContext.confirmRemoval" : "personalContext.confirmPublish")}</button></>}
          {history && <><h3 className="font-semibold">{t("personalContext.targetBackups")}</h3>{targetBackups.map(backup => <div key={backup.id} className="flex flex-wrap items-center justify-between gap-2 border-b border-border py-2"><p className="min-w-0 break-all text-[12px] text-secondary">{backup.path} · {backup.status}</p><button className={button} disabled={busy || dirty} onClick={() => void run(async () => { setPreview(await api.targetRestorePreview(backup.id)); setPreviewEdits({}); setRestoringTarget(true); setHistory(undefined); })}>{t("personalContext.targetRestore")}</button></div>)}<h3 className="font-semibold">{t("personalContext.main")}</h3>{!history.length && <p className="text-muted">{t("personalContext.emptyHistory")}</p>}{history.map(entry => <button key={entry.id} disabled={busy} className={`${button} mr-2`} onClick={() => setRestore(entry)}>{new Date(entry.created_at).toLocaleString()} · {entry.action}</button>)}{restore && <><DocumentDiffViewer original={data?.content ?? ""} updated={restore.after_text} /><p className="text-secondary">{t("personalContext.restoreHint")}</p><button className={primary} disabled={busy || dirty} onClick={() => void run(async () => { adopt(await api.restore(restore.id, data!.revision)); setHistory(undefined); setRestore(undefined); })}>{t("personalContext.restore")}</button></>}</>}
        </div>
      </section>
    </div>}
  </div>;
}
