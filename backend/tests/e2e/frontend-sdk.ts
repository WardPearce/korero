import assert from "node:assert/strict";
import { resolve, sep } from "node:path";
import { chromium, type Browser, type Page, _electron as electron } from "playwright";
import { fixture, until } from "../server";
import { fingerprint } from "../../src/security/tls";
import { LOBBY } from "../../src/database";

const frontend = resolve(import.meta.dir, "../../../frontend");
const dist = resolve(frontend, "dist");
if (!await Bun.file(resolve(dist, "index.html")).exists()) {
  throw new Error("Build the frontend with bun run build before running this test.");
}
const web = Bun.serve({ hostname: "127.0.0.1", port: 0, async fetch(request) {
  const path = resolve(dist, "." + new URL(request.url).pathname);
  if (path !== dist && !path.startsWith(dist + sep)) return new Response(null, { status: 404 });
  const file = Bun.file(path);
  return new Response(path !== dist && await file.exists() ? file : Bun.file(resolve(dist, "index.html")));
} });
const webOrigin = "http://127.0.0.1:" + web.port;
const pageErrors: string[] = [];
let browser: Browser | undefined;
let desktop: Awaited<ReturnType<typeof electron.launch>> | undefined;
let server: Awaited<ReturnType<typeof fixture>> | undefined;

const exactButton = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const menuItem = (page: Page, name: string) => page.locator('[data-slot="context-menu-content"][data-state="open"]')
  .getByRole("menuitem", { name, exact: true });
const channelLog = (page: Page) => page.getByRole("log", { name: "Channel messages" });
const directLog = (page: Page) => page.getByRole("log", { name: "Direct messages" });
async function openDirectMessage(page: Page, peer: string) {
  await channelLog(page).locator(".chat-author").filter({ hasText: peer }).last().click({ button: "right" });
  await menuItem(page, "Direct message").click();
}
const animatedGif = Buffer.from("R0lGODlhBAAEAIEAAP8AAAAAAAAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQAHgAAACwAAAAABAAEAAAICQABCBxIsCCAgAAh+QQBHgABACwAAAAABAAEAIEAAP8AAAAAAAAAAAAICQABCBxIsCCAgAA7", "base64");

function monitor(page: Page) {
  page.setDefaultTimeout(10000);
  page.on("pageerror", (error) => pageErrors.push(error.message)); page.on("console", (m) => { if (m.type() === "error" || m.type() === "warning") console.log("CONSOLE", m.type(), m.text().slice(0, 300)); });
}

function observeSuccessfulRequest(page: Page, kind: string, received: () => void) {
  page.on("websocket", (socket) => {
    const pending = new Set<number>();
    socket.on("framesent", ({ payload }) => {
      if (typeof payload !== "string") return;
      const frame = JSON.parse(payload);
      if (frame.type === kind) pending.add(frame.id);
    });
    socket.on("framereceived", ({ payload }) => {
      if (typeof payload !== "string") return;
      const frame = JSON.parse(payload);
      if (frame.type === "response" && pending.delete(frame.id) && frame.success === true) received();
    });
  });
}

async function enroll(page: Page, name: string, address: string, setupToken?: string, native = false) {
  monitor(page);
  if (!native) await page.goto(webOrigin);
  await exactButton(page, "Continue without an account").click();
  await page.getByRole("textbox", { name: "Username" }).fill(name);
  await exactButton(page, "Continue").click();
  await exactButton(page, "Connect to server").click();
  await page.getByRole("textbox", { name: "Server address or invitation link" }).fill(address);
  await exactButton(page, "Connect").click();
  if (native) await exactButton(page, "Trust and continue").click();
  if (setupToken) {
    await page.getByLabel("Server setup token").fill(setupToken);
    await exactButton(page, "Set up server").click();
  }
  try { await page.getByRole("heading", { name: "Lobby", exact: true }).waitFor(); }
  catch (e) { console.log("DEBUG URL", page.url()); console.log("DEBUG ERRORS", pageErrors); console.log("DEBUG TEXT", (await page.locator("body").innerText()).slice(0, 1500)); await page.screenshot({ path: "/tmp/korero-e2e-fail.png" }); throw e; }
}

async function send(page: Page, text: string, direct = false) {
  const composer = page.getByRole("textbox", { name: direct ? "Encrypted message" : "Channel message" });
  const box = composer.and(page.locator('textarea, input, [contenteditable="true"]'));
  await box.fill(text);
  await exactButton(page, direct ? "Send direct message" : "Send message").click();
  // Sending disables the box; focus returns to it once the message is on its way.
  await until(() => box.evaluate((element) => element === document.activeElement), Boolean);
}

async function verifyChatPreviews(sender: Page, reader: Page) {
  const metadata = (url: URL) => url.pathname === "/api/v1/chat/link-preview";
  const images = (url: URL) => url.pathname === "/api/v1/chat/link-preview/image";
  const videoUrl = "https://preview.example.test/sample.mp4";
  const log = channelLog(reader);
  let pendingMetadata = 0;
  let pendingImages = 0;
  let peakMetadata = 0;
  let peakImages = 0;
  const headers = { "access-control-allow-origin": webOrigin };
  await reader.route(metadata, async (route) => {
    if (route.request().method() === "OPTIONS") return route.continue();
    peakMetadata = Math.max(peakMetadata, ++pendingMetadata);
    const url = new URL(route.request().url()).searchParams.get("url")!;
    await Bun.sleep(30);
    pendingMetadata--;
    await route.fulfill({ headers, json: { preview: { url, kind: "page", title: "Example card", image: url + ".gif", icon: url + "-icon.gif" } } });
  });
  await reader.route(images, async (route) => {
    if (route.request().method() === "OPTIONS") return route.continue();
    peakImages = Math.max(peakImages, ++pendingImages);
    await Bun.sleep(120);
    pendingImages--;
    await route.fulfill({ headers, json: { mime: "image/gif", data: animatedGif.toString("base64") } });
  });
  await reader.route(videoUrl, (route) => route.abort());
  try {
    await send(sender, [1, 2, 3].map((index) => `https://preview.example.test/page-${index}`).join(" "));
    await until(() => log.locator('.chat-link-card img[src^="data:image/gif"]').count(), (count) => count === 6);
    assert.ok(peakMetadata <= 2);
    assert.ok(peakImages <= 4);

    await send(sender, videoUrl);
    const play = log.getByRole("button", { name: "Play sample.mp4", exact: true });
    await play.waitFor();
    assert.equal(await log.locator(".chat-video video").last().getAttribute("src"), null);
    const requested = reader.waitForRequest(videoUrl);
    await play.click();
    await requested;
  } finally {
    await reader.unroute(metadata);
    await reader.unroute(images);
    await reader.unroute(videoUrl);
  }
  console.log("PASS link and image queues render every preview, and embedded video waits for play");
}

async function verifyOlderHistory(log: ReturnType<typeof channelLog>, oldest: string, latest: string) {
  const older = log.getByText(oldest, { exact: true });
  assert.equal(await older.count(), 0);
  assert.ok(await log.getByText(latest, { exact: true }).isVisible());
  await log.evaluate((element) => { element.scrollTop = 0; });
  await until(() => log.evaluate((element) => element.scrollTop), (top) => top > 0);
  await log.evaluate((element) => { element.scrollTop = 0; });
  await older.waitFor();
  assert.equal(await log.getByText(latest, { exact: true }).count(), 0, "Offscreen history must be unmounted");
  await log.evaluate((element) => { element.scrollTop = element.scrollHeight; });
  await log.getByText(latest, { exact: true }).waitFor();
}

/** Formats a draft and copies and pastes it through the composer's right-click menu. */
async function verifyEditorMenu(page: Page) {
  const box = page.getByRole("textbox", { name: "Channel message" }).and(page.locator('[contenteditable="true"]'));
  const menu = page.getByRole("menu");
  await box.fill("Menu draft");
  await box.press("ControlOrMeta+a");
  await box.click({ button: "right", position: { x: 10, y: 10 } });
  await menu.getByRole("menuitemcheckbox", { name: /^Bold/ }).click();
  await menu.waitFor({ state: "hidden" });
  await box.locator("strong", { hasText: "Menu draft" }).waitFor();
  await box.press("ControlOrMeta+a");
  await box.click({ button: "right", position: { x: 10, y: 10 } });
  await menu.getByRole("menuitem", { name: /^Copy/ }).click();
  await menu.waitFor({ state: "hidden" });
  await box.press("End");
  // Past the end of the text, since right-clicking a word selects it.
  const { width } = (await box.boundingBox())!;
  await box.click({ button: "right", position: { x: width - 10, y: 10 } });
  assert.equal(await menu.getByRole("menuitem", { name: /^Copy/ }).isDisabled(), true);
  await menu.getByRole("menuitem", { name: /^Paste/ }).click();
  await menu.waitFor({ state: "hidden" });
  await until(() => box.textContent(), (text) => text === "Menu draftMenu draft");
  await until(() => box.evaluate((element) => element.contains(document.activeElement) || element === document.activeElement), Boolean);
  // Highlighting text opens the menu straight away.
  await box.locator("strong").first().dblclick();
  await menu.getByRole("menuitem", { name: /^Copy/ }).waitFor();
  assert.equal(await menu.getByRole("menuitem", { name: /^Copy/ }).isDisabled(), false);
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "hidden" });
  await until(() => box.evaluate((element) => element.contains(document.activeElement) || element === document.activeElement), Boolean);
  await box.fill("");
}

async function edit(page: Page, text: string, next: string, direct = false) {
  const log = direct ? directLog(page) : channelLog(page);
  await log.getByText(text, { exact: true }).click({ button: "right" });
  await menuItem(page, "Edit message").click();
  const composer = page.getByRole("textbox", { name: direct ? "Encrypted message" : "Channel message" });
  await composer.and(page.locator('textarea, input, [contenteditable="true"]')).fill(next);
  await exactButton(page, "Save edit").click();
  await log.getByText(next, { exact: true }).waitFor();
}

async function remove(page: Page, text: string, direct = false) {
  const log = direct ? directLog(page) : channelLog(page);
  await log.getByText(text, { exact: true }).click({ button: "right" });
  await menuItem(page, "Delete message").click();
  await exactButton(page, "Delete").click();
  await log.getByText(text, { exact: true }).waitFor({ state: "hidden" });
}

/** Holds the voice memo button for `ms`, then lets go; the fake microphone supplies a tone. */
async function holdVoiceMemo(page: Page, ms: number) {
  const button = exactButton(page, "Hold to record a voice memo");
  await until(() => button.isEnabled(), Boolean);
  const box = (await button.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(ms);
  await page.mouse.up();
}

/** Plays the first voice memo in `log` and waits for its length to be known and playback to start. */
async function playVoiceMemo(log: ReturnType<typeof channelLog>) {
  const play = log.getByRole("button", { name: /^Play voice-memo-.*\.(weba|ogg|m4a)$/ }).last();
  await play.click();
  const player = log.locator(".audio-attachment").last();
  await player.getByRole("button", { name: /^Pause voice-memo-/ }).waitFor();
  await player.locator(".audio-time").filter({ hasText: /^\d+:\d\d \/ 0:0[1-3]$/ }).waitFor();
}

async function safetyCode(page: Page, peer: string) {
  await openDirectMessage(page, peer);
  await exactButton(page, "Verify safety code").click();
  return (await page.getByRole("dialog", { name: "Compare safety codes" }).locator(".key-display").textContent())!.trim();
}

async function verify(page: Page, code: string) {
  const dialog = page.getByRole("dialog", { name: "Compare safety codes" });
  await dialog.getByLabel("Safety code from your contact").fill(code);
  await dialog.getByRole("button", { name: "Verify safety code", exact: true }).click();
  await dialog.waitFor({ state: "hidden" });
}

async function verifySocialActivities(alice: Page, bob: Page) {
  for (const page of [alice, bob]) await exactButton(page, "Join channel").click();
  await exactButton(alice, "Activities").click();
  await exactButton(alice, "Start Whiteboard").click();
  await exactButton(bob, "Open activity").click();
  await exactButton(bob, "Join activity").click();

  await exactButton(alice, "Text (T)").click();
  await exactButton(alice, "Add at view centre").click();
  await alice.getByRole("textbox", { name: "Object text" }).fill("Initial whiteboard text");
  await exactButton(alice, "Insert").click();
  const objects = exactButton(bob, "1 object");
  await objects.click();
  const select = bob.getByRole("combobox", { name: "Select an object" });
  await select.selectOption({ label: "Text 1 · Initial whiteboard text" });
  await exactButton(bob, "Edit text").click();
  const text = bob.getByRole("textbox", { name: "Object text" });
  assert.equal(await text.inputValue(), "Initial whiteboard text");
  await text.fill("Shared revision");
  await exactButton(bob, "Save text").click();
  await objects.click();
  await select.getByRole("option", { name: "Text 1 · Shared revision" }).waitFor({ state: "attached" });
  await objects.click();
  await exactButton(bob, "Undo").click();
  await objects.click();
  await select.getByRole("option", { name: "Text 1 · Initial whiteboard text" }).waitFor({ state: "attached" });
  await objects.click();
  await exactButton(bob, "Back to chat").click();
  await channelLog(bob).waitFor();
  await exactButton(bob, "Return to activity").click();
  await objects.waitFor();
  await exactButton(alice, "End activity").click();
  await alice.getByRole("dialog", { name: "End activity" }).getByRole("button", { name: "End activity", exact: true }).click();
  await channelLog(bob).waitFor();
  console.log("PASS collaborative Whiteboard creation, editing existing text, participant undo and reopening");

  const mediaRequests: string[] = [];
  const sponsorRequests: Page[] = [];
  for (const page of [alice, bob]) {
    await page.route(/^https:\/\/sponsor\.ajay\.app\/api\/skipSegments\?/, (route) => {
      sponsorRequests.push(page);
      const { searchParams } = new URL(route.request().url());
      assert.equal(searchParams.get("categories"), '["sponsor"]');
      return route.fulfill({ headers: { "access-control-allow-origin": "*" },
        json: searchParams.get("videoID") === "M7lc1UVf-VE"
          ? [{ UUID: "test-sponsor", category: "sponsor", segment: [3, 18], videoDuration: 120 }]
          : [] });
    });
    await page.route("https://www.youtube-nocookie.com/embed/**", (route) => {
      const url = route.request().url();
      mediaRequests.push(url);
      return route.fulfill({ contentType: "text/html", body: new URL(url).searchParams.get("controls") === "0"
        ? "<title>Test video</title>"
        : `<title>Test video</title>
          <div style="position:absolute;bottom:4px;right:8px">
            <button onclick="document.querySelector('details').open = true">YouTube settings</button>
            <details><summary>Settings</summary>
              <button onclick="this.textContent = 'Captions selected'">Captions</button>
              <button onclick="this.textContent = 'Quality selected'">Quality</button>
            </details>
          </div>` });
    });
    await page.route("https://www.youtube.com/iframe_api", (route) => route.fulfill({
      contentType: "application/javascript",
      body: `window.YT = { Player: class {
        constructor(frame, {events}) {
          this.frame = frame;
          this.position = 0;
          this.state = 2;
          this.rate = 1;
          this.volume = 100;
          this.muted = false;
          this.listeners = new Map();
          queueMicrotask(events.onReady);
        }
        addEventListener(type, listener) { this.listeners.set(type, listener); }
        emit(type, data) { this.listeners.get(type)?.({ data }); }
        getCurrentTime() { return this.position + (this.state === 1 ? (performance.now() - this.anchor) / 1000 : 0); }
        getDuration() { return 120; }
        getVideoLoadedFraction() { return 1; }
        getPlayerState() { return this.state; }
        getPlaybackRate() { return this.rate; }
        getAvailablePlaybackRates() { return [1, 2]; }
        seekTo(position) { this.position = position; this.anchor = performance.now(); }
        getOption() {}
        playVideo() { this.state = 1; this.anchor = performance.now(); this.emit("onStateChange", 1); }
        pauseVideo() { this.position = this.getCurrentTime(); this.state = 2; this.emit("onStateChange", 2); }
        setPlaybackRate(rate) { this.rate = rate; this.frame.dataset.rate = String(rate); this.emit("onPlaybackRateChange"); }
        getVolume() { return this.volume; }
        setVolume(volume) { this.volume = volume; this.frame.dataset.volume = String(volume); this.emit("onVolumeChange"); }
        isMuted() { return this.muted; }
        mute() { this.muted = true; this.emit("onVolumeChange"); }
        unMute() { this.muted = false; this.emit("onVolumeChange"); }
        destroy() { this.frame.remove(); }
      }, ready(callback) { callback(); } };`,
    }));
  }
  await exactButton(alice, "Activities").click();
  await exactButton(alice, "Start Watch Party").click();
  await alice.getByRole("textbox", { name: "YouTube or HTTPS video URL" }).fill("https://www.youtube.com/shorts/M7lc1UVf-VE");
  await exactButton(alice, "Add video").click();
  await until(() => mediaRequests.length, (count) => count > 0);
  assert.equal(await exactButton(alice, "Load video").count(), 0);
  await exactButton(alice, "Play").click();
  await exactButton(alice, "Pause").waitFor();
  await exactButton(bob, "Open activity").click();
  await exactButton(bob, "Join activity").click();
  assert.equal(await exactButton(bob, "Pause").isEnabled(), false);
  assert.equal(mediaRequests.length, 2);
  assert.ok(mediaRequests.every((url) => {
    const params = new URL(url).searchParams;
    return params.get("controls") !== "0" && params.get("fs") === "0";
  }));
  const scrubber = alice.getByRole("slider", { name: "Seek" });
  const observerScrubber = bob.getByRole("slider", { name: "Seek" });
  const seekTime = async (slider: typeof scrubber) => Number(await slider.getAttribute("aria-valuenow"));
  await until(() => seekTime(observerScrubber), (time) => time >= 18);
  await until(async () => Math.abs(await seekTime(scrubber) - await seekTime(observerScrubber)), (drift) => drift < 1);
  assert.equal(sponsorRequests.length, 1);
  assert.ok(sponsorRequests[0] === alice);
  assert.match((await scrubber.getAttribute("aria-valuetext")) ?? "", /of 2 minutes/);
  assert.ok(await observerScrubber.isDisabled());
  assert.equal(await alice.locator("video-neutral-skin media-pip-button").isVisible(), false);
  assert.equal(await alice.locator("video-neutral-skin media-captions-button").isVisible(), false);
  await exactButton(alice, "Settings").click();
  await alice.getByRole("menuitem", { name: /^Speed/ }).click();
  await alice.locator('media-playback-rate-radio-group [data-rate="2"]').click();
  await until(() => bob.locator("watch-party-player iframe").getAttribute("data-rate"), (rate) => rate === "2");
  await alice.locator("video-neutral-skin media-container").press("Escape");
  await alice.locator("video-neutral-skin media-container").press("ArrowDown");
  await until(() => alice.evaluate(() => localStorage.getItem("korero-watch-volume")), (value) => Number(value) === 0.95);
  assert.equal(await bob.evaluate(() => localStorage.getItem("korero-watch-volume")), null);
  await until(() => alice.locator("watch-party-player iframe").getAttribute("data-volume"), (volume) => volume === "95");
  const embedded = alice.frameLocator("watch-party-player iframe");
  await embedded.getByRole("button", { name: "YouTube settings" }).click();
  await embedded.getByRole("button", { name: "Captions", exact: true }).click();
  await embedded.getByRole("button", { name: "Quality", exact: true }).click();
  await embedded.getByRole("button", { name: "Captions selected" }).waitFor();
  await embedded.getByRole("button", { name: "Quality selected" }).waitFor();
  assert.equal(mediaRequests.length, 2, "YouTube settings must stay available without reloading playback");
  for (const label of ["Previous video", "Skip to next video", "Resynchronise"]) {
    assert.ok(await exactButton(alice, label).evaluate((button) => !!button.assignedSlot?.closest("media-controls-content")),
      `${label} belongs in the Video.js control bar`);
  }
  await exactButton(alice, "Pause").click();
  await exactButton(bob, "Play").waitFor();
  await until(() => scrubber.isEnabled(), Boolean);
  const rail = (await alice.locator("media-time-slider").boundingBox())!;
  await alice.mouse.move(rail.x + rail.width * 0.5125, rail.y + rail.height / 2);
  await alice.locator(".media-time-slider-value").getByText("1:01", { exact: true }).waitFor();
  await alice.mouse.down();
  await alice.mouse.move(rail.x + rail.width * 0.7625, rail.y + rail.height / 2);
  await alice.locator(".media-time-slider-value").getByText("1:31", { exact: true }).waitFor();
  assert.ok(await seekTime(observerScrubber) < 60);
  await alice.mouse.up();
  await until(() => seekTime(observerScrubber), (time) => time >= 91 && time < 92);
  await scrubber.press("Home");
  await until(() => seekTime(observerScrubber), (time) => time === 0);
  const queue = alice.locator(".watch-workspace .queue");
  if (!await queue.evaluate((element: HTMLDetailsElement) => element.open)) await queue.locator("summary").click();
  const skipSponsors = queue.getByRole("checkbox", { name: "Skip sponsors for everyone" });
  assert.ok(await skipSponsors.isChecked());
  await skipSponsors.click();
  await until(() => skipSponsors.isChecked(), (checked) => !checked);
  await alice.getByRole("textbox", { name: "YouTube or HTTPS video URL" }).fill("https://youtu.be/dQw4w9WgXcQ");
  await exactButton(alice, "Add video").click();
  await until(() => exactButton(alice, "Skip to next video").isEnabled(), Boolean);
  assert.ok(await exactButton(bob, "Skip to next video").isDisabled());
  await exactButton(alice, "Enter fullscreen").click();
  await exactButton(alice, "Exit fullscreen").waitFor();
  const player = alice.getByRole("region", { name: "Shared video", exact: true });
  const panel = player.locator("media-controls-content");
  const screen = player.locator(".screen");
  const height = (locator: typeof panel) => locator.evaluate((element) => element.getBoundingClientRect().height);
  const playingHeight = await height(screen);
  await exactButton(alice, "Play").click();
  await alice.mouse.move(1, 1);
  const controlsOpacity = () => panel.evaluate((element) => getComputedStyle(element).opacity);
  await until(controlsOpacity, (opacity) => opacity === "0");
  assert.equal(await height(screen), playingHeight, "YouTube fullscreen must keep the video and controls in place");
  const bounds = (await screen.boundingBox())!;
  await alice.mouse.move(bounds.x + bounds.width / 2, bounds.y + bounds.height + 10);
  await until(controlsOpacity, (opacity) => opacity === "1");
  const position = await until(() => seekTime(observerScrubber), (time) => time >= 4);
  assert.ok(position < 18, "Turning SponsorBlock off should let the party watch the sponsor");
  await exactButton(alice, "Skip to next video").click();
  await bob.getByRole("heading", { name: /dQw4w9WgXcQ/ }).waitFor();
  await exactButton(alice, "Exit fullscreen").waitFor();
  assert.ok(await exactButton(alice, "Previous video").isEnabled());
  await exactButton(alice, "Exit fullscreen").click();
  await exactButton(alice, "Enter fullscreen").waitFor();
  console.log("PASS Watch Party syncs playback and hides and restores the docked YouTube controls");
}

try {
  server = await fixture({ environment: {
    VOICE_SERVER_NAME: "SDK Test Server",
    VOICE_SERVER_ORIGINS: JSON.stringify([webOrigin]),
    VOICE_SERVER_REGISTRATION: "open",
    // Small enough to stay fast, but makes the app solve real registration proof-of-work.
    VOICE_AUTHENTICATION_REGISTRATION_WORK: "50",
    VOICE_AUTHENTICATION_ACCESS_SECONDS: "25",
    VOICE_MESSAGING_PER_MINUTE: "125",
  } });
  browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH,
    args: ["--ignore-certificate-errors-spki-list=" + fingerprint(server.ca).slice("sha256/".length),
      "--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream"],
  });
  const alice = await browser.newPage({ acceptDownloads: true });
  const bobContext = await browser.newContext({ acceptDownloads: true });
  const bob = await bobContext.newPage();
  const signals = new Set<string>();
  observeSuccessfulRequest(alice, "connection.renew", () => signals.add("renew"));
  alice.on("response", (response) => {
    if (response.ok() && response.url().endsWith("/api/v1/auth/refresh")) signals.add("refresh");
  });
  await enroll(alice, "Alice SDK", server.origin, server.setupToken);
  await enroll(bob, "Bobby SDK", server.origin);
  console.log("PASS local key generation, owner bootstrap, and member enrollment");
  await verifyChatPreviews(alice, bob);

  if (process.argv.includes("--activities-only")) {
    await verifySocialActivities(alice, bob);
    assert.deepEqual(pageErrors, []);
  } else {

  await exactButton(alice, "Server settings").click();
  await exactButton(alice, "Emojis & stickers").click();
  const library = alice.getByRole("region", { name: "Emojis & stickers" });
  const uploadImage = async (name: string) => {
    await library.getByRole("textbox", { name: "Name", exact: true }).fill(name);
    await library.getByLabel("Image", { exact: true }).setInputFiles({
      name: name + ".gif", mimeType: "image/gif", buffer: animatedGif,
    });
    await library.getByRole("button", { name: "Upload", exact: true }).click();
    await library.getByText(name, { exact: true }).waitFor();
  };
  await uploadImage("animated_wave");
  await library.getByRole("radiogroup", { name: "Kind" }).getByText("Sticker", { exact: true }).click();
  await uploadImage("animated_sticker");
  await exactButton(alice, "Back to chat").click();
  assert.equal(await exactButton(bob, "Server settings").count(), 0);

  await exactButton(bob, "Choose emoji").click();
  await exactButton(bob, "Server").click();
  await exactButton(bob, ":animated_wave:").click();
  await exactButton(bob, "Send message").click();
  await channelLog(alice).getByRole("img", { name: ":animated_wave:", exact: true })
    .evaluate((image: HTMLImageElement) => image.decode());
  await exactButton(bob, "Choose a sticker").click();
  await exactButton(bob, "animated_sticker").click();
  await channelLog(alice).getByRole("img", { name: "animated_sticker", exact: true })
    .evaluate((image: HTMLImageElement) => image.decode());
  console.log("PASS owner uploads animated media and a member sends a custom emoji and sticker");

  await send(alice, "SDK channel original");
  await channelLog(bob).getByText("SDK channel original", { exact: true }).waitFor();
  await edit(alice, "SDK channel original", "SDK channel edited");
  await channelLog(bob).getByText("SDK channel edited", { exact: true }).waitFor();
  await remove(alice, "SDK channel edited");
  await channelLog(bob).getByText("SDK channel edited", { exact: true }).waitFor({ state: "hidden" });
  await exactButton(alice, "Join channel").click();
  await exactButton(alice, "Leave channel").click();
  await exactButton(alice, "Join channel").waitFor();
  console.log("PASS channel subscription, live send/edit/delete, join, and leave");

  await alice.context().grantPermissions(["clipboard-read", "clipboard-write"], { origin: webOrigin });
  await verifyEditorMenu(alice);
  await send(alice, "Highlight this message");
  await channelLog(alice).getByText("Highlight this message", { exact: true }).dblclick({ position: { x: 20, y: 8 } });
  await alice.getByRole("menu").getByRole("menuitem", { name: "Copy selected text" }).click();
  assert.match(await alice.evaluate(() => navigator.clipboard.readText()), /^Highlight\s*$/);
  console.log("PASS the composer's right-click menu formats, copies, and pastes the draft, and highlighting opens the menus");

  async function setPin(text: string, pinned: boolean) {
    await channelLog(alice).getByText(text, { exact: true }).click({ button: "right" });
    await menuItem(alice, pinned ? "Pin message" : "Unpin message").click();
  }

  await send(alice, "First pinned message");
  await setPin("First pinned message", true);
  const historySender = await server.ws(await server.register("History sender"));
  try {
    for (let index = 1; index <= 100; index++) {
      await historySender.rpc("message.send", { channelId: LOBBY, text: `History message ${index}` });
    }
  } finally {
    historySender.close();
    await historySender.closed;
  }
  await send(alice, "Second pinned message");
  await setPin("Second pinned message", true);
  await bob.reload();
  await channelLog(bob).getByText("Second pinned message", { exact: true }).waitFor();
  const desktopViewport = bob.viewportSize()!;
  await bob.setViewportSize({ width: 390, height: 700 });
  const latestChannelMessage = channelLog(bob).getByRole("article").filter({ hasText: "Second pinned message" });
  await channelLog(bob).evaluate((log) => { log.scrollTop = log.scrollHeight; });
  await latestChannelMessage.click({ button: "right" });
  await menuItem(bob, "Reply").click();
  await bob.getByText("Replying to", { exact: false }).waitFor();
  const visibleAboveComposer = await latestChannelMessage.evaluate(async (message) => {
    // Allow the message log to respond to the taller composer.
    await new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    const log = message.closest('[role="log"]')!.getBoundingClientRect();
    const composer = document.querySelector('.chat-pane .composer')!.getBoundingClientRect();
    const latest = message.getBoundingClientRect();
    return latest.top >= log.top && latest.bottom <= Math.min(log.bottom, composer.top) + 1;
  });
  assert.ok(visibleAboveComposer, "The latest channel message should stay visible above the expanded mobile composer");
  await exactButton(bob, "Cancel reply").click();
  await bob.setViewportSize(desktopViewport);
  console.log("PASS the latest channel message stays visible when the mobile composer grows");
  const offlineMessage = channelLog(bob).getByRole("article").filter({
    has: bob.getByText("History message 100", { exact: true }),
  });
  await offlineMessage.waitFor();
  assert.equal(await offlineMessage.locator("strong").textContent(), "History sender");
  assert.equal(await channelLog(bob).getByText("First pinned message", { exact: true }).count(), 0);
  const pins = bob.getByRole("dialog", { name: "Pinned messages" });
  const pinRow = (text: string) => pins.getByRole("listitem").filter({ hasText: text });
  await exactButton(bob, "Pinned messages").click();
  await pinRow("First pinned message").getByRole("button", { name: "Jump", exact: true }).click();
  const jumped = channelLog(bob).getByRole("article").filter({ hasText: "First pinned message" });
  await jumped.waitFor();
  assert.ok(await jumped.evaluate((message) => document.activeElement === message));
  await exactButton(bob, "Back to latest").click();
  await exactButton(bob, "Pinned messages").click();
  await pinRow("Second pinned message").waitFor();
  await setPin("Second pinned message", false);
  await pinRow("Second pinned message").waitFor({ state: "hidden" });
  await exactButton(alice, "Pinned messages").click();
  await alice.getByRole("dialog", { name: "Pinned messages" }).getByRole("listitem").filter({ hasText: "First pinned message" })
    .getByRole("button", { name: "Jump", exact: true }).click();
  await remove(alice, "First pinned message");
  const aliceLatest = exactButton(alice, "Back to latest");
  if (await aliceLatest.isVisible()) await aliceLatest.click();
  await channelLog(alice).evaluate((element) => { element.scrollTop = element.scrollHeight; });
  await pins.getByText("This channel doesn't have any pinned messages… yet.", { exact: true }).waitFor();
  await bob.keyboard.press("Escape");
  console.log("PASS multiple channel pins, a channel reader's jump to old history, and live unpin and deletion");

  const search = bob.getByRole("dialog", { name: "Search messages" });
  await exactButton(bob, "Search messages").click();
  await search.getByRole("searchbox", { name: "Search messages" }).fill("history MESSAGE 1");
  // Highlights split the preview, so match the whole preview text rather than one run.
  const searchRow = search.getByRole("listitem").filter({ has: bob.locator(".search-body", { hasText: /^\s*History message 1\s*$/ }) });
  await searchRow.getByRole("button", { name: "Jump", exact: true }).click();
  const found = channelLog(bob).getByRole("article").filter({ has: bob.getByText("History message 1", { exact: true }) });
  await found.waitFor();
  assert.ok(await found.evaluate((message) => document.activeElement === message));
  // The oldest history message can still be in the loaded window, so earlier messages may not be shown.
  const latest = exactButton(bob, "Back to latest");
  if (await latest.isVisible()) await latest.click();
  console.log("PASS case-insensitive channel search and jump to an old result");

  await bob.reload();
  const log = channelLog(bob);
  await log.getByText("Second pinned message", { exact: true }).waitFor();
  await verifyOlderHistory(log, "History message 1", "Second pinned message");
  console.log("PASS older channel messages load on scroll and preserve the viewport");

  await send(alice, "Reply target");
  // The reply quotes the original, so match the message body rather than any text.
  const original = (page: Page) => channelLog(page).getByRole("article").filter({ has: page.locator(".chat-body", { hasText: /^\s*Reply target\s*$/ }) });
  const target = original(bob);
  await target.getByText("Reply target", { exact: true }).click({ button: "right" });
  await menuItem(bob, "Reply").click();
  await bob.getByText("Replying to", { exact: false }).waitFor();
  await bob.getByRole("textbox", { name: "Channel message" }).pressSequentially("Answer for @Alic");
  await bob.getByRole("option", { name: /Alice SDK/ }).click();
  await exactButton(bob, "Send message").click();
  const answer = channelLog(alice).getByRole("article").filter({ hasText: "Answer for" });
  await answer.getByRole("button", { name: /^Replying to Alice SDK: Reply target/ }).waitFor();
  await answer.locator(".chat-mention.mine", { hasText: "@Alice SDK" }).waitFor();
  assert.ok(await answer.evaluate((article) => article.classList.contains("mentioned")));
  const pill = answer.locator(".chat-mention", { hasText: "@Alice SDK" });
  await pill.hover();
  const card = alice.locator('[data-slot="popover-content"]', { hasText: "Alice SDK" });
  await card.getByText("Roles", { exact: true }).waitFor();
  await pill.click();
  await answer.locator(".chat-author").hover();
  await alice.locator('[data-slot="popover-content"]', { hasText: /Bob/ }).getByText("Roles", { exact: true }).waitFor();
  const aliceComposer = alice.getByRole("textbox", { name: "Channel message" });
  await aliceComposer.locator("[data-mention]", { hasText: "@Alice SDK" }).waitFor();
  await aliceComposer.fill("");
  console.log("PASS mention hover card shows roles and clicking it inserts the mention");

  const targetId = (await target.getAttribute("id"))!.replace("chat-message-", "");
  const reactor = await server.ws(await server.register("Reactor"));
  try {
    await reactor.rpc("message.react", { channelId: LOBBY, messageId: targetId, emoji: "👍", reacted: true });
  } finally {
    reactor.close();
    await reactor.closed;
  }
  await target.getByRole("button", { name: "👍 1 reaction", exact: true }).click();
  await target.getByRole("button", { name: "👍 2 reactions, including yours", exact: true }).waitFor();
  const aliceTarget = original(alice);
  await aliceTarget.getByRole("button", { name: "👍 2 reactions", exact: true }).waitFor();
  console.log("PASS reply with a picked mention, mention highlight, and live reaction toggles");

  await until(() => exactButton(alice, "Attach file").isEnabled(), Boolean);
  await alice.locator(".composer input[type=file]").setInputFiles({
    name: "sdk-e2e.txt", mimeType: "text/plain", buffer: Buffer.from("SDK attachment round trip"),
  });
  await exactButton(alice, "Send message").click();
  const download = bob.waitForEvent("download");
  await exactButton(bob, "sdk-e2e.txt").click();
  const downloaded = await download;
  assert.equal(downloaded.suggestedFilename(), "sdk-e2e.txt");
  assert.equal(await Bun.file((await downloaded.path())!).text(), "SDK attachment round trip");
  console.log("PASS attachment upload and cross-client download with byte equality");

  await until(() => exactButton(alice, "Attach file").isEnabled(), Boolean);
  await alice.locator(".composer input[type=file]").setInputFiles({
    name: "sdk-e2e.png", mimeType: "image/png",
    buffer: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64"),
  });
  await exactButton(alice, "Send message").click();
  const imagePreview = channelLog(bob).getByRole("button", { name: "View sdk-e2e.png", exact: true });
  await imagePreview.locator("img").evaluate((image: HTMLImageElement) => image.decode());
  await imagePreview.click();
  const viewer = bob.getByRole("dialog", { name: "sdk-e2e.png" });
  await exactButton(bob, "Zoom in").click();
  await viewer.getByRole("status").or(viewer.locator("output")).filter({ hasText: "125%" }).waitFor();
  await bob.keyboard.press("Escape");
  await viewer.waitFor({ state: "hidden" });

  const pixel = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
  await alice.locator(".composer input[type=file]").setInputFiles(["first", "second"].map((name) => ({
    name: `gallery-${name}.png`, mimeType: "image/png", buffer: pixel })));
  // Both drafts can be previewed before sending, stepping between them in the viewer.
  await exactButton(alice, "Preview gallery-first.png").click();
  const draftViewer = alice.getByRole("dialog", { name: "gallery-first.png" });
  await draftViewer.getByText("1 of 2", { exact: true }).waitFor();
  await alice.keyboard.press("ArrowRight");
  await alice.getByRole("dialog", { name: "gallery-second.png" }).waitFor();
  await alice.keyboard.press("Escape");
  await exactButton(alice, "Send message").click();
  const gallery = channelLog(bob).getByRole("list", { name: "Gallery of 2 files", exact: true });
  await gallery.getByRole("button", { name: "View gallery-second.png", exact: true }).click();
  await bob.getByRole("dialog", { name: "gallery-second.png" }).waitFor();
  await exactButton(bob, "Next").click();
  await bob.getByRole("dialog", { name: "gallery-first.png" }).waitFor();
  await bob.keyboard.press("Escape");
  await exactButton(bob, "gallery-second.png").waitFor();
  console.log("PASS multiple attachments previewed before sending and shown as one gallery");

  await holdVoiceMemo(alice, 100);
  await alice.getByRole("main").getByText("Hold the microphone button to record, then let go to send", { exact: true }).waitFor();
  await holdVoiceMemo(alice, 1800);
  await playVoiceMemo(channelLog(bob));
  console.log("PASS hold-to-record voice memo in a channel, tap hint, and inline playback");

  // Losing focus mid-hold cancels: the release may never arrive, and nothing must send on its own later.
  const memoButton = exactButton(alice, "Hold to record a voice memo");
  const memoBox = (await memoButton.boundingBox())!;
  const recordingStrip = alice.getByRole("status", { name: "Recording voice memo", exact: true });
  await alice.mouse.move(memoBox.x + memoBox.width / 2, memoBox.y + memoBox.height / 2);
  await alice.mouse.down();
  await recordingStrip.waitFor();
  await alice.evaluate(() => window.dispatchEvent(new Event("blur")));
  await recordingStrip.waitFor({ state: "hidden", timeout: 2000 });
  await alice.mouse.up();
  // An upload that fails keeps the memo in the draft, so Send retries it.
  await alice.route("**/api/v1/chat/attachments", (route) => route.abort());
  await holdVoiceMemo(alice, 1200);
  await alice.getByRole("list", { name: "1 file to send", exact: true }).waitFor();
  await alice.unroute("**/api/v1/chat/attachments");
  await exactButton(alice, "Send message").click();
  await alice.getByRole("list", { name: "1 file to send", exact: true }).waitFor({ state: "hidden" });
  assert.equal(await channelLog(bob).locator(".audio-attachment").count(), 2);
  console.log("PASS voice memo cancels when focus is lost, and a failed upload stays in the draft");

  await send(alice, "Watch https://youtu.be/dQw4w9WgXcQ");
  // The embed waits for a click, so no YouTube frame exists until then.
  await channelLog(bob).getByRole("button", { name: "Play YouTube video", exact: true }).waitFor();
  assert.equal(await bob.locator("iframe").count(), 0);
  console.log("PASS image attachment preview with zoomable viewer, and click-to-load YouTube embed");

  // A direct message opens from a chat author's member menu, so each side posts something to open it from.
  await send(bob, "Bob is here for a DM");
  await channelLog(alice).getByText("Bob is here for a DM", { exact: true }).waitFor();
  await send(alice, "Alice is here for a DM");
  await channelLog(bob).getByText("Alice is here for a DM", { exact: true }).waitFor();
  const codes = await Promise.all([safetyCode(alice, "Bobby SDK"), safetyCode(bob, "Alice SDK")]);
  assert.match(codes[0]!, /[a-f0-9]/i);
  assert.equal(codes[0], codes[1]);
  await Promise.all([verify(alice, codes[1]!), verify(bob, codes[0]!)]);
  await exactButton(bob, "Choose a sticker").click();
  await exactButton(bob, "animated_sticker").click();
  await directLog(alice).getByRole("img", { name: "animated_sticker", exact: true })
    .evaluate((image: HTMLImageElement) => image.decode());
  console.log("PASS custom sticker in an encrypted direct message");
  await send(alice, "SDK private original", true);
  await directLog(bob).getByText("SDK private original", { exact: true }).waitFor();
  await edit(alice, "SDK private original", "SDK private edited", true);
  await directLog(bob).getByText("SDK private edited", { exact: true }).waitFor();
  await remove(alice, "SDK private edited", true);
  await directLog(bob).getByText("SDK private edited", { exact: true }).waitFor({ state: "hidden" });
  console.log("PASS direct-peer lookup, safety-code verification, encrypted send/edit/delete");

  const secret = "Encrypted direct attachment round trip";
  // Dropped on the conversation rather than picked, so the drop zone is covered too.
  const dropped = await alice.evaluateHandle((text) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File([text], "direct-e2e.txt", { type: "text/plain" }));
    return transfer;
  }, secret);
  const pane = alice.getByRole("region", { name: "Direct conversation" });
  await pane.dispatchEvent("dragover", { dataTransfer: dropped });
  await alice.getByText("Drop files to send encrypted to Bobby SDK", { exact: true }).waitFor();
  await pane.dispatchEvent("drop", { dataTransfer: dropped });
  await alice.getByRole("list", { name: "1 file to send", exact: true }).waitFor();
  await exactButton(alice, "Send direct message").click();
  const directDownload = bob.waitForEvent("download");
  await directLog(bob).getByRole("button", { name: "direct-e2e.txt", exact: true }).click();
  const directFile = await directDownload;
  assert.equal(directFile.suggestedFilename(), "direct-e2e.txt");
  assert.equal(await Bun.file((await directFile.path())!).text(), secret);
  console.log("PASS encrypted direct message attachment round trip");

  await holdVoiceMemo(alice, 1800);
  await playVoiceMemo(directLog(bob));
  console.log("PASS hold-to-record voice memo in an encrypted direct message");

  for (let index = 1; index <= 51; index++) await send(alice, `Direct history ${index}`, true);
  await directLog(bob).getByText("Direct history 51", { exact: true }).waitFor();
  await verifyOlderHistory(directLog(bob), "Direct history 1", "Direct history 51");
  console.log("PASS older direct messages load on scroll and preserve the viewport");

  await bob.close();
  await alice.getByText("This contact is offline. The server delivers your messages when they next connect.").waitFor();
  await send(alice, "SDK queued offline", true);
  await directLog(alice).getByText("SDK queued offline", { exact: true }).waitFor();
  const returnedBob = await bobContext.newPage();
  monitor(returnedBob);
  observeSuccessfulRequest(returnedBob, "direct.ack", () => signals.add("ack"));
  await returnedBob.goto(webOrigin);
  await openDirectMessage(returnedBob, "Alice SDK");
  await directLog(returnedBob).getByText("SDK queued offline", { exact: true }).waitFor();
  await until(() => signals.has("ack"), Boolean);
  console.log("PASS offline direct-message queue, reconnect, acknowledgement, and saved safety code");

  await returnedBob.reload();
  await exactButton(returnedBob, "Search DMs").click();
  await returnedBob.getByRole("searchbox", { name: "Search your direct messages" }).fill("QUEUED off");
  await returnedBob.getByRole("button", { name: /Alice SDK.*SDK queued offline/ }).click();
  const archived = directLog(returnedBob).getByRole("article").filter({ has: returnedBob.getByText("SDK queued offline", { exact: true }) });
  await archived.waitFor();
  assert.ok(await archived.evaluate((message) => document.activeElement === message));
  console.log("PASS local direct-message archive survives a reload and its search opens the conversation");
  await returnedBob.getByRole("link", { name: "Settings", exact: true }).click();
  await returnedBob.getByRole("link", { name: "Account", exact: true }).click();
  await returnedBob.getByRole("textbox", { name: "Display name" }).fill("Bobby Renamed");
  await exactButton(returnedBob, "Save name").click();
  await returnedBob.getByText("Display name updated.").waitFor();
  const profile = returnedBob.getByRole("region", { name: "Profile picture" });
  const profileFile = profile.locator("input[type=file]");
  await until(() => profileFile.isEnabled(), Boolean);
  const png = await returnedBob.evaluate(() => {
    const canvas = document.createElement("canvas");
    canvas.width = 64;
    canvas.height = 32;
    const context = canvas.getContext("2d")!;
    context.fillStyle = "#117575";
    context.fillRect(0, 0, canvas.width, canvas.height);
    return canvas.toDataURL("image/png").slice("data:image/png;base64,".length);
  });
  await profileFile.setInputFiles({
    name: "sdk-profile.png", mimeType: "image/png",
    buffer: Buffer.from(png, "base64"),
  });
  const crop = returnedBob.getByRole("dialog", { name: "Crop profile picture" });
  await crop.getByRole("button", { name: "Save", exact: true }).click();
  const pictureUpdate = profile.getByText("Profile picture updated.").or(profile.getByRole("alert"));
  assert.equal(await pictureUpdate.textContent(), "Profile picture updated.");
  const picture = returnedBob.waitForResponse((res) => res.ok() && /\/api\/v1\/account\/picture\//.test(res.url()));
  await returnedBob.reload();
  const { avatarId, data } = await (await picture).json();
  assert.ok(avatarId && data);
  const savedPng = Buffer.from(data, "base64");
  assert.equal(savedPng.readUInt32BE(16), 192);
  assert.equal(savedPng.readUInt32BE(20), 192);
  await exactButton(returnedBob, "Remove picture").click();
  await returnedBob.getByText("Profile picture removed.").waitFor();
  console.log("PASS profile picture crop, upload, reload and download, and removal");
  // An open direct conversation takes over the channel pane, so Alice returns to chat first.
  await exactButton(alice, "Back to chat").click();
  await alice.getByRole("button", { name: "Server settings", exact: true }).click();
  await alice.getByLabel("Message of the day").fill("SDK administration verified");
  await exactButton(alice, "Save settings").click();
  await alice.getByText("Server settings saved.").waitFor();
  await exactButton(alice, "Users").click();
  await alice.getByText("Bobby Renamed", { exact: true }).waitFor();
  await exactButton(alice, "Audit log").click();
  await alice.getByText("Updated message of the day", { exact: true }).waitFor();
  await exactButton(alice, "Metrics").click();
  await alice.getByText("Users online", { exact: true }).waitFor();
  await alice.getByRole("meter", { name: "Messages" }).waitFor();
  await exactButton(alice, "Users").click();
  const bobbyActions = exactButton(alice, "Actions for Bobby Renamed");
  await bobbyActions.click();
  await alice.getByRole("menuitem", { name: "Ban", exact: true }).click();
  await alice.getByRole("combobox", { name: "Ban Bobby Renamed for" }).click();
  await alice.getByRole("option", { name: "1 hour", exact: true }).click();
  await exactButton(alice, "Confirm ban").click();
  await alice.getByText("Banned Bobby Renamed.").waitFor();
  await exactButton(alice, "Audit log").click();
  const response = alice.waitForResponse((res) => res.ok() && res.url().endsWith("/api/v1/admin/accounts"));
  await exactButton(alice, "Users").click();
  const { accounts } = await (await response).json() as { accounts: { displayName: string; bannedUntil?: number | null }[] };
  const bannedUntil = accounts.find(({ displayName }) => displayName === "Bobby Renamed")?.bannedUntil;
  assert.ok(bannedUntil && bannedUntil > Date.now());
  await alice.getByText(/^Banned until /).waitFor();
  await bobbyActions.click();
  await alice.getByRole("menuitem", { name: "Unban", exact: true }).click();
  await exactButton(alice, "Confirm unban").click();
  await alice.getByText("Unbanned Bobby Renamed.").waitFor();
  await exactButton(alice, "Invitations").click();
  await exactButton(alice, "Create invitation").click();
  await alice.getByRole("textbox", { name: "Invitation link" }).waitFor();
  assert.ok((await alice.getByRole("textbox", { name: "Invitation link" }).inputValue()).startsWith(server.origin + "#"));
  console.log("PASS timed ban survives re-fetch, unban succeeds, invitation is created");
  await until(() => signals.has("refresh") && signals.has("renew"), Boolean, 25000);
  console.log("PASS access-token refresh and live socket renewal");
  console.log("PASS browser reload and session recovery, profile PATCH, settings PATCH, users and audit GET");

  const carol = await (await browser.newContext()).newPage();
  await enroll(carol, "Carol SDK", server.origin);
  await carol.getByRole("link", { name: "Settings", exact: true }).click();
  await carol.getByRole("link", { name: "Account", exact: true }).click();
  await carol.getByRole("heading", { name: "Carol SDK", exact: true }).waitFor();
  await carol.getByText("Local identity", { exact: true }).waitFor();
  const carolKey = await carol.locator(".settings-content .key-display code").textContent();
  assert.ok(carolKey);
  await exactButton(carol, "Sign out").click();
  await exactButton(carol, "Continue without an account").waitFor();
  await carol.reload();
  await exactButton(carol, "Continue without an account").click();
  await carol.getByRole("heading", { name: "Lobby", exact: true }).waitFor();
  await carol.getByRole("link", { name: "Settings", exact: true }).click();
  await carol.getByRole("link", { name: "Account", exact: true }).click();
  assert.equal(await carol.locator(".settings-content .key-display code").textContent(), carolKey);
  await carol.context().close();
  console.log("PASS local identity signs out to setup and continues locally with the same identity");

  if (process.argv.includes("--desktop")) {
    const desktopConfig = resolve(server.directory, "desktop-config");
    desktop = await electron.launch({
      executablePath: require(resolve(frontend, "node_modules/electron")),
      args: [frontend, "--user-data-dir=" + resolve(server.directory, "electron")],
      env: { ...process.env, XDG_CONFIG_HOME: desktopConfig },
    });
    const page = await desktop.firstWindow();
    await enroll(page, "Electron SDK", server.origin, undefined, true);
    await send(page, "SDK desktop mail");
    const desktopLog = channelLog(page);
    await desktopLog.getByText("SDK desktop mail", { exact: true }).waitFor();
    await verifyOlderHistory(desktopLog, "History message 1", "SDK desktop mail");
    console.log("PASS older channel messages load on scroll through the Electron relay");
    await verifyEditorMenu(page);
    console.log("PASS the composer's right-click menu copies and pastes through Electron's native edit commands");
    await exactButton(page, "Pinned messages").click();
    await page.getByRole("dialog", { name: "Pinned messages" }).getByText("This channel doesn't have any pinned messages… yet.").waitFor();
    await page.keyboard.press("Escape");
    await page.getByRole("link", { name: "Settings", exact: true }).click();
    await page.getByRole("link", { name: "Account", exact: true }).click();
    await page.getByRole("textbox", { name: "Display name" }).fill("Electron Renamed");
    await exactButton(page, "Save name").click();
    await page.getByText("Display name updated.").waitFor();
    console.log("PASS Electron certificate approval, desktop chat, and SDK HTTP through IPC");

    if (process.platform === "linux") {
      await page.getByRole("link", { name: "General", exact: true }).click();
      const startup = page.getByRole("checkbox", { name: "Start Korero.chat on boot" });
      const entry = Bun.file(resolve(desktopConfig, "autostart/korero-chat.desktop"));
      await startup.check();
      await page.getByText("Korero.chat will start when you sign in.").waitFor();
      assert.match(await entry.text(), /^Exec=.+$/m);
      await page.reload();
      await until(() => startup.isChecked(), Boolean);
      await startup.uncheck();
      await page.getByText("Korero.chat will no longer start when you sign in.").waitFor();
      assert.equal(await entry.exists(), false);
      console.log("PASS Linux startup preference creates, reloads, and removes its autostart entry");
    }
  }

  assert.deepEqual(pageErrors, []);
  }
} finally {
  await desktop?.close();
  await browser?.close();
  await server?.cleanup();
  web.stop(true);
}
