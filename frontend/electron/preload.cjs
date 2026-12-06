const { contextBridge, ipcRenderer } = require("electron");

// Process loopback, which per-application capture and Chromium's restrictOwnAudio rely on, needs Windows build 20348.
const windowsProcessLoopback = process.platform === "win32" && Number(process.getSystemVersion().split(".")[2]) >= 20348;
const windowsApplicationAudio = windowsProcessLoopback && (process.arch === "x64" || process.arch === "arm64");

contextBridge.exposeInMainWorld("koreroDesktop", {
  applicationAudio: process.platform === "linux" || windowsApplicationAudio,
  platform: process.platform,
  screenAudioEchoCancellation: process.platform === "win32" && !windowsProcessLoopback,
  invoke: (command, args) => ipcRenderer.invoke("korero:command", command, args),
  chooseCapture: (id, sourceId) => ipcRenderer.invoke("korero:capture-choice", id, sourceId),
  windowControl: (action) => ipcRenderer.send("korero:window-control", action),
  editAction: (action) => ipcRenderer.send("korero:edit", action),
  popupControl: (name, action) => ipcRenderer.send("korero:popup-control", name, action),
  isWindowMaximized: () => ipcRenderer.invoke("korero:window-maximized"),
  setNativeTitleBar: (enabled) => ipcRenderer.invoke("korero:set-native-title-bar", enabled),
  getOpenAtLogin: () => ipcRenderer.invoke("korero:open-at-login"),
  setOpenAtLogin: (enabled) => ipcRenderer.invoke("korero:set-open-at-login", enabled),
  listen: (event, callback) => {
    if (!["korero:state", "korero:media", "korero:shortcut", "korero:capture-sources", "korero:capture-previews", "korero:window-state", "korero:fullscreen-pointer", "korero:popup-state", "korero:update-state"].includes(event)) {
      throw new Error("Unsupported desktop event.");
    }
    const listener = (_, payload) => callback(payload);
    ipcRenderer.on(event, listener);
    return () => ipcRenderer.removeListener(event, listener);
  },
});
