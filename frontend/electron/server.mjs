import { X509Certificate } from "node:crypto";
import { Agent, request } from "node:https";
import { isIP } from "node:net";
import { checkServerIdentity, connect, getCACertificates } from "node:tls";
import WebSocket from "ws";

const timeout = 8000;
const methods = new Set(["GET", "POST", "PUT", "PATCH", "DELETE"]);
const forwardedHeaders = ["accept", "authorization", "content-type"];
const roots = [...new Set([...getCACertificates("default"), ...getCACertificates("system")])];

function hasExplicitPort(source) {
  const authority = source.slice(source.indexOf("//") + 2).split(/[/?#]/, 1)[0] ?? "";
  return authority.startsWith("[") ? authority.includes("]:") : authority.includes(":");
}

export function serverOrigin(address) {
  if (typeof address !== "string") throw new Error("Enter a valid server address.");
  const value = address.trim();
  const source = value.includes("://") ? value : `https://${value}`;
  const origin = URL.parse(source);
  if (!origin || origin.protocol !== "https:" || !origin.hostname || origin.username || origin.password ||
      origin.pathname !== "/" || origin.search || origin.hash) {
    throw new Error("Enter a server IP or host, with an optional port (default 8443).");
  }
  // Servers listen on 8443 unless the address names another port.
  if (!origin.port && !hasExplicitPort(source)) origin.port = "8443";
  return origin.origin;
}

export async function inspectServer(address) {
  const origin = serverOrigin(address);
  const url = new URL(origin);
  const host = url.hostname.replace(/^\[|\]$/g, "");
  // The probe only inspects the TLS handshake. Every HTTP and WebSocket request uses a verified agent.
  const certificate = await new Promise((resolve, reject) => {
    const socket = connect({
      host, port: Number(url.port || 443), servername: isIP(host) ? undefined : host,
      ca: roots, rejectUnauthorized: false, signal: AbortSignal.timeout(timeout),
    });
    socket.once("error", reject);
    socket.once("secureConnect", () => {
      const leaf = socket.getPeerCertificate();
      socket.destroy();
      if (!leaf?.raw) reject(new Error("The server did not present a certificate."));
      else resolve({ leaf: new X509Certificate(leaf.raw), trusted: socket.authorized && !checkServerIdentity(host, leaf) });
    });
  });
  const info = { origin, fingerprint: certificate.leaf.fingerprint256, publiclyTrusted: certificate.trusted };
  return { info, certificate: certificate.leaf };
}

export class Server {
  constructor({ info, certificate }, fingerprint) {
    if (fingerprint == null ? !info.publiclyTrusted : fingerprint !== info.fingerprint) {
      throw new Error("Review the server certificate before connecting.");
    }
    this.origin = info.origin;
    this.agent = new Agent({
      keepAlive: true, maxCachedSessions: 0, rejectUnauthorized: true, minVersion: "TLSv1.2",
      ca: info.publiclyTrusted ? roots : [certificate.toString()],
      allowPartialTrustChain: !info.publiclyTrusted,
      checkServerIdentity(host, leaf) {
        return checkServerIdentity(host, leaf) ??
          (fingerprint && leaf.fingerprint256 !== fingerprint ? new Error("The server certificate changed.") : undefined);
      },
    });
  }

  /** Sends one request and returns the raw response. The renderer's SDK handles the API itself. */
  request({ method, path, headers, body, timeout: limit }) {
    if (!methods.has(method) || typeof path !== "string") throw new Error("Invalid server request.");
    // The agent is pinned to this server's certificate, so requests stay on its origin.
    const url = new URL(path, this.origin);
    if (url.origin !== this.origin) throw new Error("Invalid server request.");
    const outgoing = {};
    for (const name of forwardedHeaders) if (typeof headers?.[name] === "string") outgoing[name] = headers[name];
    const payload = body == null ? undefined : Buffer.from(body);
    if (payload) outgoing["content-length"] = payload.length;
    const deadline = AbortSignal.timeout(Math.max(Number(limit) || timeout, 1000));
    return new Promise((resolve, reject) => {
      const outgoingRequest = request(url, { headers: outgoing, method, agent: this.agent, signal: deadline }, async (response) => {
        try {
          const chunks = [];
          for await (const chunk of response) chunks.push(chunk);
          const type = response.headers["content-type"];
          resolve({ status: response.statusCode, headers: type ? { "content-type": type } : {}, body: new Uint8Array(Buffer.concat(chunks)) });
        } catch (error) {
          reject(error);
        }
      });
      outgoingRequest.once("error", reject);
      outgoingRequest.end(payload);
    });
  }

  /** Opens the signaling socket through the pinned agent. */
  socket() {
    return new WebSocket(this.origin.replace(/^https:/, "wss:") + "/api/v1/ws",
      { agent: this.agent, maxPayload: 256 * 1024, handshakeTimeout: timeout, perMessageDeflate: false });
  }

  close() { this.agent.destroy(); }
}
