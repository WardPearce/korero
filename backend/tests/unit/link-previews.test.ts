import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { isPublicAddress, LinkPreviews, parsePreview, previewableUrl } from "../../src/modules/link-previews";
import { ProtocolError } from "../../src/security/errors";

describe("link preview address checks", () => {
  test("only publicly routable addresses are allowed", () => {
    for (const address of ["93.184.216.34", "1.1.1.1", "2606:4700:4700::1111", "::ffff:8.8.8.8"]) {
      expect(isPublicAddress(address)).toBe(true);
    }
    for (const address of ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0",
      "224.0.0.1", "255.255.255.255", "::1", "::", "fe80::1", "fc00::1", "fd12::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1",
      "64:ff9b::7f00:1", "2002:7f00:1::1", "2001:db8::1", "ff02::1", "not-an-ip"]) {
      expect(isPublicAddress(address)).toBe(false);
    }
  });

  test("accepts web URLs on default ports without credentials", () => {
    expect(previewableUrl("https://example.com/page#part")?.href).toBe("https://example.com/page");
    expect(previewableUrl("http://example.com/")?.href).toBe("http://example.com/");
    for (const value of ["ftp://example.com/", "javascript:alert(1)", "https://user:pass@example.com/", "https://example.com:8443/",
      "not a url", `https://example.com/${"a".repeat(2100)}`]) {
      expect(previewableUrl(value)).toBeUndefined();
    }
    expect(previewableUrl("https://example.com:8443/", ["8443"])?.port).toBe("8443");
  });
});

describe("link preview metadata", () => {
  test("prefers OpenGraph values and resolves the image against the page", async () => {
    const preview = await parsePreview(`<!doctype html><html><head>
      <title>Fallback title</title>
      <meta property="og:title" content="Ko &amp; Rero &#8212; launch">
      <meta property="og:description" content="  A   voice-first
        server  ">
      <meta property="og:site_name" content="Korero">
      <meta property="og:image" content="/cover.png">
      <meta name="theme-color" content="#5CE0CC">
    </head><body></body></html>`, new URL("https://example.com/post"));
    expect(preview).toEqual({
      url: "https://example.com/post", kind: "page", title: "Ko & Rero — launch", description: "A voice-first server",
      siteName: "Korero", image: "https://example.com/cover.png", themeColor: "#5ce0cc",
    });
  });

  test("falls back to the title and description and drops insecure images", async () => {
    const preview = await parsePreview(`<head><title>Plain &lt;page&gt;</title><meta name="description" content="About">
      <meta name="twitter:image" content="http://example.com/a.png"><meta name="theme-color" content="red"></head>`,
      new URL("https://example.com/"));
    expect(preview.title).toBe("Plain <page>");
    expect(preview.description).toBe("About");
    expect(preview.image).toBeNull();
    expect(preview.themeColor).toBeNull();
  });

  test("truncates long values", async () => {
    const preview = await parsePreview(`<meta property="og:title" content="${"word ".repeat(100)}">`, new URL("https://example.com/"));
    expect(preview.title!.length).toBe(200);
    expect(preview.title!.endsWith("…")).toBe(true);
  });
});

describe("link preview fetching", () => {
  let server: ReturnType<typeof Bun.serve>;
  let base: string;
  beforeAll(() => {
    server = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch(request) {
        const { pathname } = new URL(request.url);
        if (pathname === "/page") {
          return new Response(`<html><head><meta property="og:title" content="Hello"><meta property="og:image" content="https://cdn.example/a.png"></head><body>${"x".repeat(10)}</body></html>`,
            { headers: { "content-type": "text/html; charset=utf-8" } });
        }
        if (pathname === "/redirect") return Response.redirect(`${base}/page`, 302);
        if (pathname === "/private-redirect") return Response.redirect("http://10.0.0.1/page", 302);
        if (pathname === "/loop") return Response.redirect(`${base}/loop`, 302);
        if (pathname === "/image") return new Response(new Uint8Array(8), { headers: { "content-type": "image/png" } });
        if (pathname === "/json") return Response.json({ title: "no" });
        if (pathname === "/empty") return new Response("<html><head></head></html>", { headers: { "content-type": "text/html" } });
        return new Response("missing", { status: 404 });
      },
    });
    base = `http://preview.test:${server.port}`;
  });
  afterAll(() => server.stop(true));

  // Resolves the test host name to loopback and treats only loopback as public.
  const local = () => new LinkPreviews(true, {
    ports: [String(server.port)],
    allowAddress: (address) => address === "127.0.0.1",
    lookup: (hostname, _options, callback) => hostname === "preview.test"
      ? callback(null, [{ address: "127.0.0.1", family: 4 }])
      : callback(Object.assign(new Error("not found"), { code: "ENOTFOUND" }), []),
  });

  test("reads a page and follows redirects to allowed hosts", async () => {
    const previews = local();
    expect(await previews.preview(`${base}/page`)).toMatchObject({ kind: "page", title: "Hello", image: "https://cdn.example/a.png" });
    expect(await previews.preview(`${base}/redirect`)).toMatchObject({ url: `${base}/page`, title: "Hello" });
  });

  test("reports direct media and ignores other responses", async () => {
    const previews = local();
    expect(await previews.preview(`${base}/image`)).toMatchObject({ kind: "image", url: `${base}/image` });
    expect(await previews.preview(`${base}/json`)).toBeNull();
    expect(await previews.preview(`${base}/empty`)).toBeNull();
    expect(await previews.preview(`${base}/missing`)).toBeNull();
    expect(await previews.preview(`${base}/loop`)).toBeNull();
  });

  test("refuses private addresses, including after a redirect", async () => {
    expect(await local().preview(`${base}/private-redirect`)).toBeNull();
    const defaults = new LinkPreviews(true, { ports: [String(server.port)] });
    expect(await defaults.preview(`http://127.0.0.1:${server.port}/page`)).toBeNull();
    expect(await defaults.preview(`http://localhost:${server.port}/page`)).toBeNull();
    expect(await defaults.preview(`http://[::1]:${server.port}/page`)).toBeNull();
  });

  test("rejects invalid URLs and requests when disabled", () => {
    expect(() => local().preview("ftp://example.com/")).toThrow(ProtocolError);
    expect(() => new LinkPreviews(false).preview("https://example.com/")).toThrow(ProtocolError);
  });
});
