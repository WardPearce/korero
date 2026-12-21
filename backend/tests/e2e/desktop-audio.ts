import assert from "node:assert/strict";
import { resolve } from "node:path";
import { _electron as electron, chromium, type Locator, type Page } from "playwright";
import { fingerprint } from "../../src/security/tls";
import { fixture, until, type Snapshot } from "../server";
import type { harness } from "./browser";

declare global {
  interface Window {
    harness: typeof harness;
    koreroDesktop: { invoke<T>(command: string, args: Record<string, unknown>): Promise<T> };
    voiceConnections: RTCPeerConnection[];
    playbackLevels: Map<string, () => number>;
    capturedMicrophones: MediaStreamTrack[];
    screenCaptures: MediaStreamTrack[];
  }
}

const frontend = resolve(import.meta.dir, "../../../frontend");

const instrumentVoice = async (page: Page) => {
  await page.addInitScript(() => {
    window.capturedMicrophones = [];
    const getUserMedia = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
    navigator.mediaDevices.getUserMedia = async (constraints) => {
      const stream = await getUserMedia(constraints);
      window.capturedMicrophones.push(...stream.getAudioTracks());
      return stream;
    };
    const connections: RTCPeerConnection[] = [];
    window.voiceConnections = connections;
    window.RTCPeerConnection = new Proxy(window.RTCPeerConnection, {
      construct(target, args, newTarget) {
        const connection = Reflect.construct(target, args, newTarget) as RTCPeerConnection;
        connections.push(connection);
        return connection;
      },
    });
    // Packets arriving is not enough: Chromium can leave a remote track silent in Web Audio.
    const levels = new Map<string, () => number>();
    window.playbackLevels = levels;
    const createSource = AudioContext.prototype.createMediaStreamSource;
    AudioContext.prototype.createMediaStreamSource = function (stream) {
      const source = createSource.call(this, stream);
      const analyser = this.createAnalyser();
      const samples = new Float32Array(analyser.fftSize);
      source.connect(analyser);
      const track = stream.getAudioTracks()[0];
      if (track) levels.set(track.id, () => {
        analyser.getFloatTimeDomainData(samples);
        return Math.max(...samples.map(Math.abs));
      });
      return source;
    };
  });
};

async function seedAudio(page: Page, audio: Record<string, unknown>) {
  await page.waitForFunction(async () => (await indexedDB.databases()).some(({ name }) => name === "korero-device"), undefined, { polling: 50 });
  await page.evaluate(async (audio) => {
    await new Promise<void>((resolve, reject) => {
      const request = indexedDB.open("korero-device");
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        const database = request.result;
        const transaction = database.transaction(["local"], "readwrite");
        transaction.onerror = () => reject(transaction.error);
        transaction.oncomplete = () => { database.close(); resolve(); };
        const local = transaction.objectStore("local");
        local.put({ key: "capture:screen", value: { audioMode: "source" } });
        local.put({ key: "audio", value: audio });
      };
    });
  }, audio);
}

/** Signs in through the app's own connect flow, approving the test server's private certificate. */
async function enroll(page: Page, address: string, name = "Electron voice peer") {
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  try {
    await button("Continue without an account").click();
    await page.getByRole("textbox", { name: "Username" }).fill(name);
    await button("Continue").click();
    await button("Connect to a server").click();
    await page.getByRole("textbox", { name: "Server address or invitation link" }).fill(address);
    await button("Connect").click();
    await button("Trust and continue").click();
    await page.locator("button.channel-target").getByText("Lobby", { exact: true }).waitFor({ timeout: 20000 });
  } catch (error) {
    const body = await page.locator("body").innerText();
    throw new Error(`Could not enroll ${name} at ${page.url()}
${body.slice(0, 2000)}`, { cause: error });
  }
}

// Small enough to stay fast, but makes the desktop app and the browser peer solve real registration proof-of-work.
const server = await fixture({ environment: { VOICE_AUTHENTICATION_REGISTRATION_WORK: "50" } });
async function encryptedVoice(receiver: Page, owner: Awaited<ReturnType<typeof server.ws>>, access: string, pageErrors: Error[]) {
  const receiverName = "Electron voice peer";
  const state = () => owner.rpc<Omit<Snapshot, "channels"> & {
    channels: (Snapshot["channels"][number] & { e2ee: boolean })[];
    channelMembers: Record<string, { connectionId: string; displayName: string }[]>;
  }>("state.get");
  const listing = await server.call<{ accounts: { id: string; displayName: string }[] }>("/api/v1/admin/accounts", undefined, access);
  const account = listing.payload.accounts.find(({ displayName }) => displayName === receiverName);
  assert.ok(account, "The original Electron peer must be registered");
  await owner.rpc("role.add", { accountId: account.id, role: server.roleId("Administrator") });

  const create = async (name: string, enabled: boolean) => {
    await receiver.locator("#channel-pane").getByRole("button", { name: "Channel", exact: true }).click();
    const dialog = receiver.getByRole("dialog", { name: "Create a channel" });
    await dialog.getByRole("textbox", { name: "Channel name", exact: true }).fill(name);
    const encryption = dialog.getByRole("switch", { name: "End-to-end encrypted voice" });
    assert.equal(await encryption.getAttribute("aria-checked"), "true");
    if (!enabled) await encryption.press("Space");
    await dialog.getByRole("button", { name: "Create channel", exact: true }).click();
    await dialog.waitFor({ state: "hidden" });
    const channel = (await state()).channels.find((channel) => channel.name === name);
    assert.ok(channel);
    assert.equal(channel.e2ee, enabled);
    return channel;
  };

  const encrypted = await create("Encrypted desktop voice", true);
  await create("Plain desktop voice", false);
  await assert.rejects(owner.rpc("channel.join", { channelId: encrypted.id }), /E2EE_UNSUPPORTED/);

  const second = await electron.launch({
    executablePath: require(resolve(frontend, "node_modules/electron")),
    args: [frontend, "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream",
      "--user-data-dir=" + resolve(server.directory, "encrypted-sender")],
    env: { ...process.env, XDG_CONFIG_HOME: resolve(server.directory, "encrypted-sender-config") },
  });
  try {
    const sender = await second.firstWindow();
    sender.setDefaultTimeout(12000);
    await sender.setViewportSize({ width: 1200, height: 800 });
    sender.on("pageerror", (error) => pageErrors.push(error));
    const senderName = "Encrypted sender";
    await enroll(sender, server.origin, senderName);
    await instrumentVoice(sender);
    await seedAudio(sender, { transmitMode: "pushToTalk", talkShortcut: { keys: ["F9"] } });
    await sender.reload();
    await sender.locator("button.channel-target").getByText("Lobby", { exact: true }).waitFor({ timeout: 20000 });
    const senderConnection = async () => (await state()).channelMembers[encrypted.id]
      ?.find(({ displayName }) => displayName === senderName)?.connectionId;

    const join = async (page: Page) => {
      const row = page.locator("button.channel-target").filter({ hasText: encrypted.name });
      await row.getByText("End-to-end encrypted voice", { exact: true }).waitFor();
      await row.dblclick();
      await page.getByRole("button", { name: "Show call view", exact: true }).click();
      const call = page.getByRole("region", { name: "Call view", exact: true });
      await call.getByText("Encrypted", { exact: true }).waitFor();
      return call;
    };
    const receiverCall = await join(receiver);
    const senderCall = await join(sender);
    const playback = (page: Page, earlierTracks: string[] = []) => page.waitForFunction((earlier) => {
      const active = window.voiceConnections.filter(({ connectionState }) => connectionState === "connected");
      const transceivers = active.flatMap((connection) => connection.getTransceivers());
      const senders = transceivers.filter(({ currentDirection, sender }) =>
        (currentDirection === "sendonly" || currentDirection === "sendrecv") && sender.track?.readyState === "live")
        .map(({ sender }) => sender);
      const receivers = transceivers.filter(({ currentDirection, receiver }) =>
        (currentDirection === "recvonly" || currentDirection === "sendrecv") && receiver.track.readyState === "live")
        .map(({ receiver }) => receiver);
      return senders.length > 0 && receivers.length > 0 &&
        [...senders, ...receivers].every((endpoint) => endpoint.transform != null) &&
        receivers.some(({ track }) => !earlier.includes(track.id) && (window.playbackLevels.get(track.id)?.() ?? 0) > 0.01);
    }, earlierTracks, { timeout: 15000, polling: 50 }).catch(async (error) => {
      const diagnostics = await page.evaluate(async () => ({
        call: document.querySelector(".call-view")?.textContent?.trim(),
        connections: await Promise.all(window.voiceConnections.filter(({ connectionState }) => connectionState !== "closed").map(async (connection) => ({
          state: connection.connectionState,
          senders: connection.getSenders().map(({ track, transform }) => ({
            state: track?.readyState, enabled: track?.enabled, transformed: transform != null,
          })),
          receivers: connection.getReceivers().map(({ track, transform }) => ({
            state: track.readyState, muted: track.muted, transformed: transform != null,
            level: window.playbackLevels.get(track.id)?.(),
          })),
          packets: [...(await connection.getStats()).values()].filter(({ type }) => type === "inbound-rtp" || type === "outbound-rtp")
            .map(({ type, packetsReceived, packetsSent }) => ({ type, packetsReceived, packetsSent })),
        }))),
      }));
      throw new Error(`Encrypted audio did not play: ${JSON.stringify(diagnostics)}`, { cause: error });
    });
    const originalConnection = await until(senderConnection, Boolean);
    const talk = async (page: Page, key: string, receive: () => Promise<unknown>) => {
      await page.waitForFunction(() => window.voiceConnections.some((connection) => connection.connectionState === "connected" &&
        connection.getSenders().some(({ track, transform }) => track?.readyState === "live" && transform != null)),
      undefined, { polling: 50 });
      await page.bringToFront();
      await page.keyboard.down(key);
      try {
        await page.waitForFunction(() => window.voiceConnections.some((connection) => connection.connectionState === "connected" &&
          connection.getSenders().some(({ track, transform }) => track?.readyState === "live" && track.enabled && transform != null)),
        undefined, { polling: 50 });
        await receive();
      } finally {
        await page.keyboard.up(key);
      }
    };
    await talk(receiver, "F8", () => playback(sender));
    await talk(sender, "F9", () => playback(receiver));
    await receiverCall.getByText("Unverified", { exact: true }).waitFor();

    const submitCode = async (dialog: Locator, code: string) => {
      await dialog.getByLabel("Safety code from your contact").fill(code);
      await dialog.getByRole("button", { name: "Verify safety code", exact: true }).click();
    };
    await senderCall.getByRole("button", { name: "Verify", exact: true }).click();
    const senderCodeDialog = sender.getByRole("dialog", { name: `Verify ${receiverName}`, exact: true });
    const code = (await senderCodeDialog.locator(".key-display").innerText()).trim();
    await senderCodeDialog.getByRole("button", { name: "Back", exact: true }).click();
    const verifyReceiver = receiverCall.getByRole("button", { name: "Verify", exact: true });
    const receiverCodeDialog = receiver.getByRole("dialog", { name: `Verify ${senderName}`, exact: true });
    await verifyReceiver.click();
    await submitCode(receiverCodeDialog, (code[0] === "0" ? "1" : "0") + code.slice(1));
    await receiverCodeDialog.getByText(/The safety codes differ/).waitFor();
    await receiverCodeDialog.getByRole("button", { name: "Back", exact: true }).click();
    await receiverCall.getByText("Unverified", { exact: true }).waitFor();
    await verifyReceiver.click();
    await submitCode(receiverCodeDialog, code);
    await receiverCall.getByRole("button", { name: "Verified", exact: true }).waitFor();

    await receiver.getByRole("button", { name: "Show channel chat", exact: true }).click();
    await sender.getByRole("button", { name: "Show channel chat", exact: true }).click();
    const sendText = async (page: Page, text: string) => {
      await page.getByRole("textbox", { name: "Channel message" }).and(page.locator('[contenteditable="true"]')).fill(text);
      await page.getByRole("button", { name: "Send message", exact: true }).click();
    };
    const openDirectMessage = async (page: Page, name: string) => {
      await page.getByRole("log", { name: "Channel messages" }).locator(".chat-author")
        .filter({ hasText: name }).last().click({ button: "right" });
      await page.getByRole("menuitem", { name: "Direct message", exact: true }).click();
    };
    const message = "Channel text during encrypted voice";
    await sendText(sender, message);
    await receiver.getByText(message, { exact: true }).waitFor();

    await openDirectMessage(receiver, senderName);
    await receiver.getByRole("button", { name: "Safety code", exact: true }).click();
    const receiverDirectCode = receiver.getByRole("dialog", { name: "Compare safety codes", exact: true });
    assert.equal((await receiverDirectCode.locator(".key-display").innerText()).trim(), code);
    await receiverDirectCode.getByRole("button", { name: "Back", exact: true }).click();
    await receiver.getByRole("button", { name: "Back to chat", exact: true }).click();

    const reply = "Reply during encrypted voice";
    await sendText(receiver, reply);
    await sender.getByText(reply, { exact: true }).waitFor();
    await openDirectMessage(sender, receiverName);
    await sender.getByRole("button", { name: "Verify safety code", exact: true }).click();
    await submitCode(sender.getByRole("dialog", { name: "Compare safety codes", exact: true }), code);
    await sender.getByRole("button", { name: "Safety code", exact: true }).waitFor();
    await sender.getByRole("button", { name: "Back to chat", exact: true }).click();
    await sender.getByRole("button", { name: "Show call view", exact: true }).click();
    await senderCall.getByRole("button", { name: "Verified", exact: true }).waitFor();
    await sender.getByRole("button", { name: "Show channel chat", exact: true }).click();
    console.log("PASS encrypted calls and direct messages share safety codes");

    const earlierTracks = await receiver.evaluate(() => [...window.playbackLevels.keys()]);
    // The sender opens socket 1 after the reload. Terminating it exercises the normal reconnect and rejoin flow.
    await sender.evaluate(() => window.koreroDesktop.invoke("socket_close", { id: 1 }));
    await until(senderConnection, (connection) => Boolean(connection && connection !== originalConnection), 15000);
    await talk(sender, "F9", () => playback(receiver, earlierTracks));
    await sender.getByRole("button", { name: "Show call view", exact: true }).click();
    await senderCall.getByText("Encrypted", { exact: true }).waitFor();
    console.log("PASS end-to-end encrypted voice between desktop clients");
  } finally {
    await second.close();
  }
}
try {
  const ownerDevice = await server.owner();
  const owner = await server.ws(ownerDevice);
  const { channelId: whisperRoom } = await owner.rpc<{ channelId: string }>("channel.create", { name: "Whisper destination" });
  const bundle = await Bun.build({ entrypoints: [import.meta.dir + "/browser.ts"], target: "browser", format: "iife" });
  if (!bundle.success) throw new Error("Could not build the browser peer");
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH,
    args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors-spki-list=" + fingerprint(server.ca).slice("sha256/".length)] });
  try {
    const peer = await browser.newPage();
    await peer.goto(server.origin + "/api/v1/server/info");
    await peer.addScriptTag({ content: await bundle.outputs[0]!.text() });
    await peer.evaluate(() => window.harness.initialize("Chromium voice peer"));
    const app = await electron.launch({
      executablePath: require(resolve(frontend, "node_modules/electron")),
      args: [frontend, "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream",
        "--user-data-dir=" + resolve(server.directory, "electron")],
      env: { ...process.env, XDG_CONFIG_HOME: resolve(server.directory, "desktop-config") },
    });
    const pageErrors: Error[] = [];
    try {
      const page = await app.firstWindow();
      page.setDefaultTimeout(8000);
      await page.setViewportSize({ width: 1200, height: 800 });
      page.on("pageerror", (error) => pageErrors.push(error));
      page.on("console", (message) => {
        if (message.type() === "warning" && message.text().includes("FastEnhancer")) console.warn(message.text());
      });
      await instrumentVoice(page);
      await page.evaluate(async (origin) => {
        const { invoke } = window.koreroDesktop;
        const relay = (url: string) => invoke("server_request", { url, method: "GET", headers: {}, timeout: 8000 })
          .then(() => "allowed", (error: Error) => error.message);
        const { fingerprint } = await invoke<{ fingerprint: string }>("inspect_server", { address: origin });
        const rejected = await invoke("prepare_server", { origin, fingerprint: "" }).then(() => false, () => true);
        if (!rejected) throw new Error("Electron accepted an unapproved certificate");
        if (!(await relay(origin + "/api/v1/server/info")).includes("Check the server certificate first")) {
          throw new Error("Electron relayed a request to a server whose certificate was not approved");
        }
        await invoke("inspect_server", { address: origin });
        await invoke("prepare_server", { origin, fingerprint });
        if (!(await relay("https://localhost:1/api/v1/server/info")).includes("Check the server certificate first")) {
          throw new Error("Electron relayed a request to another origin");
        }
      }, server.origin);
      await seedAudio(page, { transmitMode: "pushToTalk", talkShortcut: { keys: ["F8"] } });
      // The seeded preferences load on start.
      await page.reload();
      await enroll(page, server.origin);
      const lobby = owner.state.channels.find(({ name }) => name === "Lobby")!;
      const channelId = lobby.id;
      const { targetAudioBitrate } = owner.state as Snapshot & { targetAudioBitrate: number };

      const throttled = () => app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.webContents.getBackgroundThrottling());
      if (!await throttled()) throw new Error("An idle desktop window must throttle background work");

      // A reload ends the page's sessions; the app signs in to the saved server again.
      await page.reload();
      await page.getByRole("heading", { name: "Lobby", exact: true }).waitFor({ timeout: 20000 });
      const joinChannel = (name: string) => page.locator("button.channel-target", { hasText: name }).first().dblclick();
      const producers = () => peer.evaluate(() => window.harness.rpc<{ connectionId: string; producerId: string }[]>("media.producers"));
      await joinChannel("Lobby");
      await until(throttled, (enabled) => enabled === false);
      // The peer is not publishing yet, so the only producer in the channel is Electron's.
      const producer = await until(async () => (await producers())[0], Boolean);
      if (!producer) throw new Error("Electron did not publish a producer");
      const { connectionId } = producer;
      const microphoneEnabled = (enabled: boolean) => page.waitForFunction((expected) => window.voiceConnections.some(
        (connection) => connection.getSenders().some(({ track }) => track?.readyState === "live" && track.enabled === expected)),
      enabled, { timeout: 8000 });
      await microphoneEnabled(false);
      await page.keyboard.down("F8");
      await microphoneEnabled(true);
      const decoded = await peer.evaluate((id) => window.harness.consume(id, false), producer.producerId);
      if (decoded.codec.toLowerCase() !== "audio/opus" || decoded.packets <= 0) throw new Error("Chromium did not decode Electron audio");
      await page.keyboard.up("F8");
      await microphoneEnabled(false);
      await peer.evaluate(() => window.harness.publish(false));
      await page.waitForFunction(async () => {
        for (const connection of window.voiceConnections) {
          for (const row of (await connection.getStats()).values()) {
            if (row.type === "inbound-rtp" && row.kind === "audio" && row.totalAudioEnergy > 0) return true;
          }
        }
        return false;
      }, undefined, { timeout: 8000 });
      await page.waitForFunction(() => window.voiceConnections.some((connection) => connection.getReceivers()
        .some(({ track }) => track.kind === "audio" && (window.playbackLevels.get(track.id)?.() ?? 0) > 0.01)),
      undefined, { timeout: 8000 }).catch(() => {
        throw new Error("Electron received remote audio but Web Audio rendered silence");
      });

      for (const audioBitrate of [32000, 128000, null]) {
        await owner.rpc("channel.edit", { channelId, audioBitrate });
        await page.waitForFunction((bitrate) => window.voiceConnections.some((connection) => connection.getSenders().some(
          (sender) => sender.track?.readyState === "live" && sender.getParameters().encodings[0]?.maxBitrate === bitrate)),
        audioBitrate ?? targetAudioBitrate, { timeout: 8000 });
        if (!(await producers()).some(({ producerId }) => producerId === producer.producerId)) {
          throw new Error("Changing the bitrate replaced the voice producer");
        }
      }

      await page.getByRole("link", { name: "Settings", exact: true }).click();
      await page.getByRole("link", { name: "Audio", exact: true }).click();
      const enhancedSuppression = page.getByRole("checkbox", { name: "Enhanced (FastEnhancer)" });
      const waitForSuppression = (enabled: boolean, browserSuppression: boolean) => page.waitForFunction(
        ({ enabled, browserSuppression }) => {
          const mic = window.capturedMicrophones.at(-1);
          return mic?.readyState === "live" && mic.enabled === enabled &&
            mic.getConstraints().noiseSuppression === browserSuppression;
        }, { enabled, browserSuppression }).catch(async (error) => {
          const captures = await page.evaluate(() => window.capturedMicrophones.map((mic) => ({
            state: mic.readyState, enabled: mic.enabled, constraints: mic.getConstraints(),
          })));
          throw new Error(`Expected microphone enabled=${enabled}, browser suppression=${browserSuppression}. Captures: ${JSON.stringify(captures)}`, { cause: error });
        });
      await enhancedSuppression.click();
      await waitForSuppression(false, false);
      await until(async () => (await producers()).some((entry) => entry.connectionId === connectionId &&
        entry.producerId !== producer.producerId), Boolean);
      await page.keyboard.down("F8");
      await waitForSuppression(true, false);
      await microphoneEnabled(true);
      await page.keyboard.up("F8");
      await waitForSuppression(false, false);
      await enhancedSuppression.click();
      await waitForSuppression(true, true);
      await page.getByRole("link", { name: "Back", exact: true }).click();

      const voiceControls = page.getByRole("group", { name: "Voice controls" }).first();
      await voiceControls.getByRole("button", { name: "Mute microphone", exact: true }).click();
      await until(async () => !(await producers()).some(({ connectionId: id }) => id === connectionId), Boolean);
      await voiceControls.getByRole("button", { name: "Unmute microphone", exact: true }).click();
      await until(async () => (await producers()).some(({ connectionId: id }) => id === connectionId), Boolean);
      await owner.rpc("channel.join", { channelId });
      await peer.evaluate((id) => window.harness.join(id), whisperRoom);
      await page.getByRole("button", { name: "Whisper to another channel" }).click();
      // Narrow windows mount a second voice toolbar in the mobile dock, so its closed dialog's fields also exist.
      const whisperDialog = page.getByRole("dialog", { name: "Channel whisper" });
      await whisperDialog.getByLabel("Target channel").click();
      await page.getByRole("option", { name: "Whisper destination", exact: true }).click();
      await whisperDialog.getByLabel("Activation").click();
      await page.getByRole("option", { name: "Toggle-to-talk", exact: true }).click();
      await whisperDialog.getByRole("button", { name: "Start whisper" }).click();
      const whisper = await until(async () => (await producers()).find((entry) => entry.connectionId === connectionId), Boolean);
      if (!whisper) throw new Error("Electron did not publish a whisper");
      await peer.evaluate((id) => window.harness.consume(id, false), whisper.producerId);
      const publicProducers = await owner.rpc<{ connectionId: string }[]>("media.producers");
      if (publicProducers.some((entry) => entry.connectionId === connectionId)) throw new Error("Public audio remained active during the whisper");
      await whisperDialog.getByRole("button", { name: "Stop whisper" }).click();
      await until(async () => !(await producers()).some(({ connectionId: id }) => id === connectionId), Boolean);
      await until(async () => (await owner.rpc<{ connectionId: string }[]>("media.producers"))
        .some((entry) => entry.connectionId === connectionId), Boolean);
      await microphoneEnabled(false);

      await whisperDialog.getByRole("button", { name: "Close dialog" }).click();
      await peer.evaluate((id) => window.harness.join(id), channelId);
      await peer.evaluate(() => window.harness.publish(false));
      await page.waitForFunction(() => window.voiceConnections.some((connection) => connection.getReceivers()
        .some(({ track }) => track.kind === "audio" && track.readyState === "live" &&
          (window.playbackLevels.get(track.id)?.() ?? 0) > 0.01)));
      const peerScreen = await peer.evaluate(() => window.harness.publishVideo(false, "screen"));
      const watch = page.getByRole("button", { name: "Join screenshare from Chromium voice peer’s screen" });
      await watch.click();
      const stopWatching = page.getByRole("button", { name: "Stop watching Chromium voice peer’s screen" });
      await stopWatching.waitFor();
      await page.waitForFunction(() => window.voiceConnections.some((connection) => connection.getReceivers()
        .some(({ track }) => track.kind === "video" && track.readyState === "live")));
      const linux = process.platform === "linux";
      await page.evaluate((linux) => {
        window.screenCaptures = [];
        navigator.mediaDevices.getDisplayMedia = async (options) => {
          if (linux && options?.audio) throw new DOMException("Invalid capture constraints", "AbortError");
          if (!linux && !options?.audio) throw new Error("Expected the saved screen source audio preference");
          const canvas = document.createElement("canvas");
          const context = canvas.getContext("2d")!;
          const stream = canvas.captureStream(10);
          const track = stream.getVideoTracks()[0]!;
          window.screenCaptures.push(track);
          // Simulate a picker returning unfiltered loopback with the call's incoming audio.
          const voice = window.voiceConnections.flatMap((connection) => connection.getReceivers())
            .map(({ track }) => track).find((track) => track.kind === "audio" && track.readyState === "live");
          if (voice) {
            const loopback = voice.clone();
            window.screenCaptures.push(loopback);
            stream.addTrack(loopback);
          }
          const timer = setInterval(() => {
            if (track.readyState === "ended") clearInterval(timer);
            else context.fillRect(0, 0, canvas.width, canvas.height);
          }, 100);
          return stream;
        };
      }, linux);
      async function shareScreen(button: string, controls = page) {
        await controls.getByRole("button", { name: button, exact: true }).click();
        const setup = controls.getByRole("dialog", { name: "Share screen" });
        await setup.getByRole("button", { name: "Choose source" }).click();
        const preview = setup.getByLabel("Source preview");
        const captureError = setup.getByRole("alert");
        await preview.or(captureError).first().waitFor();
        if (await captureError.isVisible()) throw new Error(await captureError.innerText());
        if (linux && button === "Screenshare") {
          const audioMode = setup.getByLabel("Screen share audio");
          if ((await audioMode.innerText()).trim() !== "No audio") {
            throw new Error("Expected the saved source audio preference to fall back to No audio on Linux");
          }
          await audioMode.click();
          if (await setup.getByRole("option", { name: "All audio" }).getAttribute("data-disabled") === null ||
              await setup.getByRole("option", { name: "Selected applications" }).getAttribute("data-disabled") !== null) {
            throw new Error("Expected Linux screen sharing to offer application audio and disable source audio");
          }
          await setup.getByRole("option", { name: "No audio" }).click();
        }
        await setup.getByRole("button", { name: "Go live" }).click();
        await setup.waitFor({ state: "hidden" });
      }
      const ownScreens = () => owner.rpc<{ screens: { connectionId: string; audioProducerId?: string }[] }>("state.get")
        .then(({ screens }) => screens.filter((entry) => entry.connectionId === connectionId));
      const activeScreens = () => ownScreens().then((screens) => screens.length);
      await shareScreen("Screenshare");
      const [screen] = await until(ownScreens, (screens) => screens.length === 1);
      if (screen?.audioProducerId) throw new Error("The screen share retransmitted incoming voice as capture audio");
      if (!(await page.evaluate(() => window.screenCaptures.some(
        (track) => track.kind === "audio" && track.readyState === "ended")))) {
        throw new Error("The screen share did not discard the unfiltered audio track");
      }
      const [screenGrid] = await Promise.all([
        page.waitForEvent("popup"),
        page.getByRole("button", { name: "Pop out screen shares" }).click(),
      ]);
      await screenGrid.waitForFunction(() => {
        return ["Your screen", "Chromium voice peer’s screen"].every((label) => {
          const video = document.querySelector<HTMLVideoElement>(`video[aria-label="${label}"]`);
          return video && video.videoWidth > 0 && !video.paused;
        });
      });
      await screenGrid.getByRole("button", { name: "Fullscreen", exact: true }).click();
      await screenGrid.waitForFunction(() => document.fullscreenElement === document.documentElement &&
        document.body.classList.contains("fullscreen"));
      await screenGrid.getByRole("button", { name: "Exit fullscreen" }).click();
      await screenGrid.waitForFunction(() => !document.fullscreenElement && !document.body.classList.contains("fullscreen"));
      await screenGrid.getByRole("button", { name: "Return to app" }).click();
      await page.locator('video[aria-label="Your screen"]').waitFor();

      const peerVideo = (surface: Page) => surface.locator('video[aria-label="Chromium voice peer’s screen"]');
      const screenTrack = (surface: Page) => peerVideo(surface).evaluate((video: HTMLVideoElement) =>
        (video.srcObject as MediaStream).getVideoTracks()[0]?.id);
      const track = await screenTrack(page);
      await page.getByRole("button", { name: "Show call view", exact: true }).click();
      const inlineCall = page.getByRole("region", { name: "Call view", exact: true });
      await inlineCall.getByText("Chromium voice peer", { exact: true }).waitFor();
      await inlineCall.getByRole("button", { name: "Stop watching Chromium voice peer’s screen" }).waitFor();
      if (!track || await screenTrack(page) !== track) throw new Error("The inline call view replaced the screen share track");
      await page.getByRole("button", { name: "Show channel chat", exact: true }).click();

      const [call] = await Promise.all([
        page.waitForEvent("popup"),
        voiceControls.getByRole("button", { name: "Pop out call" }).click(),
      ]);
      await call.getByRole("heading", { name: "Lobby", exact: true }).waitFor();
      await call.getByRole("list", { name: "Call participants" }).getByText("Chromium voice peer", { exact: true }).waitFor();
      const customTitleBar = await page.locator("header.title-bar").isVisible();
      const callTitleBar = call.locator("header.title-bar");
      if (customTitleBar) {
        await callTitleBar.getByRole("button", { name: "Minimize", exact: true }).waitFor();
        await callTitleBar.getByRole("button", { name: "Maximize", exact: true }).waitFor();
      } else if (await callTitleBar.count()) {
        throw new Error("The call window rendered custom window controls with the native title bar enabled");
      }
      await call.locator('video[aria-label="Your screen"]').waitFor();
      if (await screenTrack(call) !== track || await peerVideo(page).count()) {
        throw new Error("The call window did not move the existing screen viewer out of the chat");
      }

      const callWindow = await app.browserWindow(call);
      const pinned = () => callWindow.evaluate((window) => window.isAlwaysOnTop());
      await call.getByRole("button", { name: "Turn on camera", exact: true }).click();
      const cameraSetup = call.getByRole("dialog", { name: "Camera", exact: true });
      await cameraSetup.waitFor();
      if (!await pinned()) throw new Error("Opening camera setup lowered the call window");
      await cameraSetup.getByRole("button", { name: "Preview camera" }).click();
      await cameraSetup.getByRole("button", { name: "Start camera" }).click();
      await call.getByRole("button", { name: "Turn off camera", exact: true }).waitFor();
      const cameraTrack = (surface: Page) => surface.locator('video[aria-label="Your camera preview"]').evaluate((video: HTMLVideoElement) =>
        (video.srcObject as MediaStream).getVideoTracks()[0]?.id);
      const camera = await cameraTrack(call);
      await until(pinned, Boolean);
      await shareScreen("Share another screen", call);
      await until(activeScreens, (count) => count === 2);
      await until(pinned, Boolean);

      if (customTitleBar) {
        await callTitleBar.getByRole("button", { name: "Close", exact: true }).click();
      } else await call.close();
      await voiceControls.getByRole("button", { name: "Pop out call" }).waitFor();
      if (await screenTrack(page) !== track) throw new Error("Closing the call window did not restore the screen share to chat");
      if (!camera || await cameraTrack(page) !== camera) throw new Error("Closing the call window replaced the active camera track");
      await page.getByRole("button", { name: "Show call view", exact: true }).click();
      await inlineCall.getByRole("button", { name: "Turn off camera", exact: true }).click();
      await inlineCall.getByRole("button", { name: "Turn on camera", exact: true }).waitFor();
      await page.getByRole("button", { name: "Show channel chat", exact: true }).click();

      await page.getByRole("link", { name: "Settings", exact: true }).click();
      const closeFloating = page.getByRole("button", { name: "Close screen shares" });
      await closeFloating.waitFor();
      await stopWatching.waitFor();
      await page.locator('video[aria-label="Your screen"]').waitFor({ state: "hidden" });
      await closeFloating.click();
      await stopWatching.waitFor({ state: "hidden" });
      await page.getByRole("link", { name: "Back", exact: true }).click();
      await stopWatching.waitFor();
      await page.locator('video[aria-label="Your screen"]').waitFor();
      if (await activeScreens() !== 2) throw new Error("Navigating away stopped a live screen share");

      await page.getByRole("button", { name: "Leave voice", exact: true }).first().click();
      await until(throttled, Boolean);
      await stopWatching.waitFor({ state: "hidden" });
      await until(activeScreens, (count) => count === 0);
      await page.waitForFunction(() => window.screenCaptures.every(({ readyState }) => readyState === "ended") &&
        window.voiceConnections.every((connection) => connection.getReceivers()
          .every(({ track }) => track.kind !== "video" || track.readyState === "ended")), undefined, { timeout: 3000 })
        .catch(() => { throw new Error("Leaving voice retained an outgoing capture or an incoming screen track"); });
      if (await watch.count()) throw new Error("A screen could still be watched from outside voice");
      await until(async () => !(await owner.rpc<{ connectionId: string }[]>("media.producers"))
        .some((entry) => entry.connectionId === connectionId), Boolean);

      await joinChannel("Lobby");
      await watch.waitFor();
      if (await stopWatching.count() || await activeScreens()) throw new Error("Rejoining voice restored a previous screen share");
      await shareScreen("Screenshare");
      await until(activeScreens, (count) => count === 1);
      await joinChannel("Whisper destination");
      await until(activeScreens, (count) => count === 0);
      await page.waitForFunction(() => window.screenCaptures.at(-1)?.readyState === "ended");
      if (await watch.count()) throw new Error("Switching channels kept the previous channel’s screen-share controls");

      await owner.rpc("channel.leave");
      for (const direction of ["send", "receive"]) {
        const result = await owner.rpc("media.transport.create", { direction, kind: "video" })
          .then(() => "allowed", (error: Error) => error.message);
        if (!result.includes("FORBIDDEN")) throw new Error(`Unexpected screen transport result outside voice: ${result}`);
      }
      await owner.rpc("channel.join", { channelId: whisperRoom });
      const { id: transportId } = await owner.rpc<{ id: string }>("media.transport.create", { direction: "receive", kind: "video" });
      const { codecs } = await owner.rpc<{ codecs: unknown }>("media.capabilities", { kind: "video" });
      const foreignScreen = await owner.rpc("media.consumer.create", { transportId, producerId: peerScreen, rtpCapabilities: { codecs } })
        .then(() => "allowed", (error: Error) => error.message);
      if (!foreignScreen.includes("NOT_FOUND")) throw new Error(`Unexpected screen subscription result across channels: ${foreignScreen}`);
      await encryptedVoice(page, owner, ownerDevice.accessToken, pageErrors);
    } finally { await app.close(); }
    if (pageErrors.length) throw new AggregateError(pageErrors, "Desktop media triggered renderer errors");
    console.log("Desktop voice and screen sharing passed, including cleanup on leave and channel switch and channel-scoped access.");
  } finally { await browser.close(); owner.close(); }
} finally { await server.cleanup(); }
