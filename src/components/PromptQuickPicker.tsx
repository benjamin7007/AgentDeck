import { useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Clipboard, Copy, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { findPrompts, renderPrompt, type Prompt } from "../lib/prompts";
import { loadVault } from "../lib/promptVault";
import { cn } from "../utils";
import { PromptTemplateFields, promptButtonClass as button, promptInputClass as input, promptPrimaryClass as primary } from "./PromptTemplateFields";

interface DesktopStatus {
  shortcut: string;
  shortcutAvailable: boolean;
  pasteAvailable: boolean;
  historyEnabled: boolean;
}

export function PromptQuickPicker() {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const [session, setSession] = useState<"app" | "shortcut" | null>(null);
  const [status, setStatus] = useState<DesktopStatus | null>(null);
  const [prompts, setPrompts] = useState<Prompt[]>([]);
  const [history, setHistory] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<Prompt | null>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [loadError, setLoadError] = useState(false);
  const visible = findPrompts(prompts, query, false);
  const output = selected ? renderPrompt(selected.body, values) : "";
  const canPaste = session === "shortcut" && status?.pasteAvailable;

  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    function open(source: "app" | "shortcut") {
      setQuery("");
      setSelected(null);
      setValues({});
      setStatus(null);
      setLoadError(false);
      setSession(source);

      void loadVault().then(
        ({ prompts }) => { if (!disposed) setPrompts(prompts); },
        () => { if (!disposed) setLoadError(true); },
      );
      void invoke<DesktopStatus>("prompt_desktop_status").then(
        (value) => { if (!disposed) setStatus(value); },
        () => { if (!disposed) setLoadError(true); },
      );
    }
    const fromApp = () => open("app");
    const off = listen("prompt-quick-open", () => { if (!disposed) open("shortcut"); });
    void off.catch(() => {});
    window.addEventListener("prompt-open-picker", fromApp);
    return () => {
      disposed = true;
      window.removeEventListener("prompt-open-picker", fromApp);
      void off.then((unlisten) => unlisten(), () => {});
    };
  }, []);

  useEffect(() => {
    if (!session || !status?.historyEnabled) return;
    let disposed = false;
    const refresh = () => {
      void invoke<string[]>("prompt_desktop_history").then(
        (items) => { if (!disposed) setHistory(items); },
        () => { if (!disposed) setHistory([]); },
      );
    };
    refresh();
    const off = listen("prompt-clipboard-history-change", refresh);
    void off.catch(() => {});
    return () => {
      disposed = true;
      void off.then((unlisten) => unlisten(), () => {});
    };
  }, [session, status?.historyEnabled]);

  const nativeDialog = typeof HTMLDialogElement !== "undefined" && typeof HTMLDialogElement.prototype.showModal === "function";

  useEffect(() => {
    const element = dialog.current;
    if (!session || !element) return;
    if (nativeDialog) {
      if (!element.open) element.showModal();
    } else {
      element.setAttribute("open", "");
    }
    search.current?.focus();
  }, [nativeDialog, session]);

  function close() {
    if (nativeDialog) dialog.current?.close();
    else dialog.current?.removeAttribute("open");
    setSession(null);
  }

  function dismiss() {
    if (busy) return;
    if (session === "shortcut") void invoke("prompt_desktop_dismiss").catch(() => {});
    close();
  }

  async function transferText(text: string, paste: boolean) {
    if (busy || !text) return;
    setBusy(true);
    try {
      if (paste) {
        await invoke("prompt_desktop_paste", { text });
        close();
      } else {
        await writeText(text);
        toast.success(t("prompts.copied"));
      }
    } catch {
      toast.error(t(paste ? "prompts.pasteError" : "prompts.copyError"));
    } finally {
      setBusy(false);
    }
  }

  async function setHistoryEnabled(enabled: boolean) {
    try {
      setStatus(await invoke<DesktopStatus>("prompt_desktop_set_history", { enabled }));
      if (!enabled) setHistory([]);
    } catch {
      toast.error(t("prompts.historyError"));
    }
  }

  async function clearHistory() {
    try {
      await invoke("prompt_desktop_clear_history");
      setHistory([]);
    } catch {
      toast.error(t("prompts.historyError"));
    }
  }

  if (!isTauri()) return null;

  return (
    <>
    {session && !nativeDialog && <div className="fixed inset-0 z-[80] bg-black/60" aria-hidden="true" />}
    <dialog ref={dialog} aria-labelledby="prompt-quick-title" role="dialog" aria-modal="true"
      className={cn("m-auto max-h-[80vh] w-[min(740px,90vw)] overflow-y-auto rounded-xl border border-border bg-surface p-4 text-primary backdrop:bg-black/60",
        !session && "hidden", !nativeDialog && "fixed inset-0 z-[81]")}
      onCancel={(event) => { event.preventDefault(); dismiss(); }}
      onKeyDown={(event) => {
        if (nativeDialog) return;
        if (event.key === "Escape") {
          event.preventDefault();
          dismiss();
        }
        if (event.key !== "Tab") return;
        const controls = event.currentTarget.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled), select:not(:disabled)");
        const first = controls[0];
        const last = controls[controls.length - 1];
        if ((event.shiftKey && event.target === first) || (!event.shiftKey && event.target === last)) {
          event.preventDefault();
          (event.shiftKey ? last : first)?.focus();
        }
      }}>
      <div className="mb-3 flex items-start justify-between gap-3">
        <div>
          <h2 id="prompt-quick-title" className="text-[17px] font-semibold">{t("prompts.quickAccess")}</h2>
          {status && <p className="text-[12px] text-tertiary">
            {status.shortcutAvailable ? status.shortcut : t("prompts.shortcutUnavailable")}
          </p>}
        </div>
        <button className={button} aria-label={t("common.cancel")} onClick={dismiss} disabled={busy}>
          <X className="size-4" aria-hidden="true" />
        </button>
      </div>
      {loadError && <p role="alert" className="mb-3 text-[13px]">{t("prompts.loadError")}</p>}
      <div className="grid gap-4 md:grid-cols-2">
        <div className="min-w-0">
          <input ref={search} className={input} aria-label={t("prompts.search")} placeholder={t("prompts.search")} value={query}
            onChange={(event) => setQuery(event.target.value)} />
          <ul className="mt-2 max-h-48 space-y-1 overflow-auto">
            {visible.map((prompt) => <li key={prompt.id}>
              <button className={button + " w-full !justify-start truncate"} type="button"
                aria-pressed={selected?.id === prompt.id}
                onClick={() => { setSelected(prompt); setValues({}); }}>
                <span className="truncate">{prompt.title}</span>
              </button>
            </li>)}
          </ul>
          {!visible.length && <p className="mt-2 text-[13px] text-tertiary">{t("prompts.noResults")}</p>}
          <div className="mt-4 border-t border-border pt-3">
            <label className="flex items-center gap-2 text-[13px]">
              <input type="checkbox" checked={status?.historyEnabled ?? false} disabled={!status}
                onChange={(event) => void setHistoryEnabled(event.target.checked)} />
              {t("prompts.history")}
            </label>
            <p className="mt-1 text-[12px] text-tertiary">{t("prompts.historyHint")}</p>
            {status?.historyEnabled && <div className="mt-2">
              <button className={button} onClick={clearHistory}>{t("prompts.clearHistory")}</button>
              <ul className="mt-2 max-h-36 space-y-1 overflow-auto">
                {history.filter((text) => text.toLowerCase().includes(query.toLowerCase())).map((text) => <li key={text}>
                  <button className={button + " w-full !justify-start"} disabled={busy} onClick={() => void transferText(text, Boolean(canPaste))}>
                    <Clipboard className="size-4 shrink-0" aria-hidden="true" /><span className="truncate">{text}</span>
                  </button>
                </li>)}
              </ul>
            </div>}
          </div>
        </div>
        {selected && <div className="flex min-w-0 flex-col gap-3">
          <h3 className="break-words text-[14px] font-semibold">{selected.title}</h3>
          <PromptTemplateFields body={selected.body} values={values} label={t("prompts.variables")}
            onChange={(name, value) => setValues((current) => ({ ...current, [name]: value }))} />
          <pre className="max-h-48 overflow-y-auto whitespace-pre-wrap break-words rounded-lg border border-border bg-background p-3 text-[13px]">{output}</pre>
          <div className="flex flex-wrap gap-2">
            {canPaste && <button className={primary} disabled={busy || !output} onClick={() => void transferText(output, true)}>{t("prompts.paste")}</button>}
            <button className={button} disabled={busy || !output} onClick={() => void transferText(output, false)}>
              <Copy className="size-4" aria-hidden="true" /> {t("prompts.copy")}
            </button>
          </div>
          {session === "shortcut" && !canPaste && <p className="text-[12px] text-tertiary">{t("prompts.pasteUnavailable")}</p>}
        </div>}
      </div>
    </dialog>
    </>
  );
}
