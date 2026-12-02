import { isIP, SocketAddress } from "node:net";

/** Canonical text for an IP address, with IPv4-mapped IPv6 addresses unwrapped. */
export function normalizeIp(address: string) {
  const unwrapped = address.startsWith("::ffff:") && isIP(address.slice(7)) === 4 ? address.slice(7) : address;
  return SocketAddress.parse(isIP(unwrapped) === 6 ? `[${unwrapped}]:0` : `${unwrapped}:0`)?.address ?? "unknown";
}

/** The rate-limit key for an address. IPv6 hosts usually control a whole /64, so rate limits treat one as a single client. */
export function clientKey(address: string) {
  if (isIP(address) !== 6) return address;
  let text = address;
  const embedded = text.match(/(\d+)\.(\d+)\.(\d+)\.(\d+)$/);
  if (embedded) {
    const [a, b, c, d] = embedded.slice(1).map(Number) as [number, number, number, number];
    text = text.slice(0, -embedded[0].length) + `${((a << 8) | b).toString(16)}:${((c << 8) | d).toString(16)}`;
  }
  const [head = "", tail] = text.split("::");
  const left = head ? head.split(":") : [];
  const right = tail ? tail.split(":") : [];
  const groups = tail === undefined ? left : [...left, ...Array<string>(8 - left.length - right.length).fill("0"), ...right];
  return groups.slice(0, 4).map((group) => parseInt(group, 16).toString(16)).join(":") + "::/64";
}

/** Works out which client sent a request, looking through trusted reverse proxies. */
export class ClientAddresses {
  private readonly proxies: Set<string>;

  constructor(trustedProxies: readonly string[], private readonly peerAddress: (request: Request) => string | undefined) {
    this.proxies = new Set(trustedProxies.map(normalizeIp));
  }

  /** The address of the socket the request arrived on. */
  direct(request: Request) {
    return normalizeIp(this.peerAddress(request) ?? "");
  }

  isTrustedProxy(address: string) {
    return this.proxies.has(address);
  }

  /** The rate-limit key of the client that sent the request. */
  of(request: Request) {
    return this.resolve(request, this.direct(request));
  }

  /**
   * The client is the rightmost forwarded address that is not a trusted proxy. Entries to its
   * left were supplied by the client and are ignored.
   */
  resolve(request: Request, direct: string) {
    if (!this.proxies.has(direct)) return clientKey(direct);
    const hops = (request.headers.get("x-forwarded-for") ?? "").split(",").map((hop) => hop.trim()).filter(Boolean);
    for (let index = hops.length - 1; index >= 0; index--) {
      const hop = hops[index]!;
      if (!isIP(hop)) break;
      const address = normalizeIp(hop);
      if (!this.proxies.has(address)) return clientKey(address);
    }
    return clientKey(direct);
  }
}
