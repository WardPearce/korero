import { t } from "#lib/i18n";
import { Capacitor } from "@capacitor/core";

type DesktopEvent = "korero:socket" | "korero:shortcut" | "korero:capture-sources" | "korero:capture-previews" | "korero:window-state" | "korero:fullscreen-pointer" | "korero:popup-state" | "korero:update-state";

/** `attention` flashes the taskbar entry (or bounces the dock) while the window is unfocused. */
type WindowControl = "minimize" | "maximize" | "close" | "attention" | "focus";
/** A clipboard command run on the focused field. */
export type EditAction = "cut" | "copy" | "paste";
export type PopupControl = "minimize" | "maximize" | "close";

interface DesktopBridge {
  applicationAudio?: boolean;
  platform?: string;
  /** Screen audio must be echo cancelled because the OS cannot exclude Korero's playback from loopback capture. */
  screenAudioEchoCancellation?: boolean;
  invoke<T>(command: string, args: Record<string, unknown>): Promise<T>;
  listen<T>(event: DesktopEvent, callback: (payload: T) => void): () => void;
  chooseCapture(id: string, sourceId: string | null): Promise<void>;
  windowControl(action: WindowControl): void;
  editAction?(action: EditAction): void;
  popupControl?(name: string, action: PopupControl): void;
  isWindowMaximized(): Promise<boolean>;
  setNativeTitleBar(enabled: boolean): Promise<void>;
  getOpenAtLogin(): Promise<boolean>;
  setOpenAtLogin(enabled: boolean): Promise<void>;
}

export interface DesktopUpdateState {
  supported: boolean;
  version: string;
  automatic: boolean;
  status: "idle" | "checking" | "current" | "available" | "downloading" | "ready" | "installing"
    | "checkFailed" | "downloadFailed" | "installFailed";
  availableVersion: string | null;
  prompt: boolean;
}

export interface CaptureSource {
  id: string;
  name: string;
  kind: "screen" | "window";
  thumbnail: string | null;
  icon: string | null;
}

export interface CaptureRequest {
  id: string;
  /** Whether thumbnails and icons will follow in a `korero:capture-previews` event. */
  previews: boolean;
  sources: CaptureSource[];
}

export interface CapturePreviews {
  id: string;
  sources: CaptureSource[];
}

function desktop() {
  return typeof window === "undefined" ? undefined
    : (window as Window & { koreroDesktop?: DesktopBridge }).koreroDesktop;
}

export function desktopApp() {
  return Boolean(desktop());
}

export function supportsApplicationAudio() {
  return desktop()?.applicationAudio === true && typeof AudioWorkletNode === "function";
}

export function mobileApp() {
  return Capacitor.isNativePlatform();
}

export function voiceApp() {
  return desktopApp() || (mobileApp() && typeof RTCPeerConnection === "function" && Boolean(navigator.mediaDevices?.getUserMedia));
}

export function call<T = void>(command: string, args: Record<string, unknown> = {}) {
  const bridge = desktop();
  if (bridge) return bridge.invoke<T>(command, args);
  return Promise.reject(new Error(t("errors.desktopRequired")));
}

let voiceActive = false;

/** Tells the desktop app whether a voice call is active, so it stops throttling the window in the background. */
export function reportVoiceActive(active: boolean) {
  if (!desktopApp() || active === voiceActive) return;
  voiceActive = active;
  void call("voice_active", { active }).catch(() => { voiceActive = !active; });
}

export async function watchDesktop<T>(event: DesktopEvent, callback: (payload: T) => void) {
  const bridge = desktop();
  if (!bridge) throw new Error(t("errors.desktopRequired"));
  return bridge.listen(event, callback);
}

export function watchDesktopUpdates(receive: (state: DesktopUpdateState) => void, onError?: () => void) {
  const bridge = desktop();
  if (!bridge) return;
  let active = true;
  let receivedEvent = false;
  const stop = bridge.listen<DesktopUpdateState>("korero:update-state", (state) => {
    receivedEvent = true;
    receive(state);
  });
  void bridge.invoke<DesktopUpdateState>("update_state", {}).then((state) => {
    if (active && !receivedEvent) receive(state);
  }).catch(() => { if (active && !receivedEvent) onError?.(); });
  return () => { active = false; stop(); };
}

export function chooseCapture(id: string, sourceId: string | null) {
  const bridge = desktop();
  if (bridge) return bridge.chooseCapture(id, sourceId);
  return Promise.reject(new Error(t("errors.desktopRequired")));
}

/** The Electron process platform (`win32`, `linux`, `darwin`), or undefined outside the desktop app. */
export function desktopPlatform() {
  return desktop()?.platform;
}

export function supportsScreenSourceAudio() {
  return desktopPlatform() !== "linux";
}

export function screenAudioNeedsEchoCancellation() {
  return desktop()?.screenAudioEchoCancellation === true;
}

/** Whether the desktop window uses a custom frameless title bar (Windows and Linux only). */
export function framelessDesktopWindow() {
  const platform = desktopPlatform();
  return platform === "win32" || platform === "linux";
}

export function windowControl(action: WindowControl) {
  desktop()?.windowControl(action);
}

/** Runs a clipboard command on the focused field through the desktop app; returns false outside it. */
export function desktopEditAction(action: EditAction) {
  const bridge = desktop();
  if (!bridge?.editAction) return false;
  bridge.editAction(action);
  return true;
}

export function isWindowMaximized() {
  return desktop()?.isWindowMaximized() ?? Promise.resolve(false);
}

export function watchWindowState(callback: (state: { maximized: boolean }) => void) {
  const bridge = desktop();
  if (!bridge) throw new Error(t("errors.desktopRequired"));
  return bridge.listen("korero:window-state", callback);
}

/** Drives a screen share pop-up window, named as it was opened, from its custom title bar. */
export function popupControl(name: string, action: PopupControl) {
  desktop()?.popupControl?.(name, action);
}

export function watchPopupState(callback: (state: { name: string; maximized: boolean }) => void) {
  const bridge = desktop();
  if (!bridge) return () => {};
  return bridge.listen("korero:popup-state", callback);
}

export function setNativeTitleBar(enabled: boolean, preferencesRestored = true) {
  // Device defaults are available before hosted-account preferences. Do not recreate the window
  // for that transient value, since each new renderer would otherwise request the opposite frame.
  if (!preferencesRestored) return Promise.resolve();
  return desktop()?.setNativeTitleBar(enabled) ?? Promise.resolve();
}

export function getOpenAtLogin() {
  return desktop()?.getOpenAtLogin() ?? Promise.resolve(false);
}

export function setOpenAtLogin(enabled: boolean) {
  return desktop()?.setOpenAtLogin(enabled) ?? Promise.resolve();
}
