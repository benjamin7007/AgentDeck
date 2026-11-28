import { useEffect, useState, type FormEvent } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Bookmark, Copy, FileText, Pencil, Plus, Search, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { findPrompts, loadPrompts, renderPrompt, savePrompts, templateVariables, PROMPT_STORAGE_KEY, type Prompt } from "../lib/prompts";
import { cn } from "../utils";

const inputClass = "w-full rounded-lg border border-border bg-background px-3 py-2 text-[13px] text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const buttonClass = "inline-flex items-center justify-center gap-1.5 rounded-lg border border-border px-3 py-2 text-[13px] font-medium hover:bg-surface-hover disabled:opacity-50";
const primaryClass = "inline-flex items-center justify-center gap-1.5 rounded-lg bg-accent-dark px-3 py-2 text-[13px] font-medium text-white hover:bg-accent disabled:opacity-50";
const emptyDraft = { title: "", body: "", tags: "" };

function readLibrary() {
  try {
    return { prompts: loadPrompts(localStorage), failed: false };
  } catch {
    return { prompts: [] as Prompt[], failed: true };
  }
}

export function Prompts() {
  const { t } = useTranslation();
  const [library, setLibrary] = useState(readLibrary);
  const [selectedId, setSelectedId] = useState(() => library.prompts[0]?.id ?? null);
  const [query, setQuery] = useState("");
  const [favoritesOnly, setFavoritesOnly] = useState(false);
  const [draft, setDraft] = useState<typeof emptyDraft | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [saving, setSaving] = useState(false);
  const selected = library.prompts.find(({ id }) => id === selectedId);
  const visiblePrompts = findPrompts(library.prompts, query, favoritesOnly);

  useEffect(() => {
    const refresh = (event: StorageEvent) => {
      if (event.storageArea === localStorage && (event.key === PROMPT_STORAGE_KEY || event.key === null)) {
        setLibrary(readLibrary());
      }
    };
    window.addEventListener("storage", refresh);
    return () => window.removeEventListener("storage", refresh);
  }, []);

  async function persist(update: (current: Prompt[]) => Prompt[]) {
    const apply = () => {
      const prompts = update(loadPrompts(localStorage));
      savePrompts(localStorage, prompts);
      setLibrary({ prompts, failed: false });
      return prompts;
    };

    try {
      return navigator.locks ? await navigator.locks.request(PROMPT_STORAGE_KEY, apply) : apply();
    } catch {
      toast.error(t("prompts.saveError"));
      return null;
    }
  }

  function startEditing(prompt?: Prompt) {
    setEditingId(prompt?.id ?? null);
    setDraft(prompt ? { title: prompt.title, body: prompt.body, tags: prompt.tags.join(", ") } : emptyDraft);
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft?.title.trim() || !draft.body.trim() || saving) return;
    setSaving(true);
    const id = editingId ?? crypto.getRandomValues(new Uint32Array(4)).join("-");
    const next = await persist((current) => {
      const previous = current.find((entry) => entry.id === id);
      if (editingId && !previous) throw new Error("Prompt no longer exists");
      const prompt: Prompt = {
        id,
        title: draft.title.trim(),
        body: draft.body,
        tags: [...new Set(draft.tags.split(/[,，]/).map((tag) => tag.trim()).filter(Boolean))],
        favorite: previous?.favorite ?? false,
      };
      return previous
        ? current.map((entry) => entry.id === id ? prompt : entry)
        : [prompt, ...current];
    });
    setSaving(false);
    if (!next) return;
    setSelectedId(id);
    setDraft(null);
    if (!findPrompts(next, query, favoritesOnly).some((entry) => entry.id === id)) {
      setQuery("");
      setFavoritesOnly(false);
    }
  }

  function toggleFavorite(prompt: Prompt) {
    void persist((current) => current.map((entry) =>
      entry.id === prompt.id ? { ...entry, favorite: !prompt.favorite } : entry,
    ));
  }

  async function removeSelected() {
    if (!selected) return;
    const next = await persist((current) => current.filter(({ id }) => id !== selected.id));
    if (next) setSelectedId(findPrompts(next, query, favoritesOnly)[0]?.id ?? null);
  }

  return (
    <section className="flex flex-col gap-4">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="app-page-title">{t("sidebar.prompts")}</h1>
          <p className="mt-1 text-[13px] text-tertiary">{t("prompts.description")}</p>
        </div>
        <button className={primaryClass} disabled={library.failed || Boolean(draft)} onClick={() => startEditing()}>
          <Plus className="size-4" aria-hidden="true" /> {t("prompts.new")}
        </button>
      </header>
      {library.failed ? (
        <p role="alert" className="rounded-xl border border-border bg-surface p-4 text-[13px]">
          {t("prompts.loadError")}
        </p>
      ) : (
        <div className="grid items-start gap-4 md:grid-cols-[minmax(210px,0.85fr)_minmax(0,1.65fr)]">
          <div className="min-w-0 rounded-xl border border-border bg-surface p-3">
            <div className="flex items-center gap-2">
              <label className="relative min-w-0 flex-1">
                <Search className="pointer-events-none absolute left-3 top-2.5 size-4 text-muted" aria-hidden="true" />
                <input type="search" className={cn(inputClass, "pl-9")} value={query}
                  aria-label={t("prompts.search")} placeholder={t("prompts.search")}
                  onChange={(event) => setQuery(event.target.value)} />
              </label>
              <button className={cn(buttonClass, "px-2.5", favoritesOnly && "text-accent")}
                aria-label={t("prompts.favoritesOnly")} title={t("prompts.favoritesOnly")}
                aria-pressed={favoritesOnly} onClick={() => setFavoritesOnly(!favoritesOnly)}>
                <Bookmark className={cn("size-4", favoritesOnly && "fill-current")} aria-hidden="true" />
              </button>
            </div>
            <ul className="mt-3 flex flex-col gap-1">
              {visiblePrompts.map((prompt) => (
                <li key={prompt.id} className="min-w-0">
                  <button className={cn("flex w-full items-center gap-2 rounded-lg px-3 py-2.5 text-left text-[13px] hover:bg-surface-hover disabled:cursor-default",
                    selectedId === prompt.id && !draft && "bg-surface-hover font-semibold")}
                    aria-current={selectedId === prompt.id && !draft ? "true" : undefined}
                    disabled={Boolean(draft)} onClick={() => setSelectedId(prompt.id)}>
                    <FileText className="size-4 shrink-0 text-muted" aria-hidden="true" />
                    <span className="min-w-0 flex-1 truncate">{prompt.title}</span>
                    {prompt.favorite && <Bookmark className="size-3.5 shrink-0 fill-current text-accent" aria-label={t("prompts.favorite")} />}
                  </button>
                </li>
              ))}
            </ul>
            {!visiblePrompts.length && (
              <p className="px-3 py-3 text-[13px] text-tertiary">
                {t(library.prompts.length ? "prompts.noResults" : "prompts.empty")}
              </p>
            )}
          </div>

          {draft ? (
            <form onSubmit={save} className="flex min-w-0 flex-col gap-4 rounded-xl border border-border bg-surface p-4">
              <h2 className="text-[14px] font-semibold">{t(editingId ? "prompts.edit" : "prompts.new")}</h2>
              <label className="flex flex-col gap-1.5 text-[13px]">
                {t("prompts.title")}
                <input autoFocus required className={inputClass} value={draft.title}
                  onChange={(event) => setDraft({ ...draft, title: event.target.value })} />
              </label>
              <label className="flex flex-col gap-1.5 text-[13px]">
                {t("prompts.tags")}
                <input className={inputClass} value={draft.tags} placeholder={t("prompts.tagsHint")}
                  onChange={(event) => setDraft({ ...draft, tags: event.target.value })} />
              </label>
              <label className="flex flex-col gap-1.5 text-[13px]">
                {t("prompts.body")}
                <textarea required className={cn(inputClass, "min-h-48 resize-y font-mono")} value={draft.body}
                  onChange={(event) => setDraft({ ...draft, body: event.target.value })} />
                <span className="text-[12px] text-tertiary">
                  {t("prompts.templateHint", { example: "{{topic}}" })}
                </span>
              </label>
              <div className="flex justify-end gap-2">
                <button type="button" className={buttonClass} disabled={saving} onClick={() => setDraft(null)}>{t("common.cancel")}</button>
                <button type="submit" className={primaryClass} disabled={saving || !draft.title.trim() || !draft.body.trim()}>
                  {t("common.save")}
                </button>
              </div>
            </form>
          ) : selected ? (
            <PromptDetail key={selected.id} prompt={selected} onEdit={() => startEditing(selected)}
              onFavorite={() => toggleFavorite(selected)} onDelete={() => setConfirmDelete(true)} />
          ) : (
            <p className="rounded-xl border border-border bg-surface p-6 text-[13px] text-tertiary">
              {t("prompts.select")}
            </p>
          )}
        </div>
      )}
      <ConfirmDialog open={confirmDelete} title={t("prompts.deleteTitle")}
        message={t("prompts.deleteMessage", { title: selected?.title ?? "" })}
        onClose={() => setConfirmDelete(false)} onConfirm={removeSelected} />
    </section>
  );
}

function PromptDetail({ prompt, onEdit, onFavorite, onDelete }: {
  prompt: Prompt;
  onEdit: () => void;
  onFavorite: () => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  const [values, setValues] = useState<Record<string, string>>({});
  const variables = templateVariables(prompt.body);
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
          <button className={cn(buttonClass, prompt.favorite && "text-accent")}
            aria-label={t("prompts.favorite")} title={t("prompts.favorite")} aria-pressed={prompt.favorite} onClick={onFavorite}>
            <Bookmark className={cn("size-4", prompt.favorite && "fill-current")} aria-hidden="true" />
          </button>
          <button className={buttonClass} onClick={onEdit}>
            <Pencil className="size-3.5" aria-hidden="true" /> {t("prompts.edit")}
          </button>
          <button className={buttonClass} aria-label={t("common.delete")} title={t("common.delete")} onClick={onDelete}>
            <Trash2 className="size-3.5" aria-hidden="true" />
          </button>
        </div>
      </div>
      {prompt.tags.length > 0 && (
        <ul className="flex flex-wrap gap-1.5">
          {prompt.tags.map((tag) => (
            <li key={tag} className="max-w-full break-words rounded-full border border-border px-2 py-0.5 text-[11px] text-secondary">
              {tag}
            </li>
          ))}
        </ul>
      )}
      {variables.length > 0 && (
        <fieldset className="grid min-w-0 gap-2">
          <legend className="mb-2 text-[13px] font-medium">{t("prompts.variables")}</legend>
          {variables.map((name) => (
            <label key={name} className="flex min-w-0 flex-col gap-1 break-words text-[12px] text-secondary">
              {name}
              <input className={inputClass} value={Object.prototype.hasOwnProperty.call(values, name) ? values[name] : ""}
                onChange={(event) => setValues({ ...values, [name]: event.target.value })} />
            </label>
          ))}
        </fieldset>
      )}
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-[13px] font-medium">{t("prompts.preview")}</h3>
        <button className={primaryClass} onClick={copy}>
          <Copy className="size-3.5" aria-hidden="true" /> {t("prompts.copy")}
        </button>
      </div>
      <pre className="whitespace-pre-wrap break-words rounded-lg border border-border bg-background p-3 text-[13px] text-primary">
        {output}
      </pre>
    </div>
  );
}
