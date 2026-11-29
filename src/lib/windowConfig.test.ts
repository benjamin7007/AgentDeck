import { describe, expect, it } from "vitest";
import tauriConfRaw from "../../src-tauri/tauri.conf.json?raw";
import tauriDevConfRaw from "../../src-tauri/tauri.dev.conf.json?raw";

interface TauriWindowConfig {
  label?: string;
  decorations?: boolean;
  resizable?: boolean;
  maximizable?: boolean;
  titleBarStyle?: string;
  hiddenTitle?: boolean;
  maxWidth?: number;
  maxHeight?: number;
}

interface TauriConfig {
  app?: {
    windows?: TauriWindowConfig[];
  };
}

describe("macOS native window title bar configuration", () => {
  const prodConfig = JSON.parse(tauriConfRaw) as TauriConfig;
  const devConfig = JSON.parse(tauriDevConfRaw) as TauriConfig;
  const mainWindow = prodConfig.app?.windows?.[0];

  it("uses the native visible title bar so macOS double-click zoom works", () => {
    expect(mainWindow).toBeDefined();
    expect(mainWindow?.decorations).toBe(true);
    expect(mainWindow?.titleBarStyle).toBe("Visible");
    expect(mainWindow?.hiddenTitle).not.toBe(true);
  });

  it("keeps the main window resizable and maximizable without max size caps", () => {
    expect(mainWindow).toBeDefined();
    expect(mainWindow?.resizable).toBe(true);
    expect(mainWindow?.maximizable).not.toBe(false);
    expect(mainWindow?.maxWidth).toBeUndefined();
    expect(mainWindow?.maxHeight).toBeUndefined();
  });

  it("does not override main window title bar settings in dev config", () => {
    expect(devConfig.app?.windows).toBeUndefined();
  });
});
