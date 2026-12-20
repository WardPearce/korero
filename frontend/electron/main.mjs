import { app, BrowserWindow, desktopCapturer, ipcMain, net, protocol, session, shell } from "electron";
import { mkdir, readFile, stat, writeFile } from "node:fs/promises";
import { isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { ApplicationAudio } from "./application-audio.mjs";
import { getOpenAtLogin, setOpenAtLogin } from "./autostart.mjs";
import { Desktop } from "./desktop.mjs";
import { createUpdater } from "./updater.mjs";

const directory = fileURLToPath(new URL(".", import.meta.url));
const dist = resolve(directory, "../dist");
// Ship the enhanced noise suppression model in the desktop app.
const suppressionModel = new URL("./vendor/fastenhancer/fastenhancer_b.onnx", import.meta.url);
const development = !app.isPackaged && process.argv.includes("--dev");
const appUrl = development ? "http://127.0.0.1:1420/" : "korero://app/";
const devProfile = development ? (process.env.KORERO_DEV_PROFILE || process.argv.find((a) => a.startsWith("--profile="))?.slice("--profile=".length) || process.argv[process.argv.indexOf("--profile") + 1]) : undefined;
if (development) {
  const suffix = devProfile ? ` - ${devProfile}` : "";
  app.setPath("userData", join(app.getPath("appData"), `Korero.chat Dev${suffix}`));
}
const devMultiInstance = development && !!devProfile;
let window;
let desktop;
let quitting = false;
let pendingCommands = 0;
let nativeTitleBar = false;
// Bounds to restore while recreating the window to switch between native and custom title bars.
let restore;
// Call and screen share pop-ups, keyed by the frame name the app opened them with.
const popups = new Map();
const callPopupName = "korero-call";
const isAppPopup = (name) => name === callPopupName || /^korero-screen-(?:share|grid)-[\da-f-]{36}$/.test(name);
const applicationAudio = new ApplicationAudio(() => app.getAppMetrics().map(({ pid }) => pid));

protocol.registerSchemesAsPrivileged([{
  scheme: "korero",
  privileges: { standard: true, secure: true, supportFetchAPI: true, corsEnabled: true, stream: true },
}]);

function isAppPage(url) {
  const page = URL.parse(url ?? "");
  const expected = new URL(appUrl);
  return page?.protocol === expected.protocol && page.host === expected.host && !page.username && !page.password;
}

async function serveApp(request) {
  if (!isAppPage(request.url) || request.method !== "GET") return new Response(null, { status: 404 });
  const url = new URL(request.url);
  let path;
  try {
    path = resolve(dist, "." + decodeURIComponent(url.pathname));
    const local = relative(dist, path);
    if (local.startsWith("..") || isAbsolute(local)) return new Response(null, { status: 404 });
    if ((await stat(path)).isFile()) return net.fetch(pathToFileURL(path).href);
  } catch {}
  return request.headers.get("accept")?.includes("text/html")
    ? net.fetch(pathToFileURL(join(dist, "index.html")).href)
    : new Response(null, { status: 404 });
}

const hostedAccountActions = new Set(["register", "login", "update", "delete", "recovery/setup", "recovery/read", "recovery/reset"]);
const hostedAccountSizeLimit = 4 * 1024 * 1024;

// Account providers are third-party servers, and a missing CORS header must not stop the desktop app from
// signing in or syncing. Requests go from the main process instead, where CORS does not apply. Certificates
// are still verified, only HTTPS origins are reached, and redirects are refused like the browser path does.
async function hostedAccountRequest(args) {
  const { origin, action, body } = args;
  const url = typeof origin === "string" ? URL.parse(origin) : null;
  if (!url || url.protocol !== "https:" || url.username || url.password || url.origin !== origin ||
      typeof action !== "string" || !hostedAccountActions.has(action) ||
      typeof body !== "string" || body.length > hostedAccountSizeLimit) {
    throw new Error("Invalid hosted account request.");
  }
  const response = await net.fetch(`${origin}/api/v1/hosted-account/${action}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body,
    credentials: "omit",
    redirect: "error",
    cache: "no-store",
    signal: AbortSignal.timeout(10000),
  });
  const text = await response.text();
  if (text.length > hostedAccountSizeLimit) throw new Error("Hosted account response is too large.");
  return { status: response.status, body: text };
}

function sendToWindow(event, payload) {
  const contents = window?.webContents;
  if (!contents || contents.isDestroyed()) return;
  contents.send(event, payload);
}

const pendingCaptures = new Map();

function captureThumbnail(image) {
  return image && !image.isEmpty() ? `data:image/jpeg;base64,${image.toJPEG(80).toString("base64")}` : null;
}

function captureIcon(image) {
  return image && !image.isEmpty() ? image.toDataURL() : null;
}

function cancelCaptures() {
  for (const resolve of pendingCaptures.values()) resolve(null);
  pendingCaptures.clear();
}

function captureSource(source) {
  return {
    id: source.id,
    name: source.name,
    kind: source.id.startsWith("screen:") ? "screen" : "window",
    thumbnail: captureThumbnail(source.thumbnail),
    icon: captureIcon(source.appIcon),
  };
}

// Thumbnails are slow to capture (notably on Windows), so the picker opens with names only and previews follow.
async function loadCapturePreviews(id, sources) {
  try {
    const previews = await desktopCapturer.getSources({
      types: ["screen", "window"],
      thumbnailSize: { width: 480, height: 270 },
      fetchWindowIcons: true,
    });
    if (!pendingCaptures.has(id)) return;
    const known = new Set(sources.map((source) => source.id));
    sendToWindow("korero:capture-previews", {
      id,
      sources: previews.filter((source) => known.has(source.id)).map(captureSource),
    });
  } catch {
    if (pendingCaptures.has(id)) sendToWindow("korero:capture-previews", { id, sources: [] });
  }
}

function pickCapture(sources, previews) {
  cancelCaptures();
  const id = crypto.randomUUID();
  return new Promise((resolve) => {
    pendingCaptures.set(id, resolve);
    sendToWindow("korero:capture-sources", { id, previews, sources: sources.map(captureSource) });
    if (previews) void loadCapturePreviews(id, sources);
  }).then((sourceId) => sources.find((source) => source.id === sourceId));
}

async function chooseCapture(request, callback) {
  if (!window || request.frame !== window.webContents.mainFrame || !isAppPage(request.securityOrigin) || !request.userGesture) {
    callback({});
    return;
  }
  try {
    // PipeWire presents the system picker and returns the one source it selected.
    const portal = process.platform === "linux" && process.env.XDG_SESSION_TYPE === "wayland";
    const sources = await desktopCapturer.getSources({
      types: ["screen", "window"],
      thumbnailSize: { width: 0, height: 0 },
      fetchWindowIcons: false,
    });
    const selected = !window || sources.length === 0 ? undefined
      : portal && sources.length === 1 ? sources[0]
      : await pickCapture(sources, !portal);
    const shareAudio = request.audioRequested && process.platform !== "linux";
    callback(selected ? (shareAudio ? { video: selected, audio: "loopback" } : { video: selected }) : {});
  } catch {
    callback({});
  }
}

function windowStateFile() {
  return join(app.getPath("userData"), "window.json");
}

async function readNativeTitleBar() {
  try {
    const data = JSON.parse(await readFile(windowStateFile(), "utf8"));
    return data?.nativeTitleBar === true;
  } catch {
    return false;
  }
}

async function writeNativeTitleBar(enabled) {
  try {
    await mkdir(app.getPath("userData"), { recursive: true });
    await writeFile(windowStateFile(), JSON.stringify({ nativeTitleBar: enabled }));
  } catch {}
}

/** Switches between the native OS title bar and the custom one by recreating the window. */
async function applyNativeTitleBar(enabled) {
  if (nativeTitleBar === enabled) return;
  nativeTitleBar = enabled;
  await writeNativeTitleBar(enabled);
  if (!window || window.isDestroyed()) return;
  const bounds = window.getBounds();
  restore = { width: bounds.width, height: bounds.height, x: bounds.x, y: bounds.y, maximized: window.isMaximized() };
  window.close();
}

function openWindow(bounds) {
  window = new BrowserWindow({
    width: bounds?.width ?? 1280,
    height: bounds?.height ?? 820,
    x: bounds?.x,
    y: bounds?.y,
    minWidth: 385,
    minHeight: 600,
    autoHideMenuBar: true,
    title: "Korero.chat",
    icon: join(dist, "icon.png"),
    // Windows and Linux render their own top bar; macOS keeps the native traffic lights.
    ...(nativeTitleBar || process.platform === "darwin" ? {} : { frame: false }),
    webPreferences: {
      // The renderer turns throttling off while it is in a voice channel.
      backgroundThrottling: true,
      preload: join(directory, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  });
  if (bounds?.maximized) window.maximize();
  window.on("maximize", () => sendToWindow("korero:window-state", { maximized: true }));
  window.on("unmaximize", () => sendToWindow("korero:window-state", { maximized: false }));
  const contents = window.webContents;
  let htmlFullscreen = false;
  let lastFullscreenPointer = -Infinity;
  contents.on("enter-html-full-screen", () => { htmlFullscreen = true; });
  contents.on("leave-html-full-screen", () => { htmlFullscreen = false; });
  // Pointer motion inside a cross-origin iframe never reaches the renderer's player controls.
  contents.on("before-mouse-event", (_event, mouse) => {
    if (!htmlFullscreen || mouse.type !== "mouseMove") return;
    const now = performance.now();
    if (now - lastFullscreenPointer < 80) return;
    lastFullscreenPointer = now;
    sendToWindow("korero:fullscreen-pointer");
  });
  const resetCaptures = () => { cancelCaptures(); applicationAudio.reset(); };
  contents.on("did-start-loading", resetCaptures);
  contents.on("render-process-gone", resetCaptures);
  // Server sockets belong to the page that opened them; a reload starts its sessions again.
  const releaseSockets = () => desktop?.release(contents);
  contents.on("did-navigate", releaseSockets);
  contents.on("render-process-gone", releaseSockets);
  contents.once("destroyed", releaseSockets);
  contents.on("will-navigate", (event, url) => {
    if (!isAppPage(url)) event.preventDefault();
  });
  contents.setWindowOpenHandler(({ url, frameName }) => {
    if (url === "about:blank" && isAppPopup(frameName)) {
      return {
        action: "allow",
        overrideBrowserWindowOptions: {
          autoHideMenuBar: true, minWidth: 320, minHeight: 240,
          alwaysOnTop: frameName === callPopupName,
          frame: nativeTitleBar || process.platform === "darwin",
        },
      };
    }
    const external = URL.parse(url);
    if (external && ["https:", "http:", "mailto:"].includes(external.protocol)) void shell.openExternal(external.href).catch(() => {});
    return { action: "deny" };
  });
  contents.on("did-create-window", (popup, { frameName }) => {
    popup.webContents.on("will-navigate", (event) => event.preventDefault());
    popup.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
    if (!isAppPopup(frameName)) return;
    popups.set(frameName, popup);
    const sendState = () => sendToWindow("korero:popup-state", { name: frameName, maximized: popup.isMaximized() });
    popup.on("maximize", sendState);
    popup.on("unmaximize", sendState);
    popup.once("closed", () => { if (popups.get(frameName) === popup) popups.delete(frameName); });
  });
  window.once("closed", () => {
    window = undefined;
    resetCaptures();
    const next = restore;
    restore = undefined;
    if (next) openWindow(next);
  });
  void window.loadURL(appUrl);
}

if (!devMultiInstance && !app.requestSingleInstanceLock()) app.quit();
else {
  if (!devMultiInstance) app.on("second-instance", () => {
    if (window?.isMinimized()) window.restore();
    window?.focus();
  });
  app.whenReady().then(async () => {
    protocol.handle("korero", serveApp);
    const appSession = session.defaultSession;
    const permissions = new Set(["media", "display-capture", "speaker-selection", "clipboard-sanitized-write", "notifications"]);
    // Fullscreen is also allowed for embedded frames, which need an `allowfullscreen` iframe to ask.
    // Call and screen share pop-ups may only ask to go fullscreen.
    const popupContents = (contents) => [...popups.values()].some((popup) => !popup.isDestroyed() && popup.webContents === contents);
    const allowed = (contents, permission, mainFrame, url) => (contents === window?.webContents &&
      (permission === "fullscreen" || (mainFrame && isAppPage(url) && permissions.has(permission))))
      || (permission === "fullscreen" && popupContents(contents));
    appSession.setPermissionRequestHandler((contents, permission, callback, details) =>
      callback(allowed(contents, permission, details.isMainFrame, details.requestingUrl)));
    appSession.setPermissionCheckHandler((contents, permission, origin, details) =>
      allowed(contents, permission, details.isMainFrame, origin));
    // YouTube refuses embeds without a web referrer, and the app's own scheme sends none.
    appSession.webRequest.onBeforeSendHeaders({ urls: ["https://www.youtube-nocookie.com/embed/*"] }, (details, callback) => {
      const headers = details.requestHeaders;
      if (!headers.Referer && !headers.referer) headers.Referer = "https://korero.chat/";
      callback({ requestHeaders: headers });
    });
    appSession.setDisplayMediaRequestHandler(chooseCapture, { useSystemPicker: true });
    desktop = new Desktop((owner, event, payload) => {
      if (!owner.isDestroyed()) owner.send(event, payload);
    });
    const updates = await createUpdater(sendToWindow);
    ipcMain.handle("korero:command", async (event, command, args) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url) ||
          typeof command !== "string" || typeof args !== "object" || !args || Array.isArray(args)) {
        throw new Error("Invalid desktop request.");
      }
      if (pendingCommands >= 128) throw new Error("Too many pending desktop requests.");
      pendingCommands++;
      try {
        switch (command) {
          case "application_audio_list": return await applicationAudio.list();
          case "application_audio_start": return await applicationAudio.start(args.applications);
          case "application_audio_read": return applicationAudio.read(args.id);
          case "application_audio_stop": return applicationAudio.stop(args.id);
          case "call_capture_gesture": {
            const { id } = args;
            if (!Number.isSafeInteger(id) || id < 1) throw new Error("Invalid capture request.");
            const popup = popups.get(callPopupName);
            if (!popup || popup.isDestroyed()) return;
            const activated = await popup.webContents.executeJavaScript("navigator.userActivation.isActive").catch(() => false);
            if (!activated || popup.isDestroyed() || event.sender.isDestroyed() || event.senderFrame !== event.sender.mainFrame) return;
            // Carry the source button's gesture over to the renderer that owns the capture.
            await event.sender.executeJavaScript(`window.dispatchEvent(new CustomEvent("korero:call-display-capture", { detail: ${id} }))`, true);
            return;
          }
          case "noise_suppression_model": return await readFile(suppressionModel);
          case "hosted_account_request": return await hostedAccountRequest(args);
          case "update_state": return updates.getState();
          case "update_check": return await updates.check();
          case "update_install": return await updates.install();
          case "update_dismiss_prompt": return updates.dismissPrompt();
          case "update_set_automatic": {
            if (typeof args.enabled !== "boolean") throw new Error("Invalid update preference.");
            return updates.setAutomatic(args.enabled);
          }
          // Active voice relies on timely push-to-talk leases and media control timers.
          case "voice_active": {
            if (typeof args.active !== "boolean") throw new Error("Invalid voice state.");
            if (event.sender.getBackgroundThrottling() === args.active) event.sender.setBackgroundThrottling(!args.active);
            return;
          }
          default: return await desktop.invoke(event.sender, command, args);
        }
      }
      finally { pendingCommands--; }
    });
    ipcMain.on("korero:window-control", (event, action) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url)) return;
      if (action === "minimize") window?.minimize();
      else if (action === "maximize") { if (window?.isMaximized()) window.unmaximize(); else window?.maximize(); }
      else if (action === "close") window?.close();
      else if (action === "attention" && window && !window.isFocused()) {
        // Flashing stops by itself on macOS. Windows and Linux keep flashing until told to stop.
        if (process.platform === "darwin") app.dock?.bounce("informational");
        else {
          window.flashFrame(true);
          window.once("focus", () => window?.flashFrame(false));
        }
      } else if (action === "focus" && window) {
        if (window.isMinimized()) window.restore();
        window.show();
        window.focus();
      }
    });
    // Clipboard actions from the app's own right-click menus act on the focused field, as the native edit commands do.
    ipcMain.on("korero:edit", (event, action) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url)) return;
      if (action === "cut") event.sender.cut();
      else if (action === "copy") event.sender.copy();
      else if (action === "paste") event.sender.paste();
    });
    // Pop-up controls run through the main window's bridge.
    ipcMain.on("korero:popup-control", (event, name, action) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url) ||
          typeof name !== "string") return;
      const popup = popups.get(name);
      if (!popup || popup.isDestroyed()) return;
      if (action === "minimize") popup.minimize();
      else if (action === "maximize") { if (popup.isMaximized()) popup.unmaximize(); else popup.maximize(); }
      else if (action === "close") popup.close();
      else if (name === callPopupName && (action === "pin" || action === "unpin")) popup.setAlwaysOnTop(action === "pin");
    });
    ipcMain.handle("korero:window-maximized", (event) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url)) {
        throw new Error("Invalid desktop request.");
      }
      return window?.isMaximized() ?? false;
    });
    ipcMain.handle("korero:set-native-title-bar", async (event, enabled) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url) || typeof enabled !== "boolean") {
        throw new Error("Invalid desktop request.");
      }
      await applyNativeTitleBar(enabled);
    });
    ipcMain.handle("korero:open-at-login", (event) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url)) {
        throw new Error("Invalid desktop request.");
      }
      return getOpenAtLogin();
    });
    ipcMain.handle("korero:set-open-at-login", async (event, enabled) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url) || typeof enabled !== "boolean") {
        throw new Error("Invalid desktop request.");
      }
      await setOpenAtLogin(enabled);
    });
    ipcMain.handle("korero:capture-choice", (event, id, sourceId) => {
      if (event.sender !== window?.webContents || event.senderFrame !== event.sender.mainFrame || !isAppPage(event.senderFrame?.url) ||
          typeof id !== "string" || (sourceId !== null && typeof sourceId !== "string")) {
        throw new Error("Invalid desktop request.");
      }
      const resolve = pendingCaptures.get(id);
      pendingCaptures.delete(id);
      resolve?.(sourceId);
    });
    nativeTitleBar = await readNativeTitleBar();
    openWindow();
    void updates.start().catch((error) => console.error("Could not start updates:", error));
  }).catch((error) => { console.error(error); app.quit(); });
  app.on("window-all-closed", () => {
    if (!restore) app.quit();
  });
  app.on("before-quit", (event) => {
    if (!desktop || quitting) return;
    event.preventDefault();
    quitting = true;
    applicationAudio.reset();
    void desktop.close().finally(() => app.quit());
  });
}
