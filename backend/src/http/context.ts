import { Elysia } from "elysia";
import type { Config } from "../config";
import type { Auth } from "../modules/auth";
import type { HostedAccounts } from "../modules/hosted-accounts";
import type { Media } from "../modules/media";
import type { Realtime } from "../realtime";
import { RateLimit } from "../security/errors";
import { ClientAddresses } from "./client-address";

export type ServerInfo = { serverId: string; fingerprint?: string };

/** What every route module needs: the server's services and the shared request helpers. */
export type HttpContext = {
  config: Config;
  auth: Auth;
  hostedAccounts: HostedAccounts;
  media: Media;
  realtime: Realtime;
  info: ServerInfo;
  clients: ClientAddresses;
  /** The session behind the request's `authorization` header, or an `AUTH_FAILED` error. */
  bearer(request: Request): ReturnType<Auth["access"]>;
  /** Counts a sign-in or registration attempt against the client and server-wide limits, and returns the client key. */
  limitAuth(request: Request, register?: boolean): string;
};

export function createHttpContext(services: Omit<HttpContext, "clients" | "bearer" | "limitAuth">,
  peerAddress: (request: Request) => string | undefined): HttpContext {
  const { config, auth } = services;
  const authentication = new RateLimit(config.limits.auth_per_minute);
  const registration = new RateLimit(config.limits.registration_per_minute);
  const everyone = new RateLimit(Math.max(240, config.limits.auth_per_minute * 8, config.server.max_users * 4), 1);
  const clients = new ClientAddresses(config.server.trusted_proxies, peerAddress);
  return {
    ...services,
    clients,
    bearer: (request) => auth.access(request.headers.get("authorization")),
    limitAuth(request, register = false) {
      const client = clients.of(request);
      (register ? registration : authentication).take(client);
      everyone.take("auth");
      return client;
    },
  };
}

/**
 * A new group of routes. Every group shares these settings: request bodies are validated as sent,
 * so unknown properties are rejected rather than silently dropped.
 */
export const router = () => new Elysia({ normalize: false });
