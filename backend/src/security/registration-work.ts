import { createChallenge, randomInt, verifySolution, type Challenge, type Solution } from "altcha-lib";
import { deriveKey } from "altcha-lib/algorithms/pbkdf2";
import { randomBytes } from "node:crypto";
import { fail, ProtocolError } from "./errors";

export type WorkProof = { challenge: Challenge; solution: Solution };

const algorithm = "PBKDF2/SHA-256";
/** PBKDF2 iterations per attempt. The expected number of attempts is set by `authentication.registration_work`. */
const cost = 5_000;
const lifetimeMs = 10 * 60_000;
const maxSpent = 65_536;

function rejected(): never {
  throw new ProtocolError("INVALID_REQUEST", "The proof-of-work challenge is missing, expired or already used.");
}

/**
 * ALTCHA proof-of-work that a client must solve before it registers, so creating accounts in bulk costs CPU time.
 * Challenges are signed with per-process secrets and include an HMAC of the expected key, so verifying a solution
 * costs the server one hash. Each solved challenge is accepted once; spent signatures are held until they expire.
 */
export class RegistrationWork {
  private readonly signatureSecret = randomBytes(32).toString("base64url");
  private readonly keySecret = randomBytes(32).toString("base64url");
  private readonly spent = new Map<string, number>();

  /** `work` is the largest counter a challenge may need; 0 turns the requirement off. */
  constructor(private readonly work: number) {}

  get required() { return this.work > 0; }

  /** A new challenge, or `null` when registration does not require work. */
  async challenge(): Promise<Challenge | null> {
    if (!this.required) return null;
    return createChallenge({
      algorithm, cost, deriveKey,
      counter: randomInt(Math.ceil(this.work / 2), this.work),
      expiresAt: new Date(Date.now() + lifetimeMs),
      hmacSignatureSecret: this.signatureSecret,
      hmacKeySignatureSecret: this.keySecret,
    });
  }

  /** Accepts a solved challenge once, or throws `INVALID_REQUEST`. */
  async verify(proof: WorkProof | undefined, now = Date.now()) {
    if (!this.required) return;
    const signature = proof?.challenge.signature;
    if (!proof || !signature || proof.challenge.parameters.algorithm !== algorithm || this.spent.has(signature)) rejected();
    const result = await verifySolution({
      challenge: proof.challenge, solution: proof.solution, deriveKey,
      hmacSignatureSecret: this.signatureSecret, hmacKeySignatureSecret: this.keySecret,
    }).catch(() => null);
    if (!result?.verified || result.expired) rejected();
    // Checked again after the await, so two concurrent submissions of one solution cannot both pass.
    if (this.spent.has(signature)) rejected();
    // Every entry lives equally long, so insertion order is expiry order.
    for (const [key, expiresAt] of this.spent) {
      if (expiresAt > now) break;
      this.spent.delete(key);
    }
    // Forgetting a live signature would let it be replayed, so a full list refuses new registrations instead.
    if (this.spent.size >= maxSpent) fail("RATE_LIMITED");
    this.spent.set(signature, now + lifetimeMs);
  }
}
