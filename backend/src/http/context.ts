import { Elysia } from "elysia";
import type { Config } from "../config";
import type { Auth } from "../modules/auth";
import type { AuthClient } from "../modules/auth/identity-challenges";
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
  /** Counts a sign-in or registration attempt and returns the address and budget it was charged to. */
  limitAuth(request: Request, register?: boolean): AuthClient;
  /** Records that the request's client proved it holds valid credentials, see `ReturningClients`. */
  authenticated(request: Request): void;
};

/**
 * Client addresses that recently signed in or used a valid session. Sign-in attempts from them draw on their own
 * server-wide budget, so a flood of attempts from new addresses cannot lock out people who already use the server.
 * Held in memory, oldest first, so it is bounded and empty after a restart until people refresh their sessions.
 */
export class ReturningClients {
  private readonly clients = new Map<string, number>();

  constructor(private readonly lifetimeMs: number, private readonly maxClients = 65536) {}

  add(client: string, now = Date.now()) {
    this.clients.delete(client);
    while (this.clients.size >= this.maxClients) this.clients.delete(this.clients.keys().next().value!);
    this.clients.set(client, now + this.lifetimeMs);
  }

  has(client: string, now = Date.now()) {
    const expiresAt = this.clients.get(client);
    if (expiresAt !== undefined && expiresAt <= now) this.clients.delete(client);
    return expiresAt !== undefined && expiresAt > now;
  }
}

export function createHttpContext(services: Omit<HttpContext, "clients" | "bearer" | "limitAuth" | "authenticated">,
  peerAddress: (request: Request) => string | undefined): HttpContext {
  const { config, auth } = services;
  const authentication = new RateLimit(config.limits.auth_per_minute);
  const registration = new RateLimit(config.limits.registration_per_minute);
  const serverWide = Math.max(240, config.limits.auth_per_minute * 8, config.server.max_users * 4);
  const newcomers = new RateLimit(serverWide, 1);
  const returning = new RateLimit(serverWide, 1);
  const returningClients = new ReturningClients(config.authentication.refresh_seconds * 1000);
  const clients = new ClientAddresses(config.server.trusted_proxies, peerAddress);
  return {
    ...services,
    clients,
    bearer: (request) => auth.access(request.headers.get("authorization")),
    limitAuth(request, register = false) {
      const address = clients.of(request);
      (register ? registration : authentication).take(address);
      const known = returningClients.has(address);
      (known ? returning : newcomers).take("auth");
      return { address, returning: known };
    },
    authenticated(request) {
      returningClients.add(clients.of(request));
    },
  };
}

/**
 * A new group of routes. Every group shares these settings: request bodies are validated as sent,
 * so unknown properties are rejected rather than silently dropped.
 */
export const router = () => new Elysia({ normalize: false });
