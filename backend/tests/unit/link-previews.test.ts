import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { imageType, isPublicAddress, LinkPreviews, maxPreviewImageBytes, parsePost, parsePreview, previewableUrl, xPostId } from "../../src/modules/link-previews";
import { InFlight, ProtocolError } from "../../src/security/errors";

/** The smallest valid PNG: one transparent pixel. */
const pngBytes = Uint8Array.from(Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=", "base64"));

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
      largeImage: false, author: null, publishedAt: null, icon: null, video: null, post: null,
    });
  });

  test("reads card size, author, date, icon and video", async () => {
    const page = (head: string) => parsePreview(`<head>${head}</head>`, new URL("https://example.com/a/post"));
    const rich = await page(`<link rel="shortcut icon" href="/favicon.png?a=1&amp;b=2"><meta name="twitter:card" content="summary_large_image">
      <meta property="og:image" content="https://cdn.example/a.png"><meta name="author" content="Aroha Smith">
      <meta property="article:published_time" content="2026-01-02T03:04:05+13:00">
      <meta property="og:video:secure_url" content="https://cdn.example/clip.mp4"><meta property="og:video:type" content="video/mp4">`);
    expect(rich).toMatchObject({ largeImage: true, author: "Aroha Smith", publishedAt: "2026-01-01T14:04:05.000Z",
      icon: "https://example.com/favicon.png?a=1&b=2", video: "https://cdn.example/clip.mp4" });

    const wide = `<meta property="og:image" content="https://cdn.example/a.png"><meta property="og:image:width" content="1200"><meta property="og:image:height" content="630">`;
    expect((await page(wide)).largeImage).toBe(true);
    expect((await page(`${wide}<meta name="twitter:card" content="summary">`)).largeImage).toBe(false);
    expect((await page(`<meta property="og:title" content="t"><meta name="twitter:card" content="summary_large_image">`)).largeImage).toBe(false);

    const plain = await page(`<meta property="og:title" content="t"><meta property="article:author" content="https://example.com/me">
      <meta property="article:published_time" content="soon"><link rel="icon" href="http://example.com/i.png">
      <meta property="og:video" content="https://player.example/embed/1"><meta property="og:video:type" content="text/html">`);
    expect(plain).toMatchObject({ author: null, publishedAt: null, icon: null, video: null });
    expect((await page(`<meta name="twitter:creator" content="@aroha"><link rel="apple-touch-icon" href="/t.png">`)))
      .toMatchObject({ author: "@aroha", icon: "https://example.com/t.png" });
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

const fxPost = (overrides: Record<string, unknown> = {}) => ({
  url: "https://x.com/aroha/status/123", text: "  Kia ora\r\n\r\n\r\nkoutou  ", created_timestamp: 1767225600,
  replies: 1, retweets: 2, likes: -3,
  author: { name: "Aroha", screen_name: "aroha", avatar_url: "https://pbs.twimg.com/a.jpg" },
  media: { all: [
    { type: "photo", url: "https://pbs.twimg.com/p.jpg", width: 1200, height: 800 },
    { type: "video", url: "https://video.twimg.com/v.mp4", thumbnail_url: "https://pbs.twimg.com/t.jpg", width: 1920, height: 1080 },
    { type: "photo", url: "http://pbs.twimg.com/insecure.jpg" },
    { type: "audio", url: "https://example.com/a.mp3" },
  ] },
  ...overrides,
});

describe("X posts", () => {
  test("finds post IDs on X, Twitter and their mirrors", () => {
    for (const value of ["https://x.com/aroha/status/123", "https://twitter.com/aroha/status/123/photo/1", "https://mobile.x.com/aroha/statuses/123",
      "https://fxtwitter.com/aroha/status/123", "https://x.com/i/web/status/123", "https://x.com/i/status/123?s=20"]) {
      expect(xPostId(new URL(value))).toBe("123");
    }
    for (const value of ["https://x.com/aroha", "https://example.com/aroha/status/123", "https://x.com/aroha/status/abc",
      "https://x.com/a/b/status/123"]) {
      expect(xPostId(new URL(value))).toBeUndefined();
    }
  });

  test("reads posts and keeps only safe values", () => {
    expect(parsePost(fxPost({ quote: fxPost({ url: "https://x.com/rua/status/9", quote: fxPost() }) }))).toEqual({
      url: "https://x.com/aroha/status/123", authorName: "Aroha", authorHandle: "aroha", authorAvatar: "https://pbs.twimg.com/a.jpg",
      text: "Kia ora\n\nkoutou", publishedAt: "2026-01-01T00:00:00.000Z", replies: 1, reposts: 2, likes: null,
      media: [
        { type: "image", url: "https://pbs.twimg.com/p.jpg", thumbnail: null, width: 1200, height: 800 },
        { type: "video", url: "https://video.twimg.com/v.mp4", thumbnail: "https://pbs.twimg.com/t.jpg", width: 1920, height: 1080 },
      ],
      quote: expect.objectContaining({ url: "https://x.com/rua/status/9", quote: null }),
    });
    expect(parsePost(fxPost({ url: "https://evil.example/aroha/status/123" }))).toBeNull();
    expect(parsePost(fxPost({ author: { screen_name: "not a handle" } }))).toBeNull();
    expect(parsePost(fxPost({ created_timestamp: 1e15 }))?.publishedAt).toBeNull();
    expect(parsePost("nope")).toBeNull();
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
        if (pathname === "/photo.png") return new Response(pngBytes, { headers: { "content-type": "image/png" } });
        if (pathname === "/photo-redirect") return Response.redirect(`${base}/photo.png`, 302);
        if (pathname === "/disguised.png") return new Response("<svg onload=alert(1)>", { headers: { "content-type": "image/png" } });
        if (pathname === "/huge.png") return new Response(new Uint8Array(maxPreviewImageBytes + 1).fill(137), { headers: { "content-type": "image/png" } });
        if (pathname === "/json") return Response.json({ title: "no" });
        if (pathname === "/empty") return new Response("<html><head></head></html>", { headers: { "content-type": "text/html" } });
        if (pathname === "/fx/status/123") return Response.json({ code: 200, tweet: fxPost() });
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

  test("reads X posts from the API and previews the page when it has nothing", async () => {
    const previews = new LinkPreviews(true, {
      xApi: `${base}/fx/`,
      ports: [String(server.port)],
      allowAddress: (address) => address === "127.0.0.1",
      lookup: (hostname, _options, callback) => hostname === "preview.test" || hostname === "x.com"
        ? callback(null, [{ address: "127.0.0.1", family: 4 }])
        : callback(Object.assign(new Error("not found"), { code: "ENOTFOUND" }), []),
    });
    expect(await previews.preview("https://x.com/aroha/status/123")).toMatchObject({
      kind: "post", url: "https://x.com/aroha/status/123", title: "Aroha (@aroha)", description: "Kia ora koutou", siteName: "X",
      image: "https://pbs.twimg.com/p.jpg", largeImage: true, post: { authorHandle: "aroha", media: [{ type: "image" }, { type: "video" }] },
    });
    // The API has no post 456, so the page itself is read; nothing listens on loopback port 443, so it fails too.
    expect(await previews.preview("https://x.com/aroha/status/456")).toBeNull();
  });

  test("fetches preview images itself and returns only recognised image bytes", async () => {
    const previews = local();
    expect(await previews.image(`${base}/photo.png`)).toEqual({ mime: "image/png", data: Buffer.from(pngBytes).toString("base64") });
    expect(await previews.image(`${base}/photo-redirect`)).toMatchObject({ mime: "image/png" });
    for (const path of ["/disguised.png", "/huge.png", "/page", "/missing"]) {
      await expect(previews.image(`${base}${path}`)).rejects.toThrow("Resource not found");
    }
    const defaults = new LinkPreviews(true, { ports: [String(server.port)] });
    await expect(defaults.image(`http://127.0.0.1:${server.port}/photo.png`)).rejects.toThrow("Resource not found");
    await expect(defaults.image(`http://localhost:${server.port}/photo.png`)).rejects.toThrow("Resource not found");
    expect(() => new LinkPreviews(false).image("https://example.com/a.png")).toThrow(ProtocolError);
  });

  test("rejects invalid URLs and requests when disabled", () => {
    expect(() => local().preview("ftp://example.com/")).toThrow(ProtocolError);
    expect(() => new LinkPreviews(false).preview("https://example.com/")).toThrow(ProtocolError);
  });
});

describe("preview image checks", () => {
  test("recognises image formats by their bytes, not their claimed type", () => {
    expect(imageType(Buffer.from(pngBytes))).toBe("image/png");
    expect(imageType(Buffer.from([0xff, 0xd8, 0xff, 0xe0]))).toBe("image/jpeg");
    expect(imageType(Buffer.from("GIF89a......"))).toBe("image/gif");
    expect(imageType(Buffer.from("RIFF\0\0\0\0WEBPVP8 "))).toBe("image/webp");
    expect(imageType(Buffer.from("\0\0\0\x1cftypavif"))).toBe("image/avif");
    for (const bytes of ["<svg onload=alert(1)>", "<!doctype html>", "\0\0\0\x1cftypmp42", ""]) expect(imageType(Buffer.from(bytes))).toBeUndefined();
  });

  test("one account can wait on only a few requests at once", async () => {
    const inFlight = new InFlight(2);
    let release = () => {};
    const blocked = new Promise<void>((resolve) => { release = resolve; });
    const first = inFlight.run("a", () => blocked);
    const second = inFlight.run("a", () => blocked);
    await expect(inFlight.run("a", async () => "third")).rejects.toThrow("Too many requests");
    expect(await inFlight.run("b", async () => "other account")).toBe("other account");
    release();
    await Promise.all([first, second]);
    expect(await inFlight.run("a", async () => "after")).toBe("after");
  });
});
