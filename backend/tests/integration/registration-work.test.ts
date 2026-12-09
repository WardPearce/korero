import { expect, test } from "bun:test";
import { solveChallenge, type Challenge } from "altcha-lib";
import { deriveKey } from "altcha-lib/algorithms/pbkdf2";
import { fixture, testIdentity, type Device } from "../server";

const register = "/api/v1/auth/register";

test("registration requires a solved proof-of-work challenge that can be used once", async () => {
  const server = await fixture({ environment: { VOICE_AUTHENTICATION_REGISTRATION_WORK: "8" } });
  try {
    const enroll = async (displayName: string, work?: unknown) => server.call<Device>(register, {
      displayName, deviceName: "Test", identity: await server.proof("register", testIdentity()), work,
    });
    expect((await enroll("No work")).response.status).toBe(400);

    const { payload } = await server.call<{ challenge: Challenge }>("/api/v1/auth/work", {});
    const solution = await solveChallenge({ challenge: payload.challenge, deriveKey });
    expect(solution).not.toBeNull();

    const forged = { challenge: payload.challenge, solution: { ...solution!, derivedKey: "00".repeat(32) } };
    expect((await enroll("Forged work", forged)).response.status).toBe(400);

    const tampered = { challenge: { ...payload.challenge, parameters: { ...payload.challenge.parameters, cost: 1 } }, solution };
    expect((await enroll("Tampered work", tampered)).response.status).toBe(400);

    const work = { challenge: payload.challenge, solution };
    const created = await enroll("Solved work", work);
    expect(created.response.status).toBe(201);
    expect(created.payload.account.displayName).toBe("Solved work");

    expect((await enroll("Replayed work", work)).response.status).toBe(400);
  } finally { await server.cleanup(); }
});

test("servers that turn the requirement off issue no challenge and accept registration without work", async () => {
  const server = await fixture();
  try {
    expect((await server.call<{ challenge: null }>("/api/v1/auth/work", {})).payload.challenge).toBeNull();
    expect((await server.register("Without work")).account.displayName).toBe("Without work");
  } finally { await server.cleanup(); }
});
