import { invoke, isTauri } from "@tauri-apps/api/core";
import { isPrompt, loadPrompts, type Prompt } from "./prompts";

export interface PromptVault {
  prompts: Prompt[];
  trash: Prompt[];
  folders: string[];
}

export const BROWSER_VAULT_KEY = "agentdeck.prompt-vault.v2";
const MIGRATED_KEY = "agentdeck.prompt-vault.imported";
export const emptyVault: PromptVault = { prompts: [], trash: [], folders: [] };

export function readBrowserVault(): PromptVault {
  const raw = localStorage.getItem(BROWSER_VAULT_KEY);
  if (raw === null) return { ...emptyVault, prompts: loadPrompts(localStorage) };
  const vault = JSON.parse(raw) as Partial<PromptVault> | null;
  if (!vault || !Array.isArray(vault.prompts) || !vault.prompts.every(isPrompt) ||
      !Array.isArray(vault.trash) || !vault.trash.every(isPrompt) ||
      !Array.isArray(vault.folders) || !vault.folders.every((folder) => typeof folder === "string")) {
    throw new Error("Invalid prompt library");
  }
  return vault as PromptVault;
}

export async function loadVault(): Promise<PromptVault> {
  if (!isTauri()) return readBrowserVault();
  const legacy = readLegacyPrompts();
  if (legacy.length) {
    const snapshot = await invoke<PromptVault>("prompt_vault_import", { prompts: legacy });
    try { localStorage.setItem(MIGRATED_KEY, "1"); } catch { /* Import is idempotent. */ }
    return snapshot;
  }
  return invoke("prompt_vault_list");
}

function readLegacyPrompts(): Prompt[] {
  try {
    return localStorage.getItem(MIGRATED_KEY) === "1" ? [] : loadPrompts(localStorage);
  } catch {
    // Leave the original data in place and keep the Markdown library accessible.
    return [];
  }
}

export type VaultChange =
  | { type: "save"; prompt: Prompt; original?: Prompt }
  | { type: "set_favorite"; id: string; favorite: boolean }
  | { type: "create_folder"; folder: string }
  | { type: "trash" | "restore" | "delete"; id: string };

function changeBrowserVault(change: VaultChange): PromptVault {
  const vault = readBrowserVault();
  switch (change.type) {
    case "save": {
      const index = vault.prompts.findIndex(({ id }) => id === change.prompt.id);
      if (index === -1) {
        if (change.original) throw new Error("Prompt no longer exists");
        vault.prompts.unshift(change.prompt);
      } else {
        const current = vault.prompts[index];
        const original = change.original;
        if (original && (original.title !== current.title || original.body !== current.body ||
          (original.folder ?? "") !== (current.folder ?? "") ||
          JSON.stringify(original.tags) !== JSON.stringify(current.tags))) {
          throw new Error("This prompt changed outside the editor. Reload it before saving.");
        }
        vault.prompts[index] = { ...change.prompt, favorite: current.favorite };
      }
      break;
    }
    case "set_favorite":
      vault.prompts = vault.prompts.map((prompt) => prompt.id === change.id
        ? { ...prompt, favorite: change.favorite }
        : prompt);
      break;
    case "create_folder": {
      const parts = change.folder.split("/");
      vault.folders = [...new Set([...vault.folders, ...parts.map((_, index) => parts.slice(0, index + 1).join("/"))])].sort();
      break;
    }
    case "trash": {
      const index = vault.prompts.findIndex(({ id }) => id === change.id);
      if (index >= 0) vault.trash.unshift(...vault.prompts.splice(index, 1));
      break;
    }
    case "restore": {
      const index = vault.trash.findIndex(({ id }) => id === change.id);
      if (index >= 0) vault.prompts.unshift(...vault.trash.splice(index, 1));
      break;
    }
    case "delete":
      vault.trash = vault.trash.filter(({ id }) => id !== change.id);
      break;
  }
  localStorage.setItem(BROWSER_VAULT_KEY, JSON.stringify(vault));
  return vault;
}

export async function changeVault(change: VaultChange): Promise<PromptVault> {
  if (isTauri()) {
    const { type, ...args } = change;
    return invoke("prompt_vault_" + type, args);
  }
  const apply = () => changeBrowserVault(change);
  return navigator.locks ? navigator.locks.request(BROWSER_VAULT_KEY, apply) : apply();
}
