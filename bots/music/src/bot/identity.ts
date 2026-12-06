import { constants } from "node:fs";
import { chmod, mkdir, open, rename, stat } from "node:fs/promises";
import { join } from "node:path";
import { generateIdentity, identityFromPrivateKey, type DeviceIdentity } from "korero-chat";
import type { Logger } from "../utils/logger.ts";

interface StoredIdentity {
  version: 1;
  privateKey: string;
  /** Set once the server has accepted the identity, so later runs log in instead of registering. */
  accountId?: string;
  origin?: string;
}

export interface IdentityRecord {
  identity: DeviceIdentity;
  accountId?: string;
  /** Records the account once registration or login succeeds. A no-op for keys supplied through the environment. */
  remember(accountId: string, origin: string): Promise<void>;
}

const fileName = "identity.json";

async function readOwnerOnly(path: string) {
  let handle;
  try {
    handle = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw error;
  }
  try {
    const info = await handle.stat();
    if (!info.isFile()) throw new Error(`${path} is not a regular file.`);
    if (info.mode & 0o077) throw new Error(`${path} must not be readable by other users (run: chmod 600 ${path}).`);
    return await handle.readFile("utf8");
  } finally {
    await handle.close();
  }
}

async function writeOwnerOnly(path: string, contents: string) {
  const temporary = `${path}.${process.pid}.tmp`;
  const handle = await open(temporary, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | constants.O_NOFOLLOW, 0o600);
  try {
    await handle.writeFile(contents, "utf8");
    await handle.sync();
  } finally {
    await handle.close();
  }
  await rename(temporary, path);
}

async function ensurePrivateDirectory(directory: string) {
  await mkdir(directory, { recursive: true, mode: 0o700 });
  const info = await stat(directory);
  if (info.mode & 0o077) await chmod(directory, 0o700);
}

/**
 * Loads the bot's device identity. A key in the environment wins; otherwise the key lives in `<dataDir>/identity.json`
 * with owner-only permissions and is generated on first start.
 */
export async function loadIdentity(dataDir: string, environmentKey: string | undefined, logger: Logger): Promise<IdentityRecord> {
  if (environmentKey) {
    const identity = identityFromPrivateKey(environmentKey.trim());
    return { identity, remember: async () => {} };
  }
  await ensurePrivateDirectory(dataDir);
  const path = join(dataDir, fileName);
  const text = await readOwnerOnly(path);
  let stored: StoredIdentity;
  if (text) {
    stored = JSON.parse(text) as StoredIdentity;
    if (stored.version !== 1 || typeof stored.privateKey !== "string") throw new Error(`${path} is not a bot identity file.`);
  } else {
    const generated = await generateIdentity();
    stored = { version: 1, privateKey: generated.privateKey };
    await writeOwnerOnly(path, JSON.stringify(stored, null, 2));
    logger.info("Generated a new bot identity", { path, publicKey: generated.publicKey });
  }
  const identity = identityFromPrivateKey(stored.privateKey);
  return {
    identity,
    accountId: stored.accountId,
    async remember(accountId, origin) {
      if (stored.accountId === accountId && stored.origin === origin) return;
      stored = { ...stored, accountId, origin };
      await writeOwnerOnly(path, JSON.stringify(stored, null, 2));
    },
  };
}
