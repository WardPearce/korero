import { BlockList, isIP } from "node:net";

export const maxPreviewUrlLength = 2048;

const blocked = new BlockList();
for (const [network, prefix] of [
  ["0.0.0.0", 8], ["10.0.0.0", 8], ["100.64.0.0", 10], ["127.0.0.0", 8], ["169.254.0.0", 16], ["172.16.0.0", 12],
  ["192.0.0.0", 24], ["192.0.2.0", 24], ["192.88.99.0", 24], ["192.168.0.0", 16], ["198.18.0.0", 15],
  ["198.51.100.0", 24], ["203.0.113.0", 24], ["224.0.0.0", 4], ["240.0.0.0", 4],
] as const) blocked.addSubnet(network, prefix, "ipv4");
// Global unicast IPv6 is 2000::/3. Within it, block documentation, Teredo, 6to4 and NAT64,
// whose embedded IPv4 addresses could point back at private networks.
const globalIpv6 = new BlockList();
globalIpv6.addSubnet("2000::", 3, "ipv6");
for (const [network, prefix] of [["2001::", 32], ["2001:db8::", 32], ["2002::", 16], ["64:ff9b::", 96]] as const) {
  blocked.addSubnet(network, prefix, "ipv6");
}

/** Whether an address is publicly routable, so the server may fetch from it on a client's behalf. */
export function isPublicAddress(address: string) {
  const mapped = address.toLowerCase().match(/^::ffff:(\d+\.\d+\.\d+\.\d+)$/);
  const ip = mapped ? mapped[1]! : address;
  const family = isIP(ip);
  if (family === 4) return !blocked.check(ip, "ipv4");
  if (family === 6) return globalIpv6.check(ip, "ipv6") && !blocked.check(ip, "ipv6");
  return false;
}

/** Accepts http and https URLs without credentials on their default ports, or on one of `ports`. */
export function previewableUrl(value: string, ports: readonly string[] = []) {
  if (value.length > maxPreviewUrlLength) return undefined;
  const url = URL.parse(value);
  if (!url || (url.protocol !== "https:" && url.protocol !== "http:") || url.username || url.password) return undefined;
  if (url.port && !ports.includes(url.port)) return undefined;
  url.hash = "";
  return url;
}
