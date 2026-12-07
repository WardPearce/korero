import { createHash, X509Certificate } from "node:crypto";
import type { PeerCertificate, TLSSocket } from "node:tls";
import { webTransport, type ServerSocket, type Transport } from "korero-chat";
import { Agent, buildConnector, fetch as undiciFetch, WebSocket as UndiciWebSocket } from "undici";
import type { KnownServers } from "./known-servers.ts";

export interface TlsTrust {
  /** A Korero certificate pin in the server's `sha256/<base64 SPKI hash>` form. */
  fingerprint?: string;
  /** PEM certificates to trust in addition to the system store. */
  ca?: string;
}

/** The same pin Korero servers and clients use: SHA-256 over the certificate's SubjectPublicKeyInfo. */
export function certificateFingerprint(raw: Buffer) {
  const spki = new X509Certificate(raw).publicKey.export({ type: "spki", format: "der" });
  return "sha256/" + createHash("sha256").update(spki).digest("base64");
}

export function normalizeFingerprint(value: string) {
  const trimmed = value.trim();
  const body = trimmed.startsWith("sha256/") ? trimmed.slice("sha256/".length) : trimmed;
  if (!/^[A-Za-z0-9+/]{43}=$/.test(body)) throw new Error("KORERO_TLS_FINGERPRINT must look like sha256/<44 base64 characters>.");
  return "sha256/" + body;
}

export interface TrustEvents {
  /** A self-signed server key was trusted for the first time. */
  trustedNew?: (server: string, fingerprint: string) => void;
}

const peerFingerprint = (socket: TLSSocket) => {
  const certificate = socket.getPeerCertificate?.(false) as PeerCertificate | undefined;
  return certificate?.raw ? certificateFingerprint(certificate.raw) : undefined;
};

/**
 * Chooses how the server's certificate is trusted:
 * - `fingerprint`: the key must match the pin, as Korero's own clients do for self-signed servers;
 * - `ca`: normal validation against these extra CAs and the system store;
 * - neither: normal validation, and if that fails (a self-signed server), trust on first use through `knownServers`.
 */
function trustingAgent({ fingerprint, ca }: TlsTrust, knownServers?: KnownServers, events: TrustEvents = {}) {
  if (!fingerprint && (ca || !knownServers)) return new Agent({ connect: { ca } });
  // Verification happens after the handshake. Session resumption hides the peer certificate, so every handshake is a
  // full one that can be checked.
  const connect = buildConnector({ rejectUnauthorized: false, maxCachedSessions: 0 });
  return new Agent({
    connect(options, callback) {
      connect(options, (error, socket) => {
        if (error || !socket) return callback(error ?? new Error("TLS connection failed"), null);
        const tls = socket as TLSSocket;
        const actual = peerFingerprint(tls);
        const refuse = (reason: Error) => {
          socket.destroy();
          callback(reason, null);
        };
        if (fingerprint) {
          if (actual !== fingerprint) return refuse(new Error(`The server's TLS key does not match KORERO_TLS_FINGERPRINT (got ${actual ?? "none"}).`));
          return callback(null, socket);
        }
        // A certificate that validates normally (chain and host name) needs no pin, so routine renewals keep working.
        if (tls.authorized) return callback(null, socket);
        if (!actual) return refuse(new Error("The server sent no TLS certificate."));
        const server = `${options.hostname}:${options.port || 443}`;
        try {
          if (knownServers!.check(server, actual) === "new") events.trustedNew?.(server, actual);
        } catch (reason) {
          return refuse(reason as Error);
        }
        callback(null, socket);
      });
    },
  });
}

/**
 * An SDK transport using {@link trustingAgent}. Without a pin, CA file or known-servers store it uses the runtime's
 * defaults, which accept only publicly trusted certificates.
 */
export function createTransport(trust: TlsTrust = {}, knownServers?: KnownServers, events?: TrustEvents): Transport {
  if (!trust.fingerprint && !trust.ca && !knownServers) return webTransport;
  const dispatcher = trustingAgent(trust, knownServers, events);
  return {
    async fetch(input, { timeout, signal, ...options }) {
      const deadline = AbortSignal.timeout(timeout);
      const request = typeof input === "string" ? undefined : input;
      const body = options.body ?? (request && request.method !== "GET" && request.method !== "HEAD" ? await request.arrayBuffer() : undefined);
      const headers = new Headers(request?.headers);
      for (const [key, value] of new Headers(options.headers)) headers.set(key, value);
      const init = {
        method: options.method ?? request?.method, headers: Object.fromEntries(headers), body, redirect: "error" as const, dispatcher,
        signal: signal ? AbortSignal.any([signal, deadline]) : deadline,
      };
      return await undiciFetch(request?.url ?? input as string, init as Parameters<typeof undiciFetch>[1]) as unknown as Response;
    },
    openSocket(url) {
      return new UndiciWebSocket(url, { dispatcher }) as unknown as ServerSocket;
    },
  };
}
