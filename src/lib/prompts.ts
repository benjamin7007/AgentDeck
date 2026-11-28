export interface Prompt {
  id: string;
  title: string;
  body: string;
  tags: string[];
  favorite: boolean;
}

export const PROMPT_STORAGE_KEY = "agentdeck.prompts.v1";
const variablePattern = /\{\{\s*([\p{L}\p{M}\p{N}_.-]+)\s*\}\}/gu;

export function templateVariables(body: string): string[] {
  return [...new Set(Array.from(body.matchAll(variablePattern), (match) => match[1]))];
}

export function renderPrompt(body: string, values: Record<string, string>): string {
  return body.replace(variablePattern, (placeholder, name: string) =>
    Object.prototype.hasOwnProperty.call(values, name) ? values[name] || placeholder : placeholder,
  );
}

export function findPrompts(prompts: Prompt[], query: string, favoritesOnly: boolean): Prompt[] {
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return prompts.filter((prompt) => {
    if (favoritesOnly && !prompt.favorite) return false;
    const text = [prompt.title, prompt.body, ...prompt.tags].join(" ").toLowerCase();
    return terms.every((term) => text.includes(term));
  });
}

function isPrompt(value: unknown): value is Prompt {
  if (typeof value !== "object" || value === null) return false;
  const prompt = value as Partial<Prompt>;
  return typeof prompt.id === "string" && typeof prompt.title === "string" &&
    typeof prompt.body === "string" && typeof prompt.favorite === "boolean" &&
    Array.isArray(prompt.tags) && prompt.tags.every((tag) => typeof tag === "string");
}

export function loadPrompts(storage: Pick<Storage, "getItem">): Prompt[] {
  const raw = storage.getItem(PROMPT_STORAGE_KEY);
  if (raw === null) return [];
  const entries: unknown = JSON.parse(raw);
  if (!Array.isArray(entries) || !entries.every(isPrompt) ||
      new Set(entries.map((entry) => entry.id)).size !== entries.length) {
    throw new Error("Invalid prompt library");
  }
  return entries;
}

export function savePrompts(storage: Pick<Storage, "setItem">, prompts: Prompt[]): void {
  storage.setItem(PROMPT_STORAGE_KEY, JSON.stringify(prompts));
}
