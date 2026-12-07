import { closeSync, constants, fstatSync, mkdirSync, openSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** The server presented a different self-signed key than the one trusted on first use. */
export class CertificateChangedError extends Error {
  override name = "CertificateChangedError";
}

export type TrustDecision = "trusted" | "new";

/**
 * Trust on first use for servers with self-signed certificates, like SSH's known_hosts: the first key a server presents
 * is remembered in `<dataDir>/known-servers.json` (owner-only), and later connections must present the same one.
 */
export class KnownServers {
  private readonly path: string;
  private readonly pins: Map<string, string>;
  private changed?: CertificateChangedError;

  constructor(dataDir: string) {
    mkdirSync(dataDir, { recursive: true, mode: 0o700 });
    this.path = join(dataDir, "known-servers.json");
    this.pins = new Map(Object.entries(this.read()));
  }

  get file() { return this.path; }

  /** Set once a server presented a key that does not match its stored one. Retrying cannot fix that. */
  get mismatch() { return this.changed; }

  /** Accepts a server's key if it is new (and remembers it) or matches; throws if it changed. */
  check(server: string, fingerprint: string): TrustDecision {
    const known = this.pins.get(server);
    if (known === fingerprint) return "trusted";
    if (known) {
      this.changed = new CertificateChangedError(`The TLS key of ${server} changed since the bot first trusted it ` +
        `(expected ${known}, got ${fingerprint}). If the server's certificate was regenerated on purpose, delete ${this.path} ` +
        "or set KORERO_TLS_FINGERPRINT to the new key; otherwise someone may be intercepting the connection.");
      throw this.changed;
    }
    this.pins.set(server, fingerprint);
    this.write();
    return "new";
  }

  private read(): Record<string, string> {
    let descriptor: number;
    try {
      descriptor = openSync(this.path, constants.O_RDONLY | constants.O_NOFOLLOW);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return {};
      throw error;
    }
    try {
      if (!fstatSync(descriptor).isFile()) throw new Error(`${this.path} is not a regular file.`);
      const parsed = JSON.parse(readFileSync(descriptor, "utf8")) as unknown;
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw new Error(`${this.path} is not a known-servers file.`);
      return Object.fromEntries(Object.entries(parsed).filter((entry): entry is [string, string] => typeof entry[1] === "string"));
    } finally {
      closeSync(descriptor);
    }
  }

  private write() {
    const temporary = `${this.path}.${process.pid}.tmp`;
    writeFileSync(temporary, JSON.stringify(Object.fromEntries(this.pins), null, 2) + "\n", { mode: 0o600, flag: "wx" });
    renameSync(temporary, this.path);
  }
}
