import { describe, expect, it } from "vitest";
import { findPrompts, loadPrompts, renderPrompt, savePrompts, templateFields, templateVariables } from "./prompts";

const prompt = { id: "1", title: "Review", body: "Review {{file}}", tags: ["Code"], favorite: true };

describe("prompt library", () => {
  it("keeps one field per variable in order of appearance", () => {
    expect(templateVariables("{{topic}} {{ user.name }} {{topic}} {{bad value}}"))
      .toEqual(["topic", "user.name"]);
    expect(renderPrompt("{{topic}} {{missing}} {{topic}}", { topic: "$1 {{other}}" }))
      .toBe("$1 {{other}} {{missing}} $1 {{other}}");
    expect(renderPrompt("{{toString}} {{empty}}", { empty: "" })).toBe("{{toString}} {{empty}}");
  });

  it("merges repeated declarations and resolves defaults and choices", () => {
    const body = "{{audience}} / {{audience: engineers}} / {{语气: 友好 | 正式 | 友好}} / {{required}}";
    expect(templateFields(body)).toEqual([
      { name: "audience", defaultValue: "engineers", choices: [] },
      { name: "语气", defaultValue: "友好", choices: ["友好", "正式"] },
      { name: "required", defaultValue: "", choices: [] },
    ]);
    expect(renderPrompt(body, { 语气: "正式" }))
      .toBe("engineers / engineers / 正式 / {{required}}");
  });

  it("supports localized template names", () => {
    expect(templateVariables("审查 {{文件}}，使用 {{語言}}。")).toEqual(["文件", "語言"]);
    expect(renderPrompt("审查 {{文件}}，使用 {{語言}}。", { 文件: "App.tsx", 語言: "中文" }))
      .toBe("审查 App.tsx，使用 中文。");
  });

  it("matches tags and text and filters favorites", () => {
    expect(findPrompts([prompt, { ...prompt, id: "2", favorite: false }], "CODE file", true))
      .toEqual([prompt]);
  });

  it("persists entries and rejects invalid stored data without overwriting it", () => {
    const values = new Map<string, string>();
    const storage = {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => { values.set(key, value); },
    };
    expect(loadPrompts(storage)).toEqual([]);
    savePrompts(storage, [prompt]);
    expect(loadPrompts(storage)).toEqual([prompt]);
    const [key] = values.keys();
    values.set(key, "[{}]");
    expect(() => loadPrompts(storage)).toThrow();
    expect(values.get(key)).toBe("[{}]");
  });
});
