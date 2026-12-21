import { errorResponse, fail, ProtocolError } from "../security/errors";
import { readBoundedJson, requestBodyLimit } from "./body";
import type { HttpContext } from "./context";
import { picturePath } from "./routes/account";
import { uploadPaths } from "./routes/attachments";
import { emojiPath } from "./routes/emojis";
import { hostedAccountPaths, isHostedAccountSignIn, isHostedAccountWrite, maxEncryptedAccountLength } from "./routes/hosted-accounts";

type Headers = Record<string, string | number | undefined>;
type RequestContext = { request: Request; set: { headers: Headers } };
type ErrorContext = { code: string | number; error: unknown; set: { status?: number | string } };

const pathOf = (request: Request) => new URL(request.url).pathname.replace(/\/$/, "");

/** Uploads that authenticate first and then read their body against their own limit. */
function readsOwnBody(path: string, method: string) {
  return (uploadPaths.has(path) && method === "POST") || (path === picturePath && method === "PATCH") ||
    (path === emojiPath && method === "POST");
}

function jsonBodyLimit(path: string, method: string) {
  return isHostedAccountWrite(path, method) ? maxEncryptedAccountLength + 256 : requestBodyLimit;
}

function preflight(set: RequestContext["set"]) {
  return new Response(null, { status: 204, headers: set.headers as HeadersInit });
}

/**
 * Hooks that run on every request before its route: proxy and origin checks, security headers,
 * CORS, sign-in rate limits and body size limits, plus the mapping of errors to API responses.
 */
export function createGuards({ config, hostedAccounts, clients, limitAuth }: HttpContext) {
  const origins = new Set(config.server.origins);
  const hostedWriteLimit = config.limits.hosted_account_requests_concurrent;
  const hostedWritesPerSource = Math.max(1, Math.floor(hostedWriteLimit / 4));
  const hostedWritesBySource = new Map<string, number>();
  let hostedWritesInProgress = 0;

  /** Encrypted account uploads are large, so only a few may be read at once, from each client and in total. */
  async function readHostedWrite(request: Request, limit: number) {
    const client = clients.of(request);
    const active = hostedWritesBySource.get(client) ?? 0;
    if (active >= hostedWritesPerSource || hostedWritesInProgress >= hostedWriteLimit) fail("RATE_LIMITED");
    hostedWritesBySource.set(client, active + 1);
    hostedWritesInProgress++;
    try {
      return await readBoundedJson(request, limit, () => fail("LIMIT"), { allowEmpty: true });
    } finally {
      hostedWritesInProgress--;
      const remaining = hostedWritesBySource.get(client)! - 1;
      if (remaining) hostedWritesBySource.set(client, remaining);
      else hostedWritesBySource.delete(client);
    }
  }

  return {
    onRequest({ request, set }: RequestContext) {
      const path = pathOf(request);
      const { method } = request;
      if (path === "/health" || path === "/ready") return;
      if (config.tls.mode === "proxy" && !clients.isTrustedProxy(clients.direct(request))) fail("FORBIDDEN");
      set.headers["cache-control"] = "no-store";
      set.headers["x-content-type-options"] = "nosniff";
      const origin = request.headers.get("origin");
      if (path.startsWith(hostedAccountPaths.prefix)) {
        // These routes use explicit credentials and are usable from any Korero client origin.
        set.headers["access-control-allow-origin"] = "*";
        if (method === "OPTIONS") {
          set.headers["access-control-allow-methods"] = "POST, OPTIONS";
          set.headers["access-control-allow-headers"] = "content-type";
          return preflight(set);
        }
      } else if (origin && origin !== new URL(request.url).origin) {
        if (!origins.has(origin)) fail("FORBIDDEN");
        set.headers["access-control-allow-origin"] = origin;
        set.headers.vary = "Origin";
        if (method === "OPTIONS") {
          set.headers["access-control-allow-methods"] = "GET, POST, PATCH, DELETE, OPTIONS";
          set.headers["access-control-allow-headers"] = "authorization, content-type";
          return preflight(set);
        }
      }
      if (isHostedAccountSignIn(path, method)) {
        const registering = path === hostedAccountPaths.register;
        if (registering) hostedAccounts.requireOpenRegistration();
        limitAuth(request, registering);
      }
      const ownLimit = (uploadPaths.has(path) || path === emojiPath) && method === "POST";
      if (!ownLimit && Number(request.headers.get("content-length")) > jsonBodyLimit(path, method)) fail("LIMIT");
    },

    /** Bounds every body by bytes read, not by the client's `content-length`, before it is parsed. */
    async onParse({ request }: { request: Request }) {
      const path = pathOf(request);
      if (readsOwnBody(path, request.method)) return;
      const limit = jsonBodyLimit(path, request.method);
      if (isHostedAccountWrite(path, request.method)) return readHostedWrite(request, limit);
      return readBoundedJson(request, limit, () => fail("LIMIT"), { allowEmpty: true });
    },

    onError({ code, error, set }: ErrorContext) {
      const parseCause = code === "PARSE" && error instanceof Error && error.cause instanceof ProtocolError ? error.cause : undefined;
      const response = code === "NOT_FOUND" ? errorResponse(new ProtocolError("NOT_FOUND")) :
        code === "VALIDATION" || code === "PARSE" && !parseCause ? { status: 400, error: { code: "INVALID_REQUEST", message: "Invalid request" } } :
        errorResponse(parseCause ?? error);
      set.status = response.status;
      return { error: response.error };
    },
  };
}
