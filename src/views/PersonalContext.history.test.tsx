// @vitest-environment jsdom
import { act } from "react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import { mount, cleanup } from "../test-utils/mount";
import { PersonalContext } from "./PersonalContext";
import { emptyContext } from "../lib/personalContext";
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true }));
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));
vi.mock("../lib/personalContext", async original => ({ ...await original<typeof import("../lib/personalContext")>(), personalContextApi: {
 snapshot: async () => emptyContext, history: async () => [{ id: 1, action: "edit", before_text: "", after_text: "old context", source: "local", created_at: 1795946400000 }],
 targetBackups: async () => [{ id: "backup", path: "/fixture/AGENTS.md", status: "done" }],
 targetRestorePreview: async () => ({ id: "restore", active_revision: "missing", items: [{ id: "target", path: "/fixture/AGENTS.md", revision: "t1", before_text: "managed", after_text: "original", error: null }] }),
} }));
afterEach(cleanup);
it("shows millisecond history dates and previews whole original file restoration", async () => {
 let node!: HTMLElement; await act(async () => { node = mount(<MemoryRouter><PersonalContext /></MemoryRouter>); });
 const button = (key: string) => [...node.querySelectorAll("button")].find(b => b.textContent === key)!;
 await act(async () => button("personalContext.history").click()); expect(node.textContent).toContain("2026");
 await act(async () => button("personalContext.targetRestore").click()); expect(node.textContent).toContain("original"); expect(node.querySelector('textarea[aria-label="/fixture/AGENTS.md"]')?.hasAttribute("disabled")).toBe(true);
});
