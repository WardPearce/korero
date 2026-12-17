import { invoke, isTauri, type InvokeArgs } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Platform = "linux" | "windows" | "macos" | "android" | "ios";

export function tauriPlatform() {
  if (typeof window === "undefined" || !isTauri()) return;
  return (window as Window & { __KORERO_PLATFORM__?: Platform }).__KORERO_PLATFORM__;
}

export function tauriApp() {
  return typeof window !== "undefined" && isTauri();
}

export function tauriDesktopApp() {
  const platform = tauriPlatform();
  return platform === "linux" || platform === "windows" || platform === "macos";
}

export function invokeHost<T>(command: string, args?: InvokeArgs, headers?: Record<string, string>) {
  return invoke<T>(command, args, headers ? { headers } : undefined);
}

export function listenHost<T>(event: string, callback: (value: T) => void) {
  return listen<T>(event, ({ payload }) => callback(payload));
}

/** Subscribes immediately and cleans up even when a view unmounts before Tauri replies. */
export function subscribeHost<T>(event: string, callback: (value: T) => void) {
  let active = true;
  const pending = listenHost<T>(event, (value) => { if (active) callback(value); });
  void pending.catch(() => {});
  return () => {
    active = false;
    void pending.then((stop) => stop(), () => {});
  };
}
