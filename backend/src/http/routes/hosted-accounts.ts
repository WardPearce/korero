import { t } from "elysia";
import { router, type HttpContext } from "../context";

/**
 * Encrypted account storage for people whose account lives on this server rather than their device.
 * These routes use explicit credentials and are usable from any Korero client origin.
 */
export const hostedAccountPaths = {
  prefix: "/api/v1/hosted-account/",
  register: "/api/v1/hosted-account/register",
  login: "/api/v1/hosted-account/login",
  update: "/api/v1/hosted-account/update",
  delete: "/api/v1/hosted-account/delete",
  recoverySetup: "/api/v1/hosted-account/recovery/setup",
  recoveryRead: "/api/v1/hosted-account/recovery/read",
  reset: "/api/v1/hosted-account/recovery/reset",
} as const;

export const maxEncryptedAccountLength = 4 * 1024 * 1024;

/** Requests that upload a whole encrypted account, so they get a larger body limit and their own concurrency cap. */
export const isHostedAccountWrite = (path: string, method: string) =>
  method === "POST" && (path === hostedAccountPaths.register || path === hostedAccountPaths.update || path === hostedAccountPaths.reset);

/** Requests that check a hosted account's credentials, so they count against sign-in rate limits. */
export const isHostedAccountSignIn = (path: string, method: string) =>
  isHostedAccountWrite(path, method) || (method === "POST" &&
    (path === hostedAccountPaths.login || path === hostedAccountPaths.delete || path === hostedAccountPaths.recoverySetup || path === hostedAccountPaths.recoveryRead));

const username = t.String({ pattern: "^[a-z0-9][a-z0-9_.-]{3,31}$" });
const credential = t.String({ pattern: "^[A-Za-z0-9_-]{43}$" });
const credentials = { username, credential };
const recoveryCredentials = { username, recoveryCredential: credential };
const revision = t.Integer({ minimum: 1, maximum: Number.MAX_SAFE_INTEGER - 1 });
const encryptedData = t.String({ pattern: "^[A-Za-z0-9_-]+$", minLength: 40, maxLength: maxEncryptedAccountLength });
const strict = { additionalProperties: false } as const;

export function hostedAccountRoutes({ hostedAccounts, authenticated }: HttpContext) {
  const paths = hostedAccountPaths;
  /** Runs a request that checks hosted credentials, and remembers the client once they hold up. */
  const checked = <T>(request: Request, run: () => T) => {
    const result = run();
    authenticated(request);
    return result;
  };
  return router()
    .post(paths.register, ({ request, body, set }) => {
      // Account hosting is governed only by [remote-account-host], not the server password or registration policy.
      const account = checked(request, () => hostedAccounts.register(body.username, body.credential, body.encryptedData));
      set.status = 201;
      return account;
    }, { body: t.Object({ ...credentials, encryptedData }, strict) })
    .post(paths.login, ({ request, body }) => checked(request, () => hostedAccounts.read(body.username, body.credential)),
      { body: t.Object(credentials, strict) })
    .post(paths.update, ({ request, body }) =>
      checked(request, () => hostedAccounts.update(body.username, body.credential, body.revision, body.encryptedData)),
      { body: t.Object({ ...credentials, encryptedData, revision }, strict) })
    .post(paths.delete, ({ request, body }) => checked(request, () => hostedAccounts.delete(body.username, body.credential)),
      { body: t.Object(credentials, strict) })
    .post(paths.recoverySetup, ({ request, body }) =>
      checked(request, () => hostedAccounts.setRecovery(body.username, body.credential, body.recoveryCredential, body.wrappedKey)),
      { body: t.Object({ ...credentials, recoveryCredential: credential,
        wrappedKey: t.String({ pattern: "^[A-Za-z0-9_-]{95}$" }) }, strict) })
    .post(paths.recoveryRead, ({ request, body }) => checked(request, () => hostedAccounts.readRecovery(body.username, body.recoveryCredential)),
      { body: t.Object(recoveryCredentials, strict) })
    .post(paths.reset, ({ request, body }) =>
      checked(request, () => hostedAccounts.resetPassword(body.username, body.recoveryCredential, body.newCredential, body.revision, body.encryptedData)),
      { body: t.Object({ ...recoveryCredentials, newCredential: credential, encryptedData, revision }, strict) });
}
