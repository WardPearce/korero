import { app, autoUpdater as nativeUpdater } from "electron";
import electronUpdater from "electron-updater";
import { execFile } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { basename, dirname, isAbsolute, join, resolve } from "node:path";
import { promisify } from "node:util";

const checkInterval = 6 * 60 * 60 * 1000;

async function getUpdater() {
  if (!app.isPackaged || !existsSync(join(process.resourcesPath, "app-update.yml"))) return;
  switch (process.platform) {
    case "linux": {
      if (process.env.SNAP) return;
      if (isAbsolute(process.env.APPIMAGE ?? "")) return new electronUpdater.AppImageUpdater();

      let packageType;
      try {
        packageType = readFileSync(join(process.resourcesPath, "package-type"), "utf8").trim();
      } catch (error) {
        if (error.code !== "ENOENT") console.error("Could not read update package type:", error);
      }
      if (packageType === "deb") return new electronUpdater.DebUpdater();
      if (packageType === "rpm") return new electronUpdater.RpmUpdater();
      return;
    }
    case "win32": {
      // The ZIP and 7z packages share the Windows app bundle. Only NSIS adds an uninstaller.
      const executable = basename(process.execPath, ".exe");
      if (existsSync(join(dirname(process.execPath), `Uninstall ${executable}.exe`))) return electronUpdater.autoUpdater;
      return;
    }
    case "darwin":
      // Squirrel.Mac requires a signing identity. Release builds can also be ad hoc signed.
      return promisify(execFile)("/usr/bin/codesign", [
        "--verify", "--ignore-resources", "-R=anchor apple generic", resolve(process.resourcesPath, "../.."),
      ]).then(() => electronUpdater.autoUpdater, () => undefined);
  }
}

export async function createUpdater(send) {
  const updater = await getUpdater();
  const supported = Boolean(updater);
  const settingsFile = join(app.getPath("userData"), "updates.json");
  let automatic = false;
  if (supported) {
    try {
      automatic = JSON.parse(readFileSync(settingsFile, "utf8"))?.automatic === true;
    } catch (error) {
      if (error.code !== "ENOENT") console.error("Could not read update settings:", error);
    }
  }

  let state = { supported, version: app.getVersion(), automatic, status: "idle", availableVersion: null, prompt: false };
  let checking;
  let downloading;

  function publish(changes) {
    state = { ...state, ...changes };
    send("korero:update-state", state);
  }

  if (updater) {
    updater.autoDownload = false;
    updater.autoInstallOnAppQuit = automatic;
    updater.on("error", (error) => {
      console.error("Update failed:", error);
      if (state.status === "installing") publish({ status: "installFailed" });
    });
  }

  async function download() {
    if (downloading) return downloading;
    if (!updater || !["available", "downloadFailed"].includes(state.status)) return;
    publish({ status: "downloading" });
    downloading = updater.downloadUpdate().then(
      () => publish({ status: "ready" }),
      () => publish({ status: "downloadFailed" }),
    ).finally(() => { downloading = undefined; });
    return downloading;
  }

  async function check(onLaunch = false) {
    if (checking) return checking;
    if (!updater || ["downloading", "ready", "installing", "installFailed"].includes(state.status)) return;
    publish({ status: "checking", availableVersion: null, prompt: false });
    checking = updater.checkForUpdates().then((result) => {
      if (result?.isUpdateAvailable) {
        publish({ status: "available", availableVersion: result.updateInfo.version, prompt: onLaunch && !state.automatic });
        if (state.automatic) void download();
      } else {
        publish({ status: "current" });
      }
    }, () => publish({ status: "checkFailed" })).finally(() => { checking = undefined; });
    return checking;
  }

  async function install() {
    if (!updater) return;
    await download();
    if (!["ready", "installFailed"].includes(state.status)) return;
    publish({ status: "installing" });
    if (updater instanceof electronUpdater.AppImageUpdater) {
      // The AppImage updater starts its replacement before this process releases the single-instance lock.
      // Schedule the replacement through Electron after a successful install instead.
      let executable = process.env.APPIMAGE;
      const trackPath = (path) => { executable = path; };
      updater.once("appimage-filename-updated", trackPath);
      const relaunch = () => {
        updater.removeListener("appimage-filename-updated", trackPath);
        app.relaunch({ execPath: executable, args: process.argv.slice(1) });
      };
      nativeUpdater.once("before-quit-for-update", relaunch);
      updater.quitAndInstall(true, false);
      if (state.status === "installFailed") {
        updater.removeListener("appimage-filename-updated", trackPath);
        nativeUpdater.removeListener("before-quit-for-update", relaunch);
      }
    } else {
      updater.quitAndInstall(true, true);
    }
  }

  async function start() {
    if (!updater) return;
    setInterval(() => { if (state.automatic) void check(); }, checkInterval).unref();
    await check(true);
  }

  return {
    start,
    check,
    install,
    getState: () => state,
    dismissPrompt() {
      if (state.prompt) publish({ prompt: false });
    },
    setAutomatic(enabled) {
      if (!updater || enabled === state.automatic) return;
      // Rename a complete settings file into place so an interrupted write preserves the previous choice.
      const temporaryFile = `${settingsFile}.tmp`;
      mkdirSync(dirname(settingsFile), { recursive: true });
      writeFileSync(temporaryFile, JSON.stringify({ automatic: enabled }));
      renameSync(temporaryFile, settingsFile);
      updater.autoInstallOnAppQuit = enabled;
      publish({ automatic: enabled, prompt: false });
      if (enabled) void download();
    },
  };
}
