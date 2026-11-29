const { contextBridge, ipcRenderer } = require("electron");

const windowsApplicationAudio = process.platform === "win32" &&
  (process.arch === "x64" || process.arch === "arm64") && Number(process.getSystemVersion().split(".")[2]) >= 20348;

contextBridge.exposeInMainWorld("koreroDesktop", {
  applicationAudio: process.platform === "linux" || windowsApplicationAudio,
  platform: process.platform,
  invoke: (command, args) => ipcRenderer.invoke("korero:command", command, args),
  chooseCapture: (id, sourceId) => ipcRenderer.invoke("korero:capture-choice", id, sourceId),
  windowControl: (action) => ipcRenderer.send("korero:window-control", action),
  isWindowMaximized: () => ipcRenderer.invoke("korero:window-maximized"),
  setNativeTitleBar: (enabled) => ipcRenderer.invoke("korero:set-native-title-bar", enabled),
  getOpenAtLogin: () => ipcRenderer.invoke("korero:open-at-login"),
  setOpenAtLogin: (enabled) => ipcRenderer.invoke("korero:set-open-at-login", enabled),
  listen: (event, callback) => {
    if (!["korero:state", "korero:media", "korero:talk-shortcut", "korero:capture-sources", "korero:capture-previews", "korero:window-state", "korero:update-state"].includes(event)) {
      throw new Error("Unsupported desktop event.");
    }
    const listener = (_, payload) => callback(payload);
    ipcRenderer.on(event, listener);
    return () => ipcRenderer.removeListener(event, listener);
  },
});
