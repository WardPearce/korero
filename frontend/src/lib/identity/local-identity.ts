import { t } from "#lib/i18n";
import { identityFromPrivateKey, invisibleNameCharacters } from "korero-chat/source";
import { invokeHost, tauriApp } from "../connection/tauri";
import { preferences, type DeviceIdentity, type SavedServer } from "../preferences";
import { browserIdentity, importBrowserIdentity } from "./browser-identity";

export const identityModeKey = "korero:identity-mode";
const invalidNameCharacters = new RegExp(`[\\u0000-\\u001f\\u007f${invisibleNameCharacters}]`, "u");

export interface LocalProfile { identity: DeviceIdentity; username: string; servers: SavedServer[] }

export function rememberIdentityMode(mode: "local" | "hosted") {
  try { localStorage.setItem(identityModeKey, mode); } catch {}
}

export async function readLocalIdentity(): Promise<LocalProfile | undefined> {
  const [stored, name, servers] = await Promise.all([
    preferences.identities.get("default"),
    preferences.local.get("username"),
    preferences.servers.toArray(),
  ]);
  if (typeof name?.value !== "string" || !name.value) return;
  let identity: DeviceIdentity | undefined = stored;
  if (tauriApp()) {
    const privateKey = await invokeHost<string | null>("credential_read", { key: "identity" });
    if (privateKey) identity = identityFromPrivateKey(privateKey);
    else if (stored) await invokeHost("credential_write", { key: "identity", value: stored.privateKey });
    if (stored && identity) await preferences.identities.delete("default");
  }
  if (identity) return { identity, username: name.value, servers };
}

export async function preparePrivateKey(file?: File, passphrase = "") {
  if (!file) return (await browserIdentity()).privateKey;
  if (file.size > 1024) throw new Error(t("errors.invalidBackup"));
  return (await importBrowserIdentity(await file.text(), passphrase)).privateKey;
}

export async function saveLocalIdentity(name: string, loadIdentity: () => Promise<DeviceIdentity>,
  servers: SavedServer[] = []): Promise<LocalProfile> {
  const username = name.trim();
  const length = Array.from(username).length;
  if (length < 4 || length > 32 || invalidNameCharacters.test(username)) {
    throw new Error(t("errors.usernameLength"));
  }
  const candidate = await loadIdentity();
  const native = tauriApp();
  if (native) {
    const current = await invokeHost<string | null>("credential_read", { key: "identity" });
    const legacy = await preferences.identities.get("default");
    const existing = current ? identityFromPrivateKey(current) : legacy;
    if (existing && existing.publicKey !== candidate.publicKey) throw new Error(t("errors.localIdentityExists"));
    await invokeHost("credential_write", { key: "identity", value: candidate.privateKey });
  }
  const identity = await preferences.transaction("rw", preferences.identities, preferences.local, preferences.servers, async () => {
    const existing = await preferences.identities.get("default");
    if (existing && existing.publicKey !== candidate.publicKey) throw new Error(t("errors.localIdentityExists"));
    if (native) await preferences.identities.delete("default");
    else await preferences.identities.put({ id: "default", ...candidate });
    await preferences.local.put({ key: "username", value: username });
    if (servers.length) await preferences.servers.bulkPut(servers);
    return candidate;
  });
  return { identity, username, servers: await preferences.servers.toArray() };
}
