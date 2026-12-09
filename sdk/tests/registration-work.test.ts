import { expect, test } from "bun:test";
import { createChallenge, type Challenge, type Solution } from "altcha-lib";
import { deriveKey } from "altcha-lib/algorithms/web/pbkdf2";
import { authenticateIdentity } from "../src/auth.js";
import { generateIdentity, type RelayResponse } from "../src/index.js";

const origin = "https://korero.example";

async function register(work: (requests: string[]) => RelayResponse) {
  const requests: string[] = [];
  const bodies = new Map<string, Record<string, unknown>>();
  const states: string[] = [];
  const request = async (path: string, body: unknown): Promise<RelayResponse> => {
    requests.push(path);
    bodies.set(path, body as Record<string, unknown>);
    switch (path) {
      case "/api/v1/auth/work": return work(requests);
      case "/api/v1/auth/identity/challenge":
        return { status: 200, body: { ...body as object, id: "challenge", serverId: "server", binding: "", expiresAt: Date.now() + 60000 } };
      default: return { status: 201, body: { account: {} } };
    }
  };
  const response = await authenticateIdentity(request, origin, {
    serverId: "server", deviceName: "Test", identity: await generateIdentity(),
    action: { operation: "register", displayName: "Tester" }, onWork: (state) => states.push(state),
  });
  return { response, requests, states, submitted: bodies.get("/api/v1/auth/register")?.work as { challenge: Challenge; solution: Solution } | undefined };
}

test("registration solves the server's proof-of-work before asking for an identity challenge", async () => {
  const challenge = await createChallenge({ algorithm: "PBKDF2/SHA-256", cost: 10, counter: 3, deriveKey, hmacSignatureSecret: "secret" });
  const { response, requests, states, submitted } = await register(() => ({ status: 200, body: { challenge } }));
  expect(response.status).toBe(201);
  expect(requests).toEqual(["/api/v1/auth/work", "/api/v1/auth/identity/challenge", "/api/v1/auth/register"]);
  expect(states).toEqual(["solving", "solved"]);
  expect(submitted?.challenge).toEqual(challenge);
  expect(submitted?.solution.counter).toBe(3);
});

test("registration skips proof-of-work on servers that do not ask for it", async () => {
  for (const reply of [{ status: 200, body: { challenge: null } }, { status: 404, body: null }]) {
    const { response, states, submitted } = await register(() => reply);
    expect(response.status).toBe(201);
    expect(states).toEqual([]);
    expect(submitted).toBeUndefined();
  }
});

test("registration stops when the proof-of-work challenge cannot be fetched", async () => {
  const failure = register(() => ({ status: 429, body: { error: { code: "RATE_LIMITED", message: "Too many requests" } } }));
  await expect(failure).rejects.toThrow("Too many requests");
});
