import { app } from "electron";
import { homedir } from "node:os";
import { mkdir, rm, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";

// `app.setLoginItemSettings` handles macOS and Windows, but on Linux Electron
// does not implement it, so autostart is managed with an XDG autostart entry.
const desktopEntry = "korero-chat.desktop";

function autostartDirectory() {
  const config = process.env.XDG_CONFIG_HOME;
  return join(config && config.length > 0 ? config : join(homedir(), ".config"), "autostart");
}

function autostartPath() {
  return join(autostartDirectory(), desktopEntry);
}

/** Quotes a path for a Desktop Entry `Exec=` value, escaping reserved characters. */
function quoteExec(value) {
  return `"${value.replace(/(["`$\\])/g, "\\$1")}"`;
}

function linuxExecutable() {
  // An AppImage runs from a temporary mount, so point autostart at the real file.
  return process.env.APPIMAGE || process.execPath;
}

function linuxEntry() {
  return [
    "[Desktop Entry]",
    "Type=Application",
    "Name=" + app.getName(),
    "Exec=" + quoteExec(linuxExecutable()),
    "Terminal=false",
    "X-GNOME-Autostart-enabled=true",
  ].join("\n") + "\n";
}

async function readLinuxOpenAtLogin() {
  try {
    await stat(autostartPath());
    return true;
  } catch {
    return false;
  }
}

async function writeLinuxOpenAtLogin(enabled) {
  if (enabled) {
    await mkdir(autostartDirectory(), { recursive: true });
    await writeFile(autostartPath(), linuxEntry(), "utf8");
  } else {
    await rm(autostartPath(), { force: true });
  }
}

export function getOpenAtLogin() {
  if (process.platform === "linux") return readLinuxOpenAtLogin();
  return app.getLoginItemSettings().openAtLogin;
}

export function setOpenAtLogin(enabled) {
  if (process.platform === "linux") return writeLinuxOpenAtLogin(enabled);
  app.setLoginItemSettings({ openAtLogin: enabled });
  return undefined;
}
