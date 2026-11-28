import { useEffect, useState } from "react";
import { History } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  getSkillHistoryEntry,
  listSkillHistory,
  readSkillFile,
  restoreSkillHistory,
  type SkillHistoryEntry,
  type SkillHistorySummary,
} from "../lib/tauri";
import { getErrorMessage } from "../lib/error";
import { cn } from "../utils";
import { ConfirmDialog } from "./ConfirmDialog";
import { DetailEmptyPaper, DetailPaper } from "./DetailPaper";
import { DocumentDiffViewer } from "./DocumentDiffViewer";
import { StatusBanner } from "./StatusBanner";

export function SkillHistory({ skillId, onRestored }: { skillId: string; onRestored: () => void }) {
  const { t, i18n } = useTranslation();
  const [rows, setRows] = useState<SkillHistorySummary[]>();
  const [listFailed, setListFailed] = useState(false);
  const [listVersion, setListVersion] = useState(0);
  const [selectedId, setSelectedId] = useState<number>();

  useEffect(() => {
    let active = true;
    listSkillHistory(skillId).then(
      (items) => {
        if (!active) return;
        setRows(items);
        setListFailed(false);
      },
      () => { if (active) setListFailed(true); },
    );
    return () => { active = false; };
  }, [skillId, listVersion]);

  if (listFailed) {
    return <DetailPaper>
      <StatusBanner tone="danger" title={t("mySkills.history.loadError")} />
      <button type="button" className="app-button-secondary mt-3" onClick={() => {
        setListFailed(false);
        setListVersion((version) => version + 1);
      }}>{t("mySkills.history.reload")}</button>
    </DetailPaper>;
  }
  if (!rows) return <DetailEmptyPaper loading text={t("common.loading")} />;
  if (rows.length === 0) return <DetailEmptyPaper icon={History} text={t("mySkills.history.empty")} />;

  const dateFormat = new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium", timeStyle: "short" });
  const selected = rows.find((row) => row.id === selectedId);
  return (
    <div className="space-y-4">
      <DetailPaper>
        <ul className="max-h-56 divide-y divide-border overflow-auto" aria-label={t("mySkills.docTabs.history")}>
          {rows.map((row) => (
            <li key={row.id}>
              <button
                type="button"
                aria-pressed={row.id === selectedId}
                className={cn(
                  "flex w-full flex-wrap items-center gap-x-3 gap-y-1 rounded-md px-3 py-2 text-left hover:bg-surface-hover",
                  row.id === selectedId && "bg-surface-hover",
                )}
                onClick={() => setSelectedId(row.id)}
              >
                <span className="min-w-0 flex-1 break-all font-mono text-[13px] text-primary">{row.relative_path}</span>
                <span className="text-[12px] text-secondary">
                  {t(row.action === "restore" ? "mySkills.history.restored" : "mySkills.history.edited")}
                </span>
                <time className="text-[12px] text-tertiary" dateTime={new Date(row.created_at).toISOString()}>
                  {dateFormat.format(row.created_at)}
                </time>
              </button>
            </li>
          ))}
        </ul>
      </DetailPaper>
      {selected && <SkillHistoryChange key={selected.id} skillId={skillId} change={selected} onRestored={() => {
        setListVersion((version) => version + 1);
        onRestored();
      }} />}
    </div>
  );
}

function SkillHistoryChange({ skillId, change, onRestored }: {
  skillId: string;
  change: SkillHistorySummary;
  onRestored: () => void;
}) {
  const { t } = useTranslation();
  const [entry, setEntry] = useState<SkillHistoryEntry>();
  const [currentText, setCurrentText] = useState<string | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [conflict, setConflict] = useState(false);
  const [loadVersion, setLoadVersion] = useState(0);
  const [restoreAfter, setRestoreAfter] = useState<boolean | null>(null);

  useEffect(() => {
    let active = true;
    Promise.all([
      getSkillHistoryEntry(skillId, change.id),
      readSkillFile(skillId, change.relative_path).catch(() => null),
    ]).then(
      ([version, file]) => {
        if (!active) return;
        setEntry(version);
        setCurrentText(file?.text ?? null);
        setConflict(false);
        setLoadFailed(false);
      },
      () => { if (active) setLoadFailed(true); },
    );
    return () => { active = false; };
  }, [skillId, change.id, change.relative_path, loadVersion]);

  function reload() {
    setLoadFailed(false);
    setEntry(undefined);
    setLoadVersion((version) => version + 1);
  }

  async function restore() {
    if (restoreAfter === null || currentText === null) return;
    try {
      const content = await restoreSkillHistory(skillId, change.id, restoreAfter, currentText);
      setCurrentText(content.text);
      toast.success(t("mySkills.history.restoreSuccess"));
      onRestored();
    } catch (error) {
      const message = getErrorMessage(error, "");
      if (message.startsWith("SKILL_FILE_CONFLICT")) {
        setConflict(true);
      } else {
        toast.error(t("mySkills.history.restoreError"), { description: message || undefined });
      }
    }
  }

  if (loadFailed) return <DetailPaper>
    <StatusBanner tone="danger" title={t("mySkills.history.loadError")} />
    <button type="button" className="app-button-secondary mt-3" onClick={reload}>{t("mySkills.history.reload")}</button>
  </DetailPaper>;
  if (!entry) return <DetailEmptyPaper loading text={t("common.loading")} />;

  return (
    <DetailPaper>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <h3 className="min-w-0 break-all font-mono text-[13px] font-semibold text-primary">{entry.relative_path}</h3>
        <div className="flex flex-wrap gap-2">
          <button type="button" className="app-button-secondary"
            disabled={conflict || currentText === null || currentText === entry.before_text}
            onClick={() => setRestoreAfter(false)}>{t("mySkills.history.restoreBefore")}</button>
          <button type="button" className="app-button-secondary"
            disabled={conflict || currentText === null || currentText === entry.after_text}
            onClick={() => setRestoreAfter(true)}>{t("mySkills.history.restoreAfter")}</button>
        </div>
      </div>
      {(conflict || currentText === null) && (
        <div className="mb-4">
          <StatusBanner
            title={t(conflict ? "mySkills.history.conflict" : "mySkills.history.fileUnavailable")}
            actionLabel={t("mySkills.history.reload")}
            onAction={reload}
          />
        </div>
      )}
      <DocumentDiffViewer original={entry.before_text} updated={entry.after_text} />
      <ConfirmDialog
        open={restoreAfter !== null}
        title={t("mySkills.history.confirmTitle")}
        message={t("mySkills.history.confirmMessage", { path: entry.relative_path })}
        confirmLabel={t("mySkills.history.confirm")}
        tone="warning"
        lockWhileRunning
        onClose={() => setRestoreAfter(null)}
        onConfirm={restore}
      />
    </DetailPaper>
  );
}
