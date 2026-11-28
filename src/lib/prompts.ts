export interface Prompt {
  id: string;
  title: string;
  body: string;
  tags: string[];
  favorite: boolean;
  folder?: string;
}

export interface TemplateField {
  name: string;
  defaultValue: string;
  choices: string[];
}

export const PROMPT_STORAGE_KEY = "agentdeck.prompts.v1";
const variablePattern = /\{\{\s*([\p{L}\p{M}\p{N}_.-]+)[ \t]*(?::([^{}\r\n]*))?\s*\}\}/gu;

export function templateFields(body: string): TemplateField[] {
  const fields = new Map<string, TemplateField>();
  for (const [, name, declaration] of body.matchAll(variablePattern)) {
    const previous = fields.get(name);
    if (previous?.defaultValue) continue;
    const values = [...new Set((declaration ?? "").split("|").map((value) => value.trim()).filter(Boolean))];
    fields.set(name, {
      name,
      defaultValue: values[0] ?? "",
      choices: values.length > 1 ? values : [],
    });
  }
  return [...fields.values()];
}

export function templateVariables(body: string): string[] {
  return templateFields(body).map(({ name }) => name);
}

export function renderPrompt(body: string, values: Record<string, string>): string {
  const defaults = new Map(templateFields(body).map(({ name, defaultValue }) => [name, defaultValue]));
  return body.replace(variablePattern, (placeholder, name: string) => {
    const value = Object.prototype.hasOwnProperty.call(values, name) ? values[name] : undefined;
    return value || defaults.get(name) || placeholder;
  });
}

export function findPrompts(prompts: Prompt[], query: string, favoritesOnly: boolean): Prompt[] {
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return prompts.filter((prompt) => {
    if (favoritesOnly && !prompt.favorite) return false;
    const text = [prompt.title, prompt.body, ...prompt.tags].join(" ").toLowerCase();
    return terms.every((term) => text.includes(term));
  });
}

export function isPrompt(value: unknown): value is Prompt {
  if (typeof value !== "object" || value === null) return false;
  const prompt = value as Partial<Prompt>;
  return typeof prompt.id === "string" && typeof prompt.title === "string" &&
    typeof prompt.body === "string" && typeof prompt.favorite === "boolean" &&
    (prompt.folder === undefined || typeof prompt.folder === "string") &&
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
