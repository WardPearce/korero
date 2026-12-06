import { createHash, X509Certificate } from "node:crypto";
import type { PeerCertificate, TLSSocket } from "node:tls";
import { webTransport, type ServerSocket, type Transport } from "korero-chat";
import { Agent, buildConnector, fetch as undiciFetch, WebSocket as UndiciWebSocket } from "undici";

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

function pinnedAgent({ fingerprint, ca }: TlsTrust) {
  if (!fingerprint) return new Agent({ connect: { ca } });
  // A pin replaces chain validation, as Korero's own clients do for self-signed servers.
  // Session resumption hides the peer certificate, so every handshake is a full one that can be checked.
  const connect = buildConnector({ rejectUnauthorized: false, maxCachedSessions: 0 });
  return new Agent({
    connect(options, callback) {
      connect(options, (error, socket) => {
        if (error || !socket) return callback(error ?? new Error("TLS connection failed"), null);
        const certificate = (socket as TLSSocket).getPeerCertificate?.(false) as PeerCertificate | undefined;
        const actual = certificate?.raw ? certificateFingerprint(certificate.raw) : undefined;
        if (actual !== fingerprint) {
          socket.destroy();
          return callback(new Error(`The server's TLS key does not match KORERO_TLS_FINGERPRINT (got ${actual ?? "none"}).`), null);
        }
        callback(null, socket);
      });
    },
  });
}

/** An SDK transport that trusts a pinned or private certificate. Without either it uses the runtime defaults. */
export function createTransport(trust: TlsTrust = {}): Transport {
  if (!trust.fingerprint && !trust.ca) return webTransport;
  const dispatcher = pinnedAgent(trust);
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
