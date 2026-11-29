import { beforeEach, expect, it, vi } from "vitest";
const bridge = vi.hoisted(() => ({ desktop: false, invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => bridge.desktop, invoke: bridge.invoke }));
import { personalContextApi as api } from "./personalContext";
beforeEach(() => { bridge.desktop = false; vi.clearAllMocks(); });
it("browser inspection and attempted mutations never invoke the native filesystem bridge", async () => {
  expect((await api.snapshot()).targets).toEqual([]);
  await expect(api.save("missing", "text")).rejects.toThrow("Desktop app required");
  await expect(api.apply("preview")).rejects.toThrow(); await expect(api.publish("publish")).rejects.toThrow();
  expect(bridge.invoke).not.toHaveBeenCalled();
});
