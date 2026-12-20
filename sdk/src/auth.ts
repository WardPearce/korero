import { solveChallenge, type Challenge, type Solution } from "altcha-lib";
import { deriveKey } from "altcha-lib/algorithms/web/pbkdf2";
import { requestError } from "./errors.js";
import { signIdentity, type DeviceIdentity } from "./identity.js";
import type { RelayResponse } from "./types.js";

export type IdentityAction =
  | { operation: "login"; password?: string }
  | { operation: "register"; displayName: string; invitation?: string; password?: string }
  | { operation: "bootstrap"; displayName: string; token: string; password?: string }
  /** Deletes the identity's account and everything it sent. Works while banned, keeping only the ban. */
  | { operation: "delete" };

export interface IdentityAuthentication {
  serverId: string;
  deviceName: string;
  action: IdentityAction;
  identity: DeviceIdentity;
  /** Called while registration solves the server's proof-of-work challenge, which can take several seconds. */
  onWork?: (state: "solving" | "solved") => void;
}

/**
 * Solves the ALTCHA proof-of-work challenge a server asks for before registering. Returns `undefined` when the
 * server needs none, including servers from before the requirement existed.
 */
async function registrationWork(request: (path: string, body: unknown) => Promise<RelayResponse>,
  onWork?: IdentityAuthentication["onWork"]): Promise<{ challenge: Challenge; solution: Solution } | undefined> {
  const response = await request("/api/v1/auth/work", {});
  if (response.status === 404) return undefined;
  if (response.status !== 200) throw requestError({ value: response.body });
  const challenge = (response.body as { challenge?: Challenge | null } | null)?.challenge;
  if (!challenge) return undefined;
  onWork?.("solving");
  const solution = await solveChallenge({ challenge, deriveKey });
  if (!solution) throw new Error("Could not complete the server's proof-of-work check in time.");
  onWork?.("solved");
  return { challenge, solution };
}

export async function authenticateIdentity(
  request: (path: string, body: unknown) => Promise<RelayResponse>,
  origin: string,
  { serverId, deviceName, action, identity, onWork }: IdentityAuthentication,
) {
  const { operation, ...fields } = action;
  // Solved before the identity challenge is issued, so slow devices do not run out its short lifetime.
  const work = operation === "register" ? await registrationWork(request, onWork) : undefined;
  const { publicKey } = identity;
  const challenge = await request("/api/v1/auth/identity/challenge", { origin, operation, deviceName, publicKey });
  if (challenge.status !== 200) throw requestError({ value: challenge.body });
  const details = challenge.body as {
    id: string; origin: string; serverId: string; operation: string;
    publicKey: string; deviceName: string; binding: string; expiresAt: number;
  } | null;
  if (!details || details.origin !== origin || details.serverId !== serverId || details.operation !== operation ||
      details.publicKey !== publicKey || details.deviceName !== deviceName || details.binding !== "" ||
      typeof details.id !== "string" || !Number.isFinite(details.expiresAt)) {
    throw new Error("The identity challenge does not match this server address or request.");
  }
  const id = details.id;
  const signature = await signIdentity(identity, ["korero-identity-v1", serverId, origin, operation, id, publicKey, "", deviceName, details.expiresAt]);
  switch (operation) {
    case "login": return request("/api/v1/auth/identity/login", { id, signature, ...fields });
    case "register": return request("/api/v1/auth/register", { identity: { id, signature }, deviceName, ...fields, work });
    case "bootstrap": return request("/api/v1/admin/bootstrap", { identity: { id, signature }, deviceName, ...fields });
    case "delete": return request("/api/v1/auth/identity/delete", { id, signature });
  }
}
