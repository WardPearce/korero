import { t } from "#lib/i18n";
import { call, desktopApp } from "../connection/platform";
import { nativeTransport, serverFetch } from "../connection/transport";
import { argon2idAsync } from "@noble/hashes/argon2.js";
import { preferences, type SavedServer } from "../preferences";
import { parseAppearance, type Appearance } from "../theme";
import { decodeBase64Url, encodeBase64Url, identityFromPrivateKey } from "./browser-identity";

const encoder = new TextEncoder();
const context = "korero-hosted-account-v1";
const recoveryContext = "korero-hosted-account-recovery-v1";
const maxEncryptedLength = 4 * 1024 * 1024;
const sessionKey = "hosted-account";

export const defaultAccountProvider = import.meta.env.DEV
  ? import.meta.env.VITE_DEV_ACCOUNT_PROVIDER as string : "account.korero.chat";

function parseUrl(value: string) {
  try { return new URL(value); } catch { return null; }
}

function providerOrigin(provider: string) {
  const address = provider.trim();
  const url = parseUrl(address.includes("://") ? address : "https://" + address);
  if (!url || url.protocol !== "https:" || url.username || url.password || url.pathname !== "/" || url.search || url.hash) {
    throw new Error(t("errors.providerHostname"));
  }
  return url.origin;
}

async function accountKeys(password: string, origin: string, username: string) {
  const salt = encoder.encode(JSON.stringify([context, origin, username]));
  const master = await argon2idAsync(password, salt, { m: 65536, t: 3, p: 1, dkLen: 32 });
  // A signed-in device can export this key for device links and recovery codes.
  return deriveKeys(master, salt, true);
}

async function deriveKeys(master: Uint8Array<ArrayBuffer>, salt: Uint8Array<ArrayBuffer>, extractable: boolean) {
  const key = await crypto.subtle.importKey("raw", master, "HKDF", false, ["deriveBits", "deriveKey"])
    .finally(() => master.fill(0));
  const derivation = { name: "HKDF", hash: "SHA-256", salt };
  const [credential, encryption] = await Promise.all([
    crypto.subtle.deriveBits({ ...derivation, info: encoder.encode("authentication") }, key, 256),
    crypto.subtle.deriveKey({ ...derivation, info: encoder.encode("encryption") }, key,
      { name: "AES-GCM", length: 256 }, extractable, ["encrypt", "decrypt"]),
  ]);
  return { credential: encodeBase64Url(credential), encryption };
}

export interface BookmarkPassword { origin: string; serverId: string; password: string }

export interface AccountPreferences {
  servers: SavedServer[];
  serverPasswords?: BookmarkPassword[];
  appearance?: Appearance;
}

interface Profile extends AccountPreferences {
  privateKey: string;
}

interface Envelope { encryptedData: string; revision: number }
type RecoveryEnvelope = Envelope & { wrappedKey: string };

export interface HostedLink { origin: string; username: string; credential: string; key: string }

interface StoredSession {
  id: string;
  origin: string;
  username: string;
  credential: string;
  encryption: CryptoKey;
  envelope: Envelope;
}

async function storedSession() {
  return (await preferences.local.get(sessionKey))?.value as StoredSession | undefined;
}

async function encrypt(key: CryptoKey, plain: Uint8Array<ArrayBuffer>, additionalData: Uint8Array<ArrayBuffer>) {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const sealed = await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData }, key, plain);
  const bytes = new Uint8Array(iv.length + sealed.byteLength);
  bytes.set(iv);
  bytes.set(new Uint8Array(sealed), iv.length);
  return encodeBase64Url(bytes);
}

async function decrypt(key: CryptoKey, ciphertext: string, additionalData: Uint8Array<ArrayBuffer>) {
  const bytes = decodeBase64Url(ciphertext);
  const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv: bytes.slice(0, 12), additionalData }, key, bytes.slice(12));
  return new TextDecoder().decode(plain);
}

export function isSavedServer(value: unknown): value is SavedServer {
  if (!value || typeof value !== "object") return false;
  const server = value as Partial<SavedServer>;
  const url = typeof server.origin === "string" ? parseUrl(server.origin) : null;
  return url?.protocol === "https:" && url.origin === server.origin && typeof server.name === "string" &&
    (server.passwordRequired === undefined || typeof server.passwordRequired === "boolean") &&
    (server.autoConnect === undefined || typeof server.autoConnect === "boolean");
}

export function isBookmarkPassword(value: unknown): value is BookmarkPassword {
  if (!value || typeof value !== "object") return false;
  const entry = value as Partial<BookmarkPassword>;
  return typeof entry.origin === "string" && typeof entry.serverId === "string" && entry.serverId.length > 0 &&
    typeof entry.password === "string" && entry.password.length > 0 && entry.password.length <= 128;
}

class ProviderError extends Error {
  constructor(readonly status: number, message: string) { super(message); }
}

function accountUsername(name: string) {
  const username = name.trim().toLowerCase();
  if (!/^[a-z0-9][a-z0-9_.-]{3,31}$/.test(username)) throw new Error(t("errors.usernameFormat"));
  return username;
}

function validatePassword(password: string) {
  if (Array.from(password).length < 12 || password.length > 256) throw new Error(t("errors.passwordLength"));
  if (!globalThis.crypto?.subtle) throw new Error(t("errors.httpsRequired"));
}

function recoveryBinding(origin: string, username: string) {
  return encoder.encode(JSON.stringify([recoveryContext, origin, username]));
}

async function importEncryptionKey(encoded: string, errorKey: string) {
  const raw = decodeBase64Url(encoded);
  try {
    if (raw.length !== 32) throw new Error(t(errorKey));
    return await crypto.subtle.importKey("raw", raw, { name: "AES-GCM", length: 256 }, true, ["encrypt", "decrypt"]);
  } finally {
    raw.fill(0);
  }
}

type ProviderAction = "register" | "login" | "update" | "delete" | "recovery/setup" | "recovery/read" | "recovery/reset";

async function providerRequest(origin: string, action: ProviderAction, data: Record<string, unknown>) {
  const local = import.meta.env.DEV && origin === providerOrigin(defaultAccountProvider);
  const url = (local ? "" : origin) + "/api/v1/hosted-account/" + action;
  const body = JSON.stringify(data);
  const init: RequestInit = {
    method: "POST",
    headers: { "content-type": "application/json" },
    body,
    credentials: "omit",
    redirect: "error",
    cache: "no-store",
  };
  // The desktop and Android apps send these natively, so a provider without CORS headers still works.
  // There is no shipped web or iOS client, so a plain browser fetch is only used for the dev proxy.
  const response = await (async () => {
    if (local) return fetch(url, { ...init, signal: AbortSignal.timeout(10000) });
    if (desktopApp()) {
      const result = await call<{ status: number; body: string }>("hosted_account_request", { origin, action, body });
      return new Response([204, 205, 304].includes(result.status) ? null : result.body, { status: result.status });
    }
    if (nativeTransport()) return serverFetch(url, { ...init, timeout: 10000 });
    throw new Error(t("errors.providerUnreachable"));
  })().catch(() => { throw new Error(t("errors.providerUnreachable")); });
  const recovering = action === "recovery/read" || action === "recovery/reset";
  if (response.status === 401) {
    throw new ProviderError(401, t(recovering ? "errors.wrongRecoveryCode" : "errors.wrongCredentials"));
  }
  if (response.status === 404 && action.startsWith("recovery/")) {
    throw new ProviderError(404, t("errors.recoveryUnsupported"));
  }
  if (!response.ok) {
    const failure = await response.json().catch(() => null);
    const message = typeof failure?.error?.message === "string" ? failure.error.message : t("errors.providerRejected");
    throw new ProviderError(response.status, message);
  }
  return response;
}

export class HostedAccount {
  private constructor(readonly origin: string, readonly username: string,
    private readonly credential: string, private readonly encryption: CryptoKey, private readonly sessionId: string) {}

  static async open(provider: string, name: string, password: string,
    registration?: AccountPreferences & { privateKey: () => Promise<string> }) {
    const origin = providerOrigin(provider);
    const username = accountUsername(name);
    validatePassword(password);

    const { credential, encryption } = await accountKeys(password, origin, username);
    const account = new HostedAccount(origin, username, credential, encryption, crypto.randomUUID());
    let profile: Profile;
    let envelope: Envelope;
    if (registration) {
      profile = { ...registration, privateKey: await registration.privateKey(), serverPasswords: registration.serverPasswords ?? [] };
      const encryptedData = await account.seal(profile, 1);
      await account.request("register", { encryptedData });
      envelope = { encryptedData, revision: 1 };
    } else {
      ({ profile, envelope } = await account.read());
    }
    return account.persist(envelope, account.identityResult(profile));
  }

  // Sign in with the provider, username, credential, and encryption key from a device link.
  static async fromLink(link: HostedLink) {
    const origin = providerOrigin(link.origin);
    const username = link.username;
    if (origin !== link.origin || !/^[a-z0-9][a-z0-9_.-]{3,31}$/.test(username) ||
        typeof link.credential !== "string" || typeof link.key !== "string") {
      throw new Error(t("errors.linkDamaged"));
    }
    const encryption = await importEncryptionKey(link.key, "errors.linkDamaged");
    const account = new HostedAccount(origin, username, link.credential, encryption, crypto.randomUUID());
    const { profile, envelope } = await account.read();
    return account.persist(envelope, account.identityResult(profile));
  }

  private async persist(envelope: Envelope, result: ReturnType<HostedAccount["identityResult"]>) {
    const sealedCredential = await encrypt(this.encryption, encoder.encode(this.credential), this.additionalData(this.sessionId));
    const value: StoredSession = { id: this.sessionId, origin: this.origin, username: this.username,
      credential: sealedCredential, encryption: this.encryption, envelope };
    await preferences.local.put({ key: sessionKey, value });
    return result;
  }

  async linkData(): Promise<HostedLink> {
    const key = await this.exportEncryptionKey("errors.signInAgainToLink");
    return { origin: this.origin, username: this.username, credential: this.credential, key };
  }

  private async exportEncryptionKey(errorKey: string) {
    if (!this.encryption.extractable) throw new Error(t(errorKey));
    const key = new Uint8Array(await crypto.subtle.exportKey("raw", this.encryption));
    try {
      return encodeBase64Url(key);
    } finally {
      key.fill(0);
    }
  }

  async createRecoveryCode() {
    const key = await this.exportEncryptionKey("errors.signInAgainToCreateRecoveryCode");
    const secret = crypto.getRandomValues(new Uint8Array(32));
    const code = encodeBase64Url(secret);
    const binding = recoveryBinding(this.origin, this.username);
    const recovery = await deriveKeys(secret, binding, false);
    const wrappedKey = await encrypt(recovery.encryption, encoder.encode(key), binding);
    await this.request("recovery/setup", { recoveryCredential: recovery.credential, wrappedKey });
    return code;
  }

  static async resetPassword(provider: string, name: string, code: string, password: string) {
    const origin = providerOrigin(provider);
    const username = accountUsername(name);
    validatePassword(password);
    const normalized = code.trim();
    if (!/^[A-Za-z0-9_-]{43}$/.test(normalized)) throw new Error(t("errors.recoveryCodeFormat"));
    const binding = recoveryBinding(origin, username);
    const recovery = await deriveKeys(decodeBase64Url(normalized), binding, false);
    const recoveryCredentials = { username, recoveryCredential: recovery.credential };
    const nextKeys = await accountKeys(password, origin, username);
    const next = new HostedAccount(origin, username, nextKeys.credential, nextKeys.encryption, crypto.randomUUID());
    for (let attempt = 0;; attempt++) {
      const response = await providerRequest(origin, "recovery/read", recoveryCredentials);
      const envelope: RecoveryEnvelope = await response.json().catch(() => null);
      let encryption: CryptoKey;
      try {
        if (typeof envelope.wrappedKey !== "string" || !/^[A-Za-z0-9_-]{95}$/.test(envelope.wrappedKey)) throw new Error();
        const key = await decrypt(recovery.encryption, envelope.wrappedKey, binding);
        encryption = await importEncryptionKey(key, "errors.accountDataDamaged");
      } catch {
        throw new Error(t("errors.accountDataDamaged"));
      }
      const profile = await next.openEnvelope(envelope, encryption);
      const result = next.identityResult(profile);
      const { revision } = envelope;
      const encryptedData = await next.seal(profile, revision + 1);
      try {
        await providerRequest(origin, "recovery/reset", {
          ...recoveryCredentials, revision, newCredential: next.credential, encryptedData,
        });
      } catch (error) {
        if (error instanceof ProviderError && error.status === 409 && attempt < 2) continue;
        throw error;
      }
      return next.persist({ encryptedData, revision: revision + 1 }, result);
    }
  }

  static async restore() {
    const saved = await storedSession();
    if (!saved) return;
    const data = encoder.encode(JSON.stringify([context, saved.origin, saved.username, saved.id]));
    const credential = await decrypt(saved.encryption, saved.credential, data);
    const account = new HostedAccount(saved.origin, saved.username, credential, saved.encryption, saved.id);
    return account.identityResult(await account.openEnvelope(saved.envelope));
  }

  /** Deletes the account and its encrypted profile from the provider, then forgets this device's sign-in. */
  async delete() {
    await this.request("delete");
    await this.signOut();
  }

  async signOut() {
    await preferences.transaction("rw", preferences.local, async () => {
      if ((await storedSession())?.id === this.sessionId) await preferences.local.delete(sessionKey);
    });
  }

  private identityResult({ privateKey, ...data }: Profile) {
    return { account: this, identity: identityFromPrivateKey(privateKey), data };
  }

  private async cache(envelope: Envelope) {
    await preferences.transaction("rw", preferences.local, async () => {
      const saved = await storedSession();
      if (saved?.id === this.sessionId && envelope.revision > saved.envelope.revision) {
        await preferences.local.put({ key: sessionKey, value: { ...saved, envelope } });
      }
    });
  }

  private request(action: "register" | "login" | "update" | "delete" | "recovery/setup", data: Record<string, unknown> = {}) {
    return providerRequest(this.origin, action, { ...data, username: this.username, credential: this.credential });
  }

  private additionalData(binding: number | string) {
    return encoder.encode(JSON.stringify([context, this.origin, this.username, binding]));
  }

  private async seal(profile: Profile, revision: number) {
    const plain = encoder.encode(JSON.stringify(profile));
    if (plain.byteLength + 28 > maxEncryptedLength * 3 / 4) {
      throw new Error(t("errors.accountStorageLimit"));
    }
    return encrypt(this.encryption, plain, this.additionalData(revision));
  }

  private async read() {
    const response = await this.request("login");
    const envelope: Envelope = await response.json().catch(() => null);
    return { profile: await this.openEnvelope(envelope), envelope };
  }

  private async openEnvelope(envelope: Envelope, encryption = this.encryption) {
    try {
      const { encryptedData, revision } = envelope;
      if (typeof encryptedData !== "string" || encryptedData.length > maxEncryptedLength ||
          typeof revision !== "number" || !Number.isSafeInteger(revision) || revision < 1) throw new Error();
      const profile: Profile = JSON.parse(await decrypt(encryption, encryptedData, this.additionalData(revision)));
      if (typeof profile.privateKey !== "string" || !Array.isArray(profile.servers) || !profile.servers.every(isSavedServer)) {
        throw new Error();
      }
      if (profile.serverPasswords !== undefined) {
        if (!Array.isArray(profile.serverPasswords) || !profile.serverPasswords.every(isBookmarkPassword)) throw new Error();
        const origins = new Set(profile.servers.map(({ origin }) => origin));
        profile.serverPasswords = profile.serverPasswords.filter(({ origin }) => origins.has(origin));
      }
      if (profile.appearance !== undefined) profile.appearance = parseAppearance(profile.appearance);
      return profile;
    } catch {
      throw new Error(t("errors.accountDataDamaged"));
    }
  }

  async transfer(provider: string, username: string, password: string) {
    if (providerOrigin(provider) === this.origin) throw new Error(t("errors.differentProvider"));
    const { profile } = await this.read();
    return HostedAccount.open(provider, username, password, {
      ...profile,
      privateKey: async () => profile.privateKey,
    });
  }

  async updatePreferences(edit: (data: AccountPreferences) => AccountPreferences) {
    for (let attempt = 0; attempt < 3; attempt++) {
      const { profile, envelope } = await this.read();
      const { revision } = envelope;
      const { privateKey, ...current } = profile;
      const updated = edit(current);
      if (updated === current || JSON.stringify(updated) === JSON.stringify(current)) {
        await this.cache(envelope);
        return current;
      }
      const encryptedData = await this.seal({ ...updated, privateKey }, revision + 1);
      try {
        await this.request("update", { encryptedData, revision });
        await this.cache({ encryptedData, revision: revision + 1 });
        return updated;
      } catch (error) {
        if (!(error instanceof ProviderError) || error.status !== 409 || attempt === 2) throw error;
      }
    }
    throw new Error(t("errors.syncFailed"));
  }
}
