import { useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Copy, FileText, FolderOpen, RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { getErrorMessage } from "../lib/error";
import { cn } from "../utils";
import { ConfirmDialog } from "./ConfirmDialog";
import { SegmentedTabs } from "./SegmentedTabs";
import { StatusBanner } from "./StatusBanner";

interface Asset {
  name: string;
  path: string;
  detail?: string;
  enabled?: boolean;
}

interface RuleInfo {
  id: string;
  name: string;
  path: string;
}

interface AgentConfig {
  root: string;
  mcp: Asset[];
  plugins: Asset[];
  extensions: Asset[];
  configs: Asset[];
  rules: RuleInfo[];
  warnings: string[];
}

interface RuleDocument {
  content: string;
  revision: string;
}

type Resource = "mcp" | "plugins" | "extensions" | "configs" | "rules";
type Inventory = { config: AgentConfig } | { error: unknown };
type RuleState =
  | { id: string; phase: "loading" }
  | { id: string; phase: "failed"; error: unknown }
  | { id: string; phase: "ready"; document: RuleDocument; draft: string; conflict: boolean };

type ReadyRule = Extract<RuleState, { phase: "ready" }>;
const draftsByAgent = new Map<string, ReadyRule>();

const emptyClass = "app-panel rounded-xl p-5 text-[13px] text-tertiary";
const secondaryButton = "app-button-secondary disabled:cursor-not-allowed disabled:opacity-50";

export function AgentConfiguration({ agentKey }: { agentKey: string }) {
  const { t } = useTranslation();

  if (!isTauri()) {
    return <p className={emptyClass}>{t("agentConfig.nativeOnly", {
      defaultValue: "Open AgentDeck on desktop to view local agent configuration.",
    })}</p>;
  }

  return <AgentConfigurationPanel key={agentKey} agentKey={agentKey} />;
}

function AgentConfigurationPanel({ agentKey }: { agentKey: string }) {
  const { t } = useTranslation();
  const [inventory, setInventory] = useState<Inventory | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [resource, setResource] = useState<Resource>(() => draftsByAgent.has(agentKey) ? "rules" : "mcp");
  const [rule, setRule] = useState<RuleState | null>(() => draftsByAgent.get(agentKey) ?? null);
  const [confirmRuleId, setConfirmRuleId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const ruleRead = useRef(0);
  const dirty = rule?.phase === "ready" && rule.draft !== rule.document.content;

  useEffect(() => {
    let active = true;
    void invoke<AgentConfig>("get_agent_config", { agentKey }).then(
      (config) => { if (active) setInventory({ config }); },
      (error: unknown) => { if (active) setInventory({ error }); },
    );
    return () => { active = false; };
  }, [agentKey, attempt]);

  function reloadInventory() {
    setInventory(null);
    setAttempt((current) => current + 1);
  }

  function updateDraft(next: ReadyRule) {
    if (next.draft === next.document.content) draftsByAgent.delete(agentKey);
    else draftsByAgent.set(agentKey, next);
    setRule(next);
  }

  async function loadRule(ruleId: string) {
    draftsByAgent.delete(agentKey);
    const read = ++ruleRead.current;
    setRule({ id: ruleId, phase: "loading" });
    try {
      const document = await invoke<RuleDocument>("read_agent_rule", { agentKey, ruleId });
      if (read === ruleRead.current) {
        setRule({ id: ruleId, phase: "ready", document, draft: document.content, conflict: false });
      }
    } catch (error) {
      if (read === ruleRead.current) setRule({ id: ruleId, phase: "failed", error });
    }
  }

  function requestRule(ruleId: string) {
    if (dirty) {
      setConfirmRuleId(ruleId);
    } else {
      void loadRule(ruleId);
    }
  }

  async function saveRule() {
    if (rule?.phase !== "ready" || !dirty || rule.conflict || saving) return;
    setSaving(true);
    try {
      const document = await invoke<RuleDocument>("save_agent_rule", {
        agentKey, ruleId: rule.id, content: rule.draft, expectedRevision: rule.document.revision,
      });
      updateDraft({ ...rule, document, draft: document.content });
      toast.success(t("agentConfig.saved", { defaultValue: "Rule saved" }));
    } catch (error) {
      const message = getErrorMessage(error, "");
      if (message.startsWith("RULE_CONFLICT")) {
        updateDraft({ ...rule, conflict: true });
      } else {
        toast.error(t("agentConfig.saveError", { defaultValue: "Could not save the rule." }), {
          description: message || undefined,
        });
      }
    } finally {
      setSaving(false);
    }
  }

  async function copyDraft() {
    if (rule?.phase !== "ready") return;
    try {
      await writeText(rule.draft);
      toast.success(t("agentConfig.copied", { defaultValue: "Draft copied" }));
    } catch {
      toast.error(t("agentConfig.copyError", { defaultValue: "Could not copy the draft." }));
    }
  }

  if (!inventory) return <p role="status" className={emptyClass}>{t("common.loading")}</p>;

  if ("error" in inventory) {
    return <StatusBanner
      tone="danger"
      title={t("agentConfig.loadError", { defaultValue: "Could not load the agent configuration." })}
      description={getErrorMessage(inventory.error, "")}
      actionLabel={t("common.retry")}
      onAction={reloadInventory}
    />;
  }

  const { config } = inventory;
  const labels: Record<Resource, string> = {
    mcp: t("agentConfig.mcp", { defaultValue: "MCP servers" }),
    plugins: t("agentConfig.plugins", { defaultValue: "Plugins" }),
    extensions: t("agentConfig.extensions", { defaultValue: "Extensions" }),
    configs: t("agentConfig.configs", { defaultValue: "Config files" }),
    rules: t("agentConfig.rules", { defaultValue: "Rules" }),
  };
  const tabs = (Object.keys(labels) as Resource[]).map((key) => ({
    key, label: labels[key] + " (" + config[key].length + ")",
  }));

  const selectedRule = config.rules.find(({ id }) => id === rule?.id);
  const noItems = t("agentConfig.empty", { defaultValue: "No items found." });
  const reload = t("agentConfig.reload", { defaultValue: "Reload from disk" });
  const refresh = t("agentConfig.refresh", { defaultValue: "Refresh configuration" });

  return (
    <section className="flex flex-col gap-4">
      <div className="app-panel flex items-start justify-between gap-3 rounded-xl p-4">
        <div className="min-w-0">
          <h2 className="text-[17px] font-semibold text-primary">
            {t("agentConfig.title", { defaultValue: "Agent configuration" })}
          </h2>
          <p className="mt-2 flex items-start gap-2 text-[13px] text-tertiary">
            <FolderOpen className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
            <code className="break-all" aria-label={t("agentConfig.root", { defaultValue: "Configuration directory" })}>{config.root}</code>
          </p>
        </div>
        <button type="button" className={secondaryButton} onClick={reloadInventory} disabled={saving} aria-label={refresh} title={refresh}>
          <RefreshCw className="size-4" aria-hidden="true" />
        </button>
      </div>
      {config.warnings.length > 0 && (
        <StatusBanner
          compact
          title={t("agentConfig.warnings", { defaultValue: "Some configuration could not be read" })}
          description={config.warnings.join("\n")}
        />
      )}
      <SegmentedTabs tabs={tabs} value={resource} onChange={setResource} />
      <div role="tabpanel" aria-label={labels[resource]}>
        {resource !== "rules" ? (
          <ResourceList assets={config[resource]} empty={noItems} />
        ) : (
          <div className="grid items-start gap-3 lg:grid-cols-[minmax(160px,1fr)_minmax(0,2.5fr)]">
            {config.rules.length === 0 ? <p className={emptyClass}>{noItems}</p> : (
              <ul className="app-panel max-h-80 space-y-1 overflow-y-auto rounded-xl p-2">
                {config.rules.map(({ id, name, path }) => (
                  <li key={id}>
                    <button type="button" aria-pressed={rule?.id === id} disabled={saving}
                      title={path} className={cn(
                        "flex w-full min-w-0 items-center gap-2 rounded-lg px-3 py-2 text-left text-[13px] text-secondary hover:bg-surface-hover",
                        rule?.id === id && "bg-surface-active font-semibold text-primary",
                      )}
                      onClick={() => { if (rule?.id !== id) requestRule(id); }}>
                      <FileText className="size-4 shrink-0" aria-hidden="true" />
                      <span className="truncate">{name}</span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {!rule ? <p className={emptyClass}>{t("agentConfig.chooseRule", { defaultValue: "Select a rule to view or edit it." })}</p>
              : rule.phase === "loading" ? <p role="status" className={emptyClass}>{t("common.loading")}</p>
              : rule.phase === "failed" ? <StatusBanner
                  tone="danger"
                  title={t("agentConfig.ruleLoadError", { defaultValue: "Could not load the rule." })}
                  description={getErrorMessage(rule.error, "")}
                  actionLabel={t("common.retry")}
                  onAction={() => void loadRule(rule.id)}
                />
              : (
                <div className="app-panel min-w-0 space-y-3 rounded-xl p-4">
                  <div>
                    <h3 className="break-words text-[14px] font-semibold text-primary">{selectedRule?.name ?? rule.id}</h3>
                    {selectedRule && <p className="mt-1 break-all font-mono text-[12px] text-tertiary">{selectedRule.path}</p>}
                  </div>
                  {rule.conflict && (
                    <div role="alert">
                      <StatusBanner compact title={t("agentConfig.conflict", {
                        defaultValue: "This rule changed on disk. Your draft is still here.",
                      })} />
                    </div>
                  )}
                  <textarea
                    aria-label={t("agentConfig.ruleContent", { defaultValue: "Rule content" })}
                    className="w-full resize-y rounded-lg border border-border bg-background px-3 py-2 font-mono text-[13px] text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
                    rows={14}
                    spellCheck={false}
                    disabled={saving}
                    value={rule.draft}
                    onChange={(event) => updateDraft({ ...rule, draft: event.target.value })}
                  />
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-[12px] text-tertiary" role="status">
                      {dirty && t("agentConfig.unsaved", { defaultValue: "Unsaved changes" })}
                    </span>
                    <div className="flex flex-wrap gap-2">
                      {dirty && <button type="button" className={secondaryButton} onClick={copyDraft}>
                        <Copy className="size-4" aria-hidden="true" />
                        {t("agentConfig.copyDraft", { defaultValue: "Copy draft" })}
                      </button>}
                      <button type="button" className={secondaryButton} disabled={saving} onClick={() => requestRule(rule.id)}>
                        {reload}
                      </button>
                      <button type="button" className="app-button-primary disabled:cursor-not-allowed disabled:opacity-50"
                        disabled={!dirty || saving || rule.conflict} onClick={saveRule}>
                        {saving ? t("common.loading") : t("common.save")}
                      </button>
                    </div>
                  </div>
                </div>
              )}
          </div>
        )}
      </div>
      <ConfirmDialog
        open={confirmRuleId !== null}
        title={t("agentConfig.discardTitle", { defaultValue: "Discard unsaved changes?" })}
        message={t("agentConfig.discardMessage", { defaultValue: "Your unsaved rule edits will be lost." })}
        confirmLabel={t("agentConfig.discard", { defaultValue: "Discard changes" })}
        onClose={() => setConfirmRuleId(null)}
        onConfirm={async () => { if (confirmRuleId !== null) await loadRule(confirmRuleId); }}
      />
    </section>
  );
}

function ResourceList({ assets, empty }: { assets: Asset[]; empty: string }) {
  const { t } = useTranslation();
  if (!assets.length) return <p className={emptyClass}>{empty}</p>;

  return (
    <ul className="app-panel divide-y divide-border rounded-xl px-4">
      {assets.map(({ name, path, detail, enabled }, index) => (
        <li key={path + ":" + name + ":" + index} className="flex items-start justify-between gap-4 py-3">
          <div className="min-w-0">
            <h3 className="break-words text-[14px] font-semibold text-primary">{name}</h3>
            <p className="mt-1 break-all font-mono text-[12px] text-tertiary">{path}</p>
            {detail && <p className="mt-1 break-words text-[13px] text-secondary">{detail}</p>}
          </div>
          {typeof enabled === "boolean" && (
            <span className={cn("shrink-0 rounded-full px-2.5 py-1 text-[12px]",
              enabled ? "bg-accent-bg text-accent" : "bg-surface-active text-tertiary")}>
              {enabled ? t("agentConfig.enabled", { defaultValue: "Enabled" }) : t("agentConfig.disabled", { defaultValue: "Disabled" })}
            </span>
          )}
        </li>
      ))}
    </ul>
  );
}
