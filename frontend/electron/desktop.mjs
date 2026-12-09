import { inspectServer, Server } from "./server.mjs";
import { GlobalShortcuts } from "./shortcuts.mjs";

const maxSockets = 32;

/**
 * Relays server traffic for the renderer, which runs the SDK. The main process only adds what a
 * page cannot do itself: pinning an approved certificate and skipping CORS.
 */
export class Desktop {
  #contacts = new Map();
  #servers = new Map();
  /** Open signaling sockets by renderer-chosen ID, with the page that owns each. */
  #sockets = new Map();
  #shortcuts = new GlobalShortcuts();
  #closed = false;

  constructor(emit) { this.emit = emit; }

  async #inspect(address) {
    const contact = await inspectServer(address);
    if (this.#contacts.size >= 64) this.#contacts.clear();
    this.#contacts.set(contact.info.origin, contact);
    return contact.info;
  }

  /** Accepts the inspected certificate for `origin`; a null fingerprint allows only a publicly trusted one. */
  #allow(origin, fingerprint) {
    const contact = this.#contacts.get(origin);
    this.#contacts.delete(origin);
    if (!contact) throw new Error("Check the server certificate first.");
    const server = new Server(contact, fingerprint);
    this.#forget(origin);
    this.#servers.set(origin, server);
    return origin;
  }

  /** Drops an origin's approval and the sockets that relied on it. */
  #forget(origin) {
    for (const [id, socket] of this.#sockets) if (socket.origin === origin) this.#closeSocket(id);
    this.#servers.get(origin)?.close();
    this.#servers.delete(origin);
  }

  #server(url) {
    const origin = URL.parse(url)?.origin;
    const server = origin && this.#servers.get(origin);
    if (!server) throw new Error("Check the server certificate first.");
    return server;
  }

  #open(owner, id, url) {
    if (!Number.isSafeInteger(id) || id <= 0 || this.#sockets.has(id)) throw new Error("Invalid socket.");
    if (this.#sockets.size >= maxSockets) throw new Error("Too many open server connections.");
    const parsed = URL.parse(url);
    if (parsed?.protocol !== "wss:" || parsed.pathname !== "/api/v1/ws" || parsed.search || parsed.hash) throw new Error("Invalid socket path.");
    const origin = `https://${parsed.host}`;
    const server = this.#server(origin);
    const socket = server.socket();
    this.#sockets.set(id, { socket, origin: server.origin, owner });
    const send = (event) => { if (this.#sockets.get(id)?.socket === socket) this.emit(owner, "korero:socket", { id, ...event }); };
    socket.once("open", () => send({ type: "open" }));
    socket.on("message", (data, binary) => {
      if (binary) socket.terminate();
      else send({ type: "message", data: data.toString() });
    });
    socket.on("error", () => send({ type: "error" }));
    socket.once("close", (code, reason) => {
      send({ type: "close", code, reason: reason.toString() });
      if (this.#sockets.get(id)?.socket === socket) this.#sockets.delete(id);
    });
  }

  #socket(owner, id) {
    const entry = this.#sockets.get(id);
    if (!entry || entry.owner !== owner) throw new Error("The server connection closed.");
    return entry.socket;
  }

  #closeSocket(id) {
    const entry = this.#sockets.get(id);
    if (!entry) return;
    entry.socket.terminate();
  }

  /** Closes the sockets a page opened, once it reloads or goes away. */
  release(owner) {
    for (const [id, { owner: current }] of this.#sockets) if (current === owner) this.#closeSocket(id);
  }

  async close() {
    this.#closed = true;
    this.#shortcuts.close();
    for (const origin of [...this.#servers.keys()]) this.#forget(origin);
  }

  async invoke(owner, command, args) {
    if (this.#closed) throw new Error("The desktop app is closing.");
    switch (command) {
      case "inspect_server": return this.#inspect(args.address);
      case "prepare_server": return this.#allow(args.origin, args.fingerprint);
      case "server_request": return this.#server(args.url).request({ ...args, path: args.url });
      case "socket_open": return this.#open(owner, args.id, args.url);
      case "socket_send": {
        const socket = this.#socket(owner, args.id);
        if (typeof args.data !== "string") throw new Error("Invalid socket message.");
        return new Promise((resolve, reject) => socket.send(args.data, (error) => error ? reject(error) : resolve()));
      }
      case "socket_close": return this.#closeSocket(args.id);
      case "configure_shortcuts": return this.#shortcuts.configure(args.shortcuts, (payload) => this.emit(owner, "korero:shortcut", payload));
      default: throw new Error("Unsupported desktop operation.");
    }
  }
}
