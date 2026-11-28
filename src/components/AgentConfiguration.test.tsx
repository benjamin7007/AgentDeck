// @vitest-environment jsdom
import { act } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AgentConfiguration } from "./AgentConfiguration";
import { cleanup, mount } from "../test-utils/mount";

const { invoke, writeText } = vi.hoisted(() => ({ invoke: vi.fn(), writeText: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({ invoke, isTauri: () => true }));
vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string, options?: { defaultValue?: string }) => options?.defaultValue ?? key }),
}));

const config = {
  root: "/test/agent",
  mcp: [{ name: "Example MCP", path: "/test/agent/mcp.json" }],
  plugins: [],
  extensions: [],
  configs: [],
  rules: [
    { id: "first", name: "First rule", path: "/test/agent/first.md" },
    { id: "second", name: "Second rule", path: "/test/agent/second.md" },
  ],
  warnings: [],
};

function button(container: HTMLElement, label: string) {
  const element = Array.from(container.querySelectorAll("button"))
    .find((item) => item.textContent?.trim() === label || item.textContent?.trim().startsWith(label + " (") || item.getAttribute("aria-label") === label);
  if (!element) throw new Error("Missing button " + label);
  return element;
}

async function click(container: HTMLElement, label: string) {
  await act(async () => button(container, label).click());
}

function edit(container: HTMLElement, content: string) {
  const field = container.querySelector("textarea")!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(field, content);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

beforeEach(() => {
  invoke.mockReset();
  writeText.mockReset();
  invoke.mockImplementation((command: string) => {
    if (command === "get_agent_config") return Promise.resolve(config);
    if (command === "read_agent_rule") return Promise.resolve({ content: "On disk", revision: "1" });
    if (command === "save_agent_rule") return Promise.reject("RULE_CONFLICT");
    return Promise.reject("Unexpected command");
  });
});
afterEach(cleanup);

describe("AgentConfiguration", () => {
  it("restores the draft after leaving and reopening the Agent", async () => {
    const initial = mount(<AgentConfiguration agentKey="opencode" />);
    await act(async () => {});
    await click(initial, "Rules");
    await click(initial, "First rule");
    edit(initial, "Keep while navigating");
    cleanup();

    const reopened = mount(<AgentConfiguration agentKey="opencode" />);
    await act(async () => {});
    expect(reopened.querySelector("textarea")?.value).toBe("Keep while navigating");
    expect(reopened.textContent).toContain("Unsaved changes");
  });
  it("preserves a draft on resource navigation and requires confirmation before switching rules", async () => {
    const container = mount(<AgentConfiguration agentKey="codex" />);
    await act(async () => {});
    await click(container, "Rules");
    await click(container, "First rule");
    edit(container, "My draft");

    await click(container, "MCP servers");
    expect(container.textContent).toContain("Example MCP");
    await click(container, "Rules");
    await click(container, "Second rule");
    expect(container.textContent).toContain("Discard unsaved changes?");
    await click(container, "common.cancel");
    expect(container.querySelector("textarea")?.value).toBe("My draft");
  });

  it("preserves and copies the draft when the file changed on disk", async () => {
    const container = mount(<AgentConfiguration agentKey="claude_code" />);
    await act(async () => {});
    await click(container, "Rules");
    await click(container, "First rule");
    edit(container, "My draft");
    await click(container, "common.save");

    expect(invoke).toHaveBeenCalledWith("save_agent_rule", {
      agentKey: "claude_code", ruleId: "first", content: "My draft", expectedRevision: "1",
    });
    expect(container.textContent).toContain("This rule changed on disk. Your draft is still here.");
    expect(container.querySelector("textarea")?.value).toBe("My draft");
    await click(container, "Copy draft");
    expect(writeText).toHaveBeenCalledWith("My draft");
  });
});
