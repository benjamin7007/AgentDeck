// @vitest-environment jsdom
import { act } from "react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, mount } from "../test-utils/mount";
import { PersonalContext } from "./PersonalContext";
import { contextDraft, emptyContext, type ContextSnapshot } from "../lib/personalContext";
const api = vi.hoisted(() => ({ reviewRepository: vi.fn(), mergePublicationPreview: vi.fn(), snapshot: vi.fn(), save: vi.fn(), review: vi.fn(), preview: vi.fn(), apply: vi.fn(), history: vi.fn(), restore: vi.fn(), publicationPreview: vi.fn(), publish: vi.fn() }));
vi.mock("../lib/personalContext", async (original) => ({ ...await original<typeof import("../lib/personalContext")>(), personalContextApi: api }));
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true, invoke: vi.fn() }));
vi.mock("../lib/tauri", () => ({ gitBackupFetch: vi.fn(), gitBackupSync: vi.fn().mockResolvedValue({}) }));
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));
let data: ContextSnapshot;
let node: HTMLElement;
const button = (key: string) => [...node.querySelectorAll("button")].find(b => b.textContent === key)!;
async function click(key: string) { expect(button(key), key).toBeDefined(); await act(async () => button(key).click()); }
async function render() { await act(async () => { node = mount(<MemoryRouter><PersonalContext /></MemoryRouter>); }); }
function type(label: string, value: string) {
  const input = node.querySelector(`textarea[aria-label="${label}"]`)!;
  expect(input).not.toBeNull();
  act(() => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(input, value); input.dispatchEvent(new Event("input", { bubbles: true })); });
}
beforeEach(() => {
  vi.clearAllMocks(); delete contextDraft.content; delete contextDraft.revision;
  data = structuredClone(emptyContext); data.content = "saved main"; data.revision = "v1";
  data.targets = [{ id: "shared", path: "/fixture/.gemini/GEMINI.md", agents: ["gemini_cli", "antigravity"], revision: "t1", content: "exclusive", shared_content: null, exists: true, linked: false, changed: false, error: null }];
  api.snapshot.mockImplementation(async () => structuredClone(data));
  api.save.mockImplementation(async (_r, text) => ({ ...data, content: text, revision: "v2" }));
  api.preview.mockResolvedValue({ id: "preview1", active_revision: "v1", items: [{ id: "shared", path: data.targets[0].path, agents: data.targets[0].agents, revision: "t1", before_text: "exclusive", after_text: "exclusive\nmanaged", shared_content: "saved main", error: null }] });
  api.apply.mockResolvedValue([{ id: "shared", path: data.targets[0].path, error: null }]);
});
afterEach(cleanup);
it("saves locally without distribution or publication", async () => {
  await render(); type("personalContext.editor", "draft"); await click("personalContext.save");
  expect(api.save).toHaveBeenCalledWith("v1", "draft"); expect(api.apply).not.toHaveBeenCalled(); expect(api.publish).not.toHaveBeenCalled();
});
it("requires a final preview before writing a shared physical target once", async () => {
  await render(); expect(node.querySelectorAll('input[type="checkbox"]').length).toBe(1);
  await act(async () => (node.querySelector('input[type="checkbox"]') as HTMLInputElement).click());
  await click("personalContext.distribute"); expect(api.apply).not.toHaveBeenCalled(); expect(node.textContent).toContain("exclusive");
  await click("personalContext.confirmDistribution"); expect(api.apply).toHaveBeenCalledWith("preview1");
});
it("keeps unsaved text and its original revision through focus, route changes and a stale save", async () => {
  await render(); type("personalContext.editor", "keep my draft"); data = { ...data, revision: "remote-v2", content: "new disk text" };
  await act(async () => window.dispatchEvent(new Event("focus")));
  cleanup(); await render(); expect((node.querySelector('textarea[aria-label="personalContext.editor"]') as HTMLTextAreaElement).value).toBe("keep my draft");
  api.save.mockRejectedValueOnce(new Error("PROFILE_CONFLICT")); await click("personalContext.save");
  expect(api.save).toHaveBeenCalledWith("v1", "keep my draft"); expect(node.textContent).toContain("PROFILE_CONFLICT"); expect(contextDraft.content).toBe("keep my draft");
});
it("requires review confirmation and preserves the main draft when a source changes", async () => {
  data.proposals = [{ id: "p1", kind: "target", source_id: "shared", path: data.targets[0].path, agents: data.targets[0].agents, source_revision: "t2", active_revision: "v1", base_content: "base", source_content: "agent edit", proposed_content: "proposal", error: null }];
  await render(); await click("personalContext.review"); expect(api.review).not.toHaveBeenCalled();
  type("personalContext.reviewEditor", "human final"); api.review.mockRejectedValueOnce(new Error("PROFILE_CONFLICT: source changed")); await click("personalContext.accept");
  expect(api.review).toHaveBeenCalledWith("p1", "accept", "human final"); expect((node.querySelector('textarea[aria-label="personalContext.reviewEditor"]') as HTMLTextAreaElement).value).toBe("human final"); expect(contextDraft.content).toBeUndefined();
});
it("editing a complete-file preview requires a refreshed preview and another confirmation", async () => {
  await render(); await act(async () => (node.querySelector('input[type="checkbox"]') as HTMLInputElement).click()); await click("personalContext.distribute");
  type(data.targets[0].path, "exclusive edited\nmanaged");
  api.preview.mockResolvedValueOnce({ id: "preview2", active_revision: "v1", items: [{ id: "shared", path: data.targets[0].path, agents: data.targets[0].agents, revision: "t1", before_text: "exclusive", after_text: "exclusive edited\nmanaged", shared_content: "saved main", error: null }] });
  await click("personalContext.updatePreview"); expect(api.apply).not.toHaveBeenCalled(); await click("personalContext.confirmDistribution"); expect(api.apply).toHaveBeenCalledWith("preview2");
});
it("allows repairing malformed markers through an editable complete-file preview", async () => {
  data.targets[0].error = "PROFILE_MARKERS: missing end";
  api.preview.mockResolvedValueOnce({ id: "broken", active_revision: "v1", items: [{ id: "shared", path: data.targets[0].path, agents: data.targets[0].agents, revision: "t1", before_text: "broken marker", after_text: "broken marker", shared_content: "saved main", error: "PROFILE_MARKERS" }] });
  await render(); const checkbox = node.querySelector('input[type="checkbox"]') as HTMLInputElement; expect(checkbox.disabled).toBe(false);
  await act(async () => checkbox.click()); await click("personalContext.distribute");
  const textarea = node.querySelector(`textarea[aria-label="${data.targets[0].path}"]`) as HTMLTextAreaElement; expect(textarea.disabled).toBe(false);
  type(data.targets[0].path, "repaired full file"); await click("personalContext.updatePreview"); expect(api.apply).not.toHaveBeenCalled();
});
it("repository adoption only saves locally and does not confirm a shared merge publication", async () => {
  data.proposals = [{ id: "repo", kind: "repository", source_id: "repository-state", path: "/fixture/skills/personal-context/PROFILE.md", agents: [], source_revision: "tip", active_revision: "v1", base_content: "base", source_content: "incoming", proposed_content: "incoming", error: null }];
  api.reviewRepository = vi.fn().mockResolvedValue({ ...data, content: "private local", revision: "v2", proposals: [] });
  await render(); await click("personalContext.review"); type("personalContext.reviewEditor", "private local"); await click("personalContext.accept");
  expect(api.reviewRepository).toHaveBeenCalledWith("repo", "accept", "private local"); expect(api.publish).not.toHaveBeenCalled();
});
it("previews shared merge publication separately with final text and destination", async () => {
  data.repository = { ...data.repository, is_repo: true, remote_url: "https://example.test/backup.git", conflict: true };
  api.mergePublicationPreview = vi.fn().mockResolvedValue({ id: "merge-preview", purpose: "merge", after_text: "saved main", before_text: "remote version", remote_url: data.repository.remote_url, first_publication: false });
  await render(); await click("personalContext.resolvePreview"); expect(api.publish).not.toHaveBeenCalled(); expect(node.textContent).toContain("https://example.test/backup.git"); expect(node.textContent).toContain("saved main");
  api.publish.mockResolvedValue(data); await click("personalContext.confirmPublish"); expect(api.publish).toHaveBeenCalledWith("merge-preview");
});
