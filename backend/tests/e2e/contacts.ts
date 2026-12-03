import assert from "node:assert/strict";
import { resolve, sep } from "node:path";
import { chromium, type Page } from "playwright";
import { fingerprint } from "../../src/security/tls";
import { fixture, until } from "../server";

const dist = resolve(import.meta.dir, "../../../frontend/dist");
assert.ok(await Bun.file(resolve(dist, "index.html")).exists(), "Build the frontend before running this test.");
const web = Bun.serve({ hostname: "127.0.0.1", port: 0, async fetch(request) {
  const path = resolve(dist, "." + new URL(request.url).pathname);
  if (path !== dist && !path.startsWith(dist + sep)) return new Response(null, { status: 404 });
  const file = Bun.file(path);
  return new Response(path !== dist && await file.exists() ? file : Bun.file(resolve(dist, "index.html")));
} });
const webOrigin = `http://127.0.0.1:${web.port}`;
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const log = (page: Page) => page.getByRole("log", { name: "Direct messages" });
const rail = (page: Page) => page.locator("#server-rail");
const contact = (page: Page, name: string) => rail(page).locator(".contact-row").filter({ hasText: name });
const menuItem = (page: Page, name: string) => page.getByRole("menuitem", { name, exact: true });
const errors: string[] = [];

/** Posts in the focused server's Lobby so other members can open a DM from the message's author. */
async function post(page: Page, server: string, text: string) {
  await rail(page).getByRole("button", { name: server, exact: true }).click();
  await page.getByRole("textbox", { name: "Channel message" }).and(page.locator('[contenteditable="true"], textarea, input')).fill(text);
  await button(page, "Send message").click();
  await page.getByRole("log", { name: "Channel messages" }).getByText(text, { exact: true }).waitFor();
}

/** Opens a direct message from a chat author's member menu on the given server. */
async function message(page: Page, server: string, peer: string) {
  await rail(page).getByRole("button", { name: server, exact: true }).click();
  await page.getByRole("log", { name: "Channel messages" }).locator(".chat-author").filter({ hasText: peer }).first().click({ button: "right" });
  await menuItem(page, "Direct message").click();
}

async function ownIdentity(page: Page, name: string) {
  page.setDefaultTimeout(12_000);
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(webOrigin);
  await button(page, "Continue without an account").click();
  await page.getByRole("textbox", { name: "Username" }).fill(name);
  await button(page, "Continue").click();
}

async function connect(page: Page, server: Awaited<ReturnType<typeof fixture>>, owner = false) {
  await button(page, "Connect to server").click();
  await page.getByRole("textbox", { name: "Server address or invitation link" }).fill(server.origin);
  await button(page, "Connect").click();
  if (owner) {
    await page.getByLabel("Server setup token").fill(server.setupToken);
    await button(page, "Set up server").click();
  }
  await rail(page).locator(`[data-server-origin="${server.origin}"] .rail-server[aria-current]`).waitFor();
  await page.getByRole("heading", { name: "Lobby", exact: true }).waitFor();
}

async function submitDm(page: Page, text: string) {
  await page.getByRole("textbox", { name: "Encrypted message" }).and(page.locator('[contenteditable="true"], input')).fill(text);
  await button(page, "Send direct message").click();
}

async function send(page: Page, text: string) {
  await submitDm(page, text);
  await log(page).getByText(text, { exact: true }).waitFor();
}

const serve = (name: string) => fixture({ environment: { VOICE_SERVER_NAME: name, VOICE_SERVER_ORIGINS: JSON.stringify([webOrigin]),
  VOICE_SERVER_REGISTRATION: "open", VOICE_MESSAGING_PERSISTENCE: "true" } });
let blue: Awaited<ReturnType<typeof serve>> | undefined;
let green: typeof blue;
let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
try {
  blue = await serve("Blue Server");
  green = await serve("Green Server");
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH,
    args: ["--ignore-certificate-errors-spki-list=" + [blue, green].map((server) => fingerprint(server.ca).slice("sha256/".length)).join(",")] });
  const alice = await browser.newPage();
  const bob = await browser.newPage();
  const blockedServers = new Set<string>();
  alice.on("websocket", (socket) => {
    const requests = new Set<number>();
    socket.on("framesent", ({ payload }) => {
      if (typeof payload !== "string") return;
      const frame = JSON.parse(payload);
      if (frame.type === "direct.block" && frame.payload.blocked) requests.add(frame.id);
    });
    socket.on("framereceived", ({ payload }) => {
      if (typeof payload !== "string") return;
      const frame = JSON.parse(payload);
      if (frame.type === "response" && frame.success && requests.delete(frame.id)) blockedServers.add(new URL(socket.url()).host);
    });
  });
  await ownIdentity(alice, "Alice Contacts");
  await ownIdentity(bob, "Bob Contacts");
  await connect(alice, blue, true);
  await connect(bob, blue);
  await connect(alice, green, true);
  await connect(bob, green);
  assert.equal(await rail(alice).locator(".contact-row").count(), 0, "Presence alone does not create a contact");
  await post(bob, "Blue Server", "Bob on Blue");
  await post(bob, "Green Server", "Bob on Green");
  assert.equal(await alice.locator("#channel-pane").getByRole("button", { name: "Direct messages", exact: true }).count(), 0);

  await message(alice, "Blue Server", "Bob Contacts");
  await send(alice, "First through Blue");
  await contact(bob, "Alice Contacts").locator('[aria-label="1 unread"]').waitFor();
  assert.ok(await rail(bob).getByRole("button", { name: "Blue Server", exact: true }).isVisible(),
    "Unread DMs belong to the contact and do not badge the server row");
  await contact(alice, "Bob Contacts").waitFor();
  // A server-local entry shows the server name until the peer answers the challenge.
  await contact(alice, "Bob Contacts").filter({ hasNotText: "Blue Server" }).click({ button: "right" });
  await menuItem(alice, "Direct message").locator("svg.lucide-message-circle").waitFor();
  await menuItem(alice, "Direct message").click();
  await button(alice, "Delivery routes, using Blue Server").click();
  await alice.locator(".route-list").getByText("Green Server", { exact: true }).waitFor();
  await alice.keyboard.press("Escape");
  await contact(bob, "Alice Contacts").filter({ hasNotText: "Blue Server" }).click();
  await log(bob).getByText("First through Blue", { exact: true }).waitFor();

  await contact(alice, "Bob Contacts").click({ button: "right" });
  await menuItem(alice, "Block user").click();
  await alice.getByText("You blocked Bob Contacts. Unblock them to exchange messages.", { exact: true }).waitFor();
  await until(() => blockedServers.size, (count) => count === 2);
  await submitDm(bob, "Blocked message");
  await bob.getByText("Operation not permitted", { exact: true }).waitFor();
  assert.equal(await log(alice).getByText("Blocked message", { exact: true }).count(), 0);
  await button(alice, "Conversation options").click();
  await menuItem(alice, "Unblock user").click();
  await alice.getByText("You blocked Bob Contacts. Unblock them to exchange messages.", { exact: true }).waitFor({ state: "hidden" });

  await rail(bob).getByRole("button", { name: "Disconnect from Blue Server", exact: true }).click();
  await button(alice, "Delivery routes, using Green Server").waitFor();
  await send(alice, "Second through Green");
  await log(bob).getByText("Second through Green", { exact: true }).waitFor();
  await log(alice).getByText("via Blue Server", { exact: true }).waitFor();
  await log(alice).getByText("via Green Server", { exact: true }).waitFor();
  await rail(alice).getByRole("button", { name: "Disconnect from Blue Server", exact: true }).click();
  await button(alice, "Delivery routes, using Green Server").waitFor();
  await log(alice).getByText("First through Blue", { exact: true }).waitFor();
  await send(alice, "Third after disconnecting Blue");
  await log(bob).getByText("Third after disconnecting Blue", { exact: true }).waitFor();
  await button(alice, "Conversation options").click();
  await menuItem(alice, "Close DM").click();
  await contact(alice, "Bob Contacts").waitFor({ state: "hidden" });
  await send(bob, "Reopen after incoming DM");
  await contact(alice, "Bob Contacts").waitFor();
  await contact(alice, "Bob Contacts").click({ button: "right" });
  await menuItem(alice, "Close DM").click();
  await contact(alice, "Bob Contacts").waitFor({ state: "hidden" });
  await message(alice, "Green Server", "Bob Contacts");
  await button(alice, "Conversation options").waitFor();
  assert.equal(await contact(alice, "Bob Contacts").count(), 0, "Opening a closed DM does not restore the contact by itself");
  await send(alice, "Reopen after outgoing DM");
  assert.equal(await contact(alice, "Bob Contacts").count(), 1);
  assert.equal(await contact(bob, "Alice Contacts").count(), 1);
  const bobRow = contact(alice, "Bob Contacts");
  const onlineDot = bobRow.locator('.contact-presence[data-online="true"]');
  await onlineDot.waitFor();
  const heading = await rail(alice).locator(".contact-title").boundingBox();
  const name = await bobRow.locator(".contact-name").boundingBox();
  const row = await bobRow.boundingBox();
  assert.ok(heading && name && Math.abs(heading.x - name.x) < 1, "The disclosure title and contact name line up");
  assert.ok(row && row.height >= 36, "The contact row has a consistent click target");
  const onlineColor = await onlineDot.evaluate((dot) => getComputedStyle(dot).backgroundColor);
  await bob.close();
  const offlineDot = bobRow.locator('.contact-presence[data-online="false"]');
  await offlineDot.waitFor();
  assert.notEqual(await offlineDot.evaluate((dot) => getComputedStyle(dot).backgroundColor), onlineColor);
  assert.deepEqual(errors, []);
  console.log("PASS merged contacts, route failover, conversation menus, cross-server blocks, and reopening a closed DM");
} finally {
  await browser?.close();
  await Promise.all([blue?.cleanup(), green?.cleanup()]);
  web.stop(true);
}
