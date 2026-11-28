import { useEffect, useState, type FormEvent } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Bookmark, Copy, FileText, FolderOpen, Keyboard, Pencil, Plus, RefreshCw, Search, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { PromptMarkdown, PromptTemplateFields, promptButtonClass as button, promptInputClass as input, promptPrimaryClass as primary } from "../components/PromptTemplateFields";
import { findPrompts, renderPrompt, PROMPT_STORAGE_KEY, type Prompt } from "../lib/prompts";
import { BROWSER_VAULT_KEY, changeVault, emptyVault, loadVault, readBrowserVault, type VaultChange } from "../lib/promptVault";
import { cn } from "../utils";

const emptyDraft = { title: "", body: "", tags: "", folder: "" };
type Mode = "use" | "read" | "split";
const allFolders = "*";

function initialLibrary() {
  if (isTauri()) return { vault: emptyVault, failed: false, loading: true };
  try {
    return { vault: readBrowserVault(), failed: false, loading: false };
  } catch {
    return { vault: emptyVault, failed: true, loading: false };
  }
}

export function Prompts() {
  const { t } = useTranslation();
  const [library, setLibrary] = useState(initialLibrary);
  const [selectedId, setSelectedId] = useState<string | null>(() => library.vault.prompts[0]?.id ?? null);
  const [query, setQuery] = useState("");
  const [favoritesOnly, setFavoritesOnly] = useState(false);
  const [folder, setFolder] = useState(allFolders);
  const [folderDraft, setFolderDraft] = useState<string | null>(null);
  const [trash, setTrash] = useState(false);
  const [draft, setDraft] = useState<typeof emptyDraft | null>(null);
  const [original, setOriginal] = useState<Prompt>();
  const editingId = original?.id;
  const [deleting, setDeleting] = useState<{ prompt: Prompt; permanent: boolean } | null>(null);
  const [saving, setSaving] = useState(false);
  const desktop = isTauri();
  const { vault, failed, loading } = library;
  const items = trash ? vault.trash : vault.prompts;
  const visible = findPrompts(items, query, !trash && favoritesOnly)
    .filter((entry) => trash || folder === allFolders || (entry.folder ?? "") === folder);
  const selected = visible.find(({ id }) => id === selectedId) ?? visible[0];

  useEffect(() => {
    let cancelled = false;
    function reload() {
      void loadVault().then(
        (vault) => { if (!cancelled) setLibrary({ vault, failed: false, loading: false }); },
        () => { if (!cancelled) setLibrary({ vault: emptyVault, failed: true, loading: false }); },
      );
    }
    const onStorage = (event: StorageEvent) => {
      if (event.key === BROWSER_VAULT_KEY || event.key === PROMPT_STORAGE_KEY || event.key === null) reload();
    };
    if (desktop) reload();
    else window.addEventListener("storage", onStorage);
    return () => {
      cancelled = true;
      window.removeEventListener("storage", onStorage);
    };
  }, [desktop]);

  async function refresh() {
    try {
      const data = await loadVault();
      setLibrary({ vault: data, failed: false, loading: false });
    } catch {
      toast.error(t("prompts.loadError"));
    }
  }

  async function persist(change: VaultChange) {
    try {
      const data = await changeVault(change);
      setLibrary({ vault: data, failed: false, loading: false });
      return data;
    } catch (error) {
      toast.error(t("prompts.saveError"), { description: error instanceof Error ? error.message : typeof error === "string" ? error : undefined });
      return null;
    }
  }

  async function createFolder(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const name = (folderDraft ?? "").split("/").map((part) => part.trim()).join("/");
    if (!name || name.split("/").some((part) => !part || part.startsWith(".") || /[\\:*?"<>|]/.test(part))) {
      toast.error(t("prompts.folderInvalid"));
      return;
    }
    if (await persist({ type: "create_folder", folder: name })) {
      setFolder(name);
      setFolderDraft(null);
    }
  }

  function startEditing(prompt?: Prompt) {
    setOriginal(prompt);
    setDraft(prompt
      ? { title: prompt.title, body: prompt.body, tags: prompt.tags.join(", "), folder: prompt.folder ?? "" }
      : { ...emptyDraft, folder: folder === allFolders ? "" : folder });
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft?.title.trim() || !draft.body.trim() || saving) return;
    setSaving(true);
    const id = editingId ?? crypto.getRandomValues(new Uint32Array(4)).join("-");
    const ok = await persist({ type: "save", original, prompt: {
      id,
      title: draft.title.trim(),
      body: draft.body,
      tags: [...new Set(draft.tags.split(/[,，]/).map((tag) => tag.trim()).filter(Boolean))],
      favorite: vault.prompts.find((entry) => entry.id === id)?.favorite ?? false,
      folder: draft.folder,
    } });
    setSaving(false);
    if (!ok) return;
    setSelectedId(id);
    setQuery("");
    setFavoritesOnly(false);
    if (folder !== allFolders) setFolder(draft.folder);
    setDraft(null);
  }

  function toggleTrash() {
    setTrash(!trash);
    setFolderDraft(null);
    setQuery("");
    setSelectedId(null);
  }

  async function openFolder() {
    try {
      await invoke("prompt_vault_open_folder");
    } catch {
      toast.error(t("prompts.openFolderError"));
    }
  }

  return (
    <section className="flex flex-col gap-4">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="app-page-title">{t("sidebar.prompts")}</h1>
          <p className="mt-1 text-[13px] text-tertiary">{t("prompts.description")}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          {desktop && <>
            <button className={button} onClick={() => window.dispatchEvent(new Event("prompt-open-picker"))}>
              <Keyboard className="size-4" aria-hidden="true" /> {t("prompts.quickAccess")}
            </button>
            <button className={button} onClick={openFolder}>
              <FolderOpen className="size-4" aria-hidden="true" /> {t("prompts.openFolder")}
            </button>
            <button className={button} title={t("common.retry")} aria-label={t("common.retry")} onClick={refresh}>
              <RefreshCw className="size-4" aria-hidden="true" />
            </button>
          </>}
          <button className={button} disabled={Boolean(draft) || loading} aria-pressed={trash} onClick={toggleTrash}>
            <Trash2 className="size-4" aria-hidden="true" /> {t("prompts.trash")}
          </button>
          <button className={primary} disabled={failed || loading || trash || Boolean(draft)} onClick={() => startEditing()}>
            <Plus className="size-4" aria-hidden="true" /> {t("prompts.new")}
          </button>
        </div>
      </header>
      {loading || failed ? (
        <p role={failed ? "alert" : "status"} className="rounded-xl border border-border bg-surface p-4 text-[13px]">
          {t(failed ? "prompts.loadError" : "common.loading")}
        </p>
      ) : (
        <div className="grid items-start gap-4 md:grid-cols-[minmax(210px,0.85fr)_minmax(0,1.65fr)]">
          <div className="min-w-0 rounded-xl border border-border bg-surface p-3">
            {!trash && <>
              <div className="mb-3 flex items-center gap-2">
                <select className={cn(input, "min-w-0")} aria-label={t("prompts.folder")} value={folder}
                  onChange={(event) => setFolder(event.target.value)}>
                  <option value={allFolders}>{t("prompts.allFolders")}</option>
                  <option value="">{t("prompts.rootFolder")}</option>
                  {vault.folders.map((path) => <option key={path} value={path}>{path}</option>)}
                </select>
                <button className={button} type="button" aria-label={t("prompts.newFolder")}
                  title={t("prompts.newFolder")} disabled={Boolean(draft)} onClick={() => setFolderDraft("")}>
                  <Plus className="size-4" aria-hidden="true" />
                </button>
              </div>
              {folderDraft !== null && (
                <form className="mb-3 flex flex-col gap-2" onSubmit={createFolder}>
                  <input autoFocus className={input} aria-label={t("prompts.newFolder")} value={folderDraft}
                    onChange={(event) => setFolderDraft(event.target.value)} />
                  <div className="flex gap-2">
                    <button type="button" className={button} onClick={() => setFolderDraft(null)}>{t("common.cancel")}</button>
                    <button className={primary} type="submit" disabled={!folderDraft.trim()}>{t("common.save")}</button>
                  </div>
                </form>
              )}
            </>}
            <div className="flex items-center gap-2">
              <label className="relative min-w-0 flex-1">
                <Search className="pointer-events-none absolute left-3 top-2.5 size-4 text-muted" aria-hidden="true" />
                <input type="search" className={cn(input, "pl-9")} value={query}
                  aria-label={t("prompts.search")} placeholder={t("prompts.search")}
                  onChange={(event) => setQuery(event.target.value)} />
              </label>
              {!trash && <button className={cn(button, "px-2.5", favoritesOnly && "text-accent")}
                aria-label={t("prompts.favoritesOnly")} title={t("prompts.favoritesOnly")}
                aria-pressed={favoritesOnly} onClick={() => setFavoritesOnly(!favoritesOnly)}>
                <Bookmark className={cn("size-4", favoritesOnly && "fill-current")} aria-hidden="true" />
              </button>}
            </div>
            <ul className="mt-3 flex flex-col gap-1">
              {visible.map((prompt) => (
                <li key={prompt.id} className="min-w-0">
                  <button className={cn("flex w-full items-center gap-2 rounded-lg px-3 py-2.5 text-left text-[13px] hover:bg-surface-hover",
                    selected?.id === prompt.id && !draft && "bg-surface-hover font-semibold")}
                    aria-current={selected?.id === prompt.id && !draft ? "true" : undefined}
                    disabled={Boolean(draft)} onClick={() => setSelectedId(prompt.id)}>
                    <FileText className="size-4 shrink-0 text-muted" aria-hidden="true" />
                    <span className="min-w-0 flex-1 truncate">{prompt.title}</span>
                    {prompt.favorite && <Bookmark className="size-3.5 shrink-0 fill-current text-accent" aria-hidden="true" />}
                  </button>
                </li>
              ))}
            </ul>
            {!visible.length && <p className="px-3 py-3 text-[13px] text-tertiary">
              {t(items.length ? "prompts.noResults" : trash ? "prompts.trashEmpty" : "prompts.empty")}
            </p>}
          </div>

          {draft ? (
            <form onSubmit={save} className="flex min-w-0 flex-col gap-4 rounded-xl border border-border bg-surface p-4">
              <h2 className="text-[14px] font-semibold">{t(editingId ? "prompts.edit" : "prompts.new")}</h2>
              <label className="flex flex-col gap-1.5 text-[13px]">
                {t("prompts.title")}
                <input autoFocus required className={input} value={draft.title}
                  onChange={(event) => setDraft({ ...draft, title: event.target.value })} />
              </label>
              <div className="grid grid-cols-2 gap-3">
                <label className="flex flex-col gap-1.5 text-[13px]">
                  {t("prompts.tags")}
                  <input className={input} value={draft.tags} placeholder={t("prompts.tagsHint")}
                    onChange={(event) => setDraft({ ...draft, tags: event.target.value })} />
                </label>
                <label className="flex flex-col gap-1.5 text-[13px]">
                  {t("prompts.folder")}
                  <select className={input} value={draft.folder} onChange={(event) => setDraft({ ...draft, folder: event.target.value })}>
                    <option value="">{t("prompts.rootFolder")}</option>
                    {vault.folders.map((path) => <option key={path} value={path}>{path}</option>)}
                  </select>
                </label>
              </div>
              <div className="grid gap-3 xl:grid-cols-2">
                <label className="flex min-w-0 flex-col gap-1.5 text-[13px]">
                  {t("prompts.body")}
                  <textarea required className={cn(input, "min-h-56 resize-y font-mono")} value={draft.body}
                    onChange={(event) => setDraft({ ...draft, body: event.target.value })} />
                </label>
                <div className="flex min-w-0 flex-col gap-1.5 text-[13px]">
                  <span>{t("prompts.markdownPreview")}</span>
                  <PromptMarkdown body={draft.body} className="min-h-56" />
                </div>
              </div>
              <p className="text-[12px] text-tertiary">
                {t("prompts.templateHint", { example: "{{topic}} · {{audience: engineers}} · {{tone: friendly | formal}}" })}
              </p>
              <div className="flex justify-end gap-2">
                <button type="button" className={button} disabled={saving} onClick={() => setDraft(null)}>{t("common.cancel")}</button>
                <button type="submit" className={primary} disabled={saving || !draft.title.trim() || !draft.body.trim()}>
                  {t("common.save")}
                </button>
              </div>
            </form>
          ) : selected ? (
            <PromptDetail key={selected.id} prompt={selected} trash={trash} onEdit={() => startEditing(selected)}
              onFavorite={() => { void persist({ type: "save", prompt: { ...selected, favorite: !selected.favorite } }); }}
              onRestore={() => { void persist({ type: "restore", id: selected.id }); }}
              onDelete={() => setDeleting({ prompt: selected, permanent: trash })} />
          ) : (
            <p className="rounded-xl border border-border bg-surface p-6 text-[13px] text-tertiary">
              {t(trash ? "prompts.trashEmpty" : "prompts.select")}
            </p>
          )}
        </div>
      )}
      <ConfirmDialog open={Boolean(deleting)} title={t(deleting?.permanent ? "prompts.permanentDelete" : "prompts.deleteTitle")}
        message={t(deleting?.permanent ? "prompts.permanentMessage" : "prompts.deleteMessage", { title: deleting?.prompt.title ?? "" })}
        onClose={() => setDeleting(null)} onConfirm={async () => {
          if (deleting) await persist({ type: deleting.permanent ? "delete" : "trash", id: deleting.prompt.id });
        }} />
    </section>
  );
}

function PromptDetail({ prompt, trash, onEdit, onFavorite, onRestore, onDelete }: {
  prompt: Prompt;
  trash: boolean;
  onEdit: () => void;
  onFavorite: () => void;
  onRestore: () => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  const [mode, setMode] = useState<Mode>("use");
  const [values, setValues] = useState<Record<string, string>>({});
  const output = renderPrompt(prompt.body, values);

  async function copy() {
    try {
      if (isTauri()) await writeText(output);
      else await navigator.clipboard.writeText(output);
      toast.success(t("prompts.copied"));
    } catch {
      toast.error(t("prompts.copyError"));
    }
  }

  return (
    <div className="flex min-w-0 flex-col gap-4 rounded-xl border border-border bg-surface p-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <h2 className="min-w-0 flex-1 break-words text-[14px] font-semibold">{prompt.title}</h2>
        <div className="flex flex-wrap gap-1.5">
          {trash ? <button className={button} onClick={onRestore}>{t("prompts.restore")}</button> : <>
            <button className={cn(button, prompt.favorite && "text-accent")}
              aria-label={t("prompts.favorite")} title={t("prompts.favorite")} aria-pressed={prompt.favorite} onClick={onFavorite}>
              <Bookmark className={cn("size-4", prompt.favorite && "fill-current")} aria-hidden="true" />
            </button>
            <button className={button} onClick={onEdit}>
              <Pencil className="size-3.5" aria-hidden="true" /> {t("prompts.edit")}
            </button>
          </>}
          <button className={button} aria-label={t(trash ? "prompts.permanentDelete" : "common.delete")} onClick={onDelete}>
            <Trash2 className="size-3.5" aria-hidden="true" />
          </button>
        </div>
      </div>
      {prompt.tags.length > 0 && (
        <ul className="flex flex-wrap gap-1.5">
          {prompt.tags.map((tag) => <li key={tag} className="rounded-full border border-border px-2 py-0.5 text-[11px] text-secondary">{tag}</li>)}
        </ul>
      )}
      {!trash && <div className="flex flex-wrap gap-2">
        {(["use", "read", "split"] as const).map((option) => (
          <button key={option} className={cn(button, mode === option && "bg-surface-hover text-accent")}
            aria-pressed={mode === option} onClick={() => setMode(option)}>{t("prompts.mode." + option)}</button>
        ))}
      </div>}
      {trash || mode === "read" ? <PromptMarkdown body={prompt.body} /> : mode === "split" ? (
        <div className="grid gap-3 xl:grid-cols-2">
          <pre className="whitespace-pre-wrap break-words rounded-lg border border-border bg-background p-3 text-[13px]">{prompt.body}</pre>
          <PromptMarkdown body={prompt.body} />
        </div>
      ) : <>
        <PromptTemplateFields body={prompt.body} values={values} label={t("prompts.variables")}
          onChange={(name, value) => setValues((current) => ({ ...current, [name]: value }))} />
        <div className="flex items-center justify-between gap-2">
          <h3 className="text-[13px] font-medium">{t("prompts.preview")}</h3>
          <button className={primary} onClick={copy}>
            <Copy className="size-3.5" aria-hidden="true" /> {t("prompts.copy")}
          </button>
        </div>
        <pre className="whitespace-pre-wrap break-words rounded-lg border border-border bg-background p-3 text-[13px] text-primary">{output}</pre>
      </>}
    </div>
  );
}
