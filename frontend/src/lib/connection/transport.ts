import { t } from "#lib/i18n";
import { webTransport, type ServerSocket } from "korero-chat/source";
import { Channel } from "@tauri-apps/api/core";
import { Capacitor, registerPlugin, type PluginListenerHandle } from "@capacitor/core";
import { call, desktopApp, watchDesktop } from "./platform";
import { invokeHost, tauriApp } from "./tauri";

export interface CertificateContact { origin: string; fingerprint: string; publiclyTrusted: boolean; legacyFingerprint?: string }

type SocketEvent = { id: number; type: "open" | "message" | "error" | "close"; data?: string; code?: number; reason?: string };
type NativeRequest = { url: string; method: string; headers: Record<string, string>; body?: Uint8Array; timeout: number };
type NativeResponse = { status: number; headers: Record<string, string>; body: string | Uint8Array };

/**
 * Android sends server traffic natively, so a private certificate can be pinned and
 * requests are not subject to WebView CORS.
 */
export const androidTransport = registerPlugin<{
  inspect(options: { origin: string }): Promise<CertificateContact>;
  allow(options: { origin: string; fingerprint: string | null }): Promise<void>;
  request(options: { origin: string; method: string; path: string; headers: Record<string, string>; body?: string; timeout: number }):
    Promise<NativeResponse>;
  open(options: { url: string }): Promise<{ id: number }>;
  send(options: { id: number; data: string }): Promise<void>;
  close(options: { id: number }): Promise<void>;
  addListener(event: "socket", listener: (event: SocketEvent) => void): Promise<PluginListenerHandle>;
}>("ServerTransport");

/** Server traffic sent by the host app instead of the page: the Electron main process or Android. */
interface NativeServer {
  inspect(origin: string): Promise<CertificateContact>;
  allow(origin: string, fingerprint: string | null): Promise<string>;
  request(request: NativeRequest): Promise<NativeResponse>;
  /** Opens a socket, passing its ID to `bind` before any event for it can arrive through `listen`. */
  open(url: string, bind: (id: number) => void): Promise<number>;
  send(id: number, data: string): Promise<void>;
  close(id: number): Promise<void>;
  listen(listener: (event: SocketEvent) => void): Promise<unknown>;
}

const android: NativeServer = {
  inspect: (origin) => androidTransport.inspect({ origin }),
  allow: (origin, fingerprint) => androidTransport.allow({ origin, fingerprint }).then(() => origin),
  request({ url, method, headers, body, timeout }) {
    const { origin, pathname, search } = new URL(url);
    return androidTransport.request({ origin, path: pathname + search, method, headers, timeout,
      body: body && new TextDecoder().decode(body) });
  },
  open: (url, bind) => androidTransport.open({ url }).then(({ id }) => {
    bind(id);
    return id;
  }),
  send: (id, data) => androidTransport.send({ id, data }),
  close: (id) => androidTransport.close({ id }),
  listen: (listener) => androidTransport.addListener("socket", listener),
};

let nextDesktopSocket = 0;
let tauriSocketEvent: ((event: SocketEvent) => void) | undefined;

const tauri: NativeServer = {
  inspect: (address) => invokeHost("inspect_server", { address }),
  allow: (origin, fingerprint) => invokeHost("prepare_server", { origin, fingerprint }),
  async request({ url, method, headers, body, timeout }) {
    const metadata: Record<string, string> = {
      "korero-url": url,
      "korero-method": method,
      "korero-timeout": String(timeout),
    };
    for (const name of ["accept", "authorization", "content-type"]) {
      if (headers[name]) metadata[`korero-${name}`] = headers[name];
    }
    const packet = await invokeHost<ArrayBuffer>("server_request", body ?? new Uint8Array(), metadata);
    const length = new DataView(packet).getUint32(0, true);
    if (length > packet.byteLength - 4) throw new Error(t("errors.connectionClosed"));
    const reply = JSON.parse(new TextDecoder().decode(new Uint8Array(packet, 4, length))) as Omit<NativeResponse, "body">;
    return { ...reply, body: new Uint8Array(packet, 4 + length) };
  },
  open: async (url, bind) => {
    const id = ++nextDesktopSocket;
    bind(id);
    const events = new Channel<Omit<SocketEvent, "id">>((event) => tauriSocketEvent?.({ id, ...event }));
    await invokeHost("socket_open", { id, url, events });
    return id;
  },
  send: (id, data) => invokeHost("socket_send", { id, data }),
  close: (id) => invokeHost("socket_close", { id }),
  listen: async (listener) => { tauriSocketEvent = listener; },
};

/** The Electron main process relays requests through an agent pinned to the approved certificate. */
const desktop: NativeServer = {
  inspect: (address) => call<CertificateContact>("inspect_server", { address }),
  allow: (origin, fingerprint) => call<string>("prepare_server", { origin, fingerprint }),
  request: (request) => call<NativeResponse>("server_request", request),
  // The page picks the ID, so no event can arrive for a socket it does not know yet.
  open: (url, bind) => {
    const id = ++nextDesktopSocket;
    bind(id);
    return call("socket_open", { id, url }).then(() => id);
  },
  send: (id, data) => call("socket_send", { id, data }),
  close: (id) => call("socket_close", { id }),
  listen: (listener) => watchDesktop<SocketEvent>("korero:socket", listener),
};

/** Whether server traffic goes through the host app rather than the page. */
export function nativeTransport() {
  return tauriApp() || desktopApp() || Capacitor.getPlatform() === "android";
}

function nativeServer() {
  return tauriApp() ? tauri : desktopApp() ? desktop : android;
}

/** Reads the certificate a server presents, without sending credentials. */
export function inspectNativeServer(origin: string) {
  return nativeServer().inspect(origin);
}

/** Accepts a certificate for later requests. A null fingerprint allows only a publicly trusted one. */
export function allowNativeServer(origin: string, fingerprint: string | null) {
  return nativeServer().allow(origin, fingerprint);
}

const emptyBody = new Set([101, 204, 205, 304]);

/** Sends a server request. Headers in `init` replace those on the request. */
export async function serverFetch(input: string | Request, init: RequestInit & { timeout: number }): Promise<Response> {
  const { timeout, ...options } = init;
  if (!nativeTransport()) return webTransport.fetch(input, init);
  const request = new Request(input, options);
  const body = request.method === "GET" || request.method === "HEAD" ? undefined : new Uint8Array(await request.arrayBuffer());
  const reply = await nativeServer().request({
    url: request.url, method: request.method, headers: Object.fromEntries(request.headers.entries()), body, timeout,
  });
  return new Response(emptyBody.has(reply.status) ? null : reply.body as BodyInit, { status: reply.status, headers: reply.headers });
}

const sockets = new Map<number, NativeSocket>();
let listening: Promise<unknown> | undefined;

/** The WebSocket members the browser session uses, backed by the native transport. */
class NativeSocket {
  readyState: WebSocket["readyState"] = WebSocket.CONNECTING;
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  onerror: (() => void) | null = null;
  onclose: (() => void) | null = null;
  private id: Promise<number>;
  private sending = Promise.resolve();

  constructor(url: string) {
    const native = nativeServer();
    listening ??= native.listen((event) => sockets.get(event.id)?.receive(event));
    let bound: number | undefined;
    this.id = listening.then(() => native.open(url, (id) => {
      bound = id;
      if (this.readyState !== WebSocket.CLOSED) sockets.set(id, this);
    })).then((id) => {
      if (this.readyState === WebSocket.CLOSED) void native.close(id);
      return id;
    });
    this.id.catch(() => {
      if (bound !== undefined) sockets.delete(bound);
      this.receive({ id: -1, type: "error" }).receive({ id: -1, type: "close" });
    });
  }

  private receive(event: SocketEvent) {
    if (this.readyState === WebSocket.CLOSED) return this;
    if (event.type === "open") {
      this.readyState = WebSocket.OPEN;
      this.onopen?.();
    } else if (event.type === "message") this.onmessage?.({ data: event.data ?? "" });
    else if (event.type === "error") this.onerror?.();
    else {
      this.readyState = WebSocket.CLOSED;
      sockets.delete(event.id);
      this.onclose?.();
    }
    return this;
  }

  send(data: string) {
    if (this.readyState !== WebSocket.OPEN) throw new Error(t("errors.connectionClosed"));
    this.sending = this.sending.then(async () => {
      if (this.readyState !== WebSocket.OPEN) return;
      await nativeServer().send(await this.id, data);
    }).catch(() => {
      this.onerror?.();
      this.close();
    });
  }

  close() {
    if (this.readyState === WebSocket.CLOSED) return;
    this.readyState = WebSocket.CLOSING;
    void this.id.then((id) => nativeServer().close(id)).catch(() => {});
  }
}

export function openServerSocket(url: string): ServerSocket {
  return nativeTransport() ? new NativeSocket(url) : webTransport.openSocket(url);
}
