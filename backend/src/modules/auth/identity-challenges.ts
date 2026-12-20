import { randomToken } from "../../security/credentials";
import { fail } from "../../security/errors";

type IdentityOperation = "login" | "register" | "bootstrap" | "delete";
type ChallengeDetails = { publicKey: string; operation: IdentityOperation; deviceName: string; serverId: string; origin: string };
export type IdentityChallenge = ChallengeDetails & { expiresAt: number };
export type AuthClient = { address: string; returning: boolean };

const maxPerAddress = 16;
const lifetimeMs = 60_000;

/** Holds pending proofs, with some of the total capacity reserved for returning addresses. */
export class IdentityChallenges {
  private readonly pending = new Map<string, IdentityChallenge & { client: AuthClient }>();

  constructor(private readonly limit = 512, private readonly reserved = 128) {}

  issue(client: AuthClient, details: ChallengeDetails, now = Date.now()) {
    let fromAddress = 0;
    let fromNewcomers = 0;
    for (const [id, challenge] of this.pending) {
      if (challenge.expiresAt <= now) {
        this.pending.delete(id);
        continue;
      }
      if (challenge.client.address === client.address) fromAddress++;
      if (!challenge.client.returning) fromNewcomers++;
    }
    if (fromAddress >= maxPerAddress || this.pending.size >= this.limit ||
        (!client.returning && fromNewcomers >= this.limit - this.reserved)) fail("RATE_LIMITED");
    const id = randomToken();
    const challenge = { ...details, expiresAt: now + lifetimeMs };
    this.pending.set(id, { ...challenge, client });
    return { id, ...challenge, binding: "" };
  }

  consume(id: string, serverId: string, operation: IdentityOperation, now = Date.now()): IdentityChallenge {
    const challenge = this.pending.get(id);
    if (!challenge || challenge.serverId !== serverId || challenge.operation !== operation || challenge.expiresAt <= now) fail("AUTH_FAILED");
    this.pending.delete(id);
    return challenge;
  }
}
