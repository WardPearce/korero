import { resolve } from "node:path";
import { _electron as electron, chromium } from "playwright";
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
const server = await fixture();
try {
  const owner = await server.ws(await server.owner());
  const { channelId: whisperRoom } = await owner.rpc<{ channelId: string }>("channel.create", { name: "Whisper destination" });
  const { payload: { serverId } } = await server.call<{ serverId: string }>("/api/v1/server/info");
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
    });
    const pageErrors: Error[] = [];
    try {
      const page = await app.firstWindow();
      page.setDefaultTimeout(8000);
      page.on("pageerror", (error) => pageErrors.push(error));
      page.on("console", (message) => {
        if (message.type() === "warning" && message.text().includes("FastEnhancer")) console.warn(message.text());
      });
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
      await page.waitForFunction(async () => (await indexedDB.databases()).some(({ name }) => name === "korero-device"));
      await page.evaluate(async ({ origin, serverId }) => {
        const { invoke } = window.koreroDesktop;
        const { fingerprint } = await invoke<{ fingerprint: string }>("inspect_server", { address: origin });
        const rejected = await invoke("prepare_server", { origin, fingerprint: "" }).then(() => false, () => true);
        if (!rejected) throw new Error("Electron accepted an unapproved certificate");
        await invoke("inspect_server", { address: origin });
        await invoke("prepare_server", { origin, fingerprint });
        const badgeDenied = await invoke("api_fetch", { origin, method: "PATCH", path: "/api/v1/admin/badges" })
          .then(() => false, (error: Error) => error.message.includes("You are not signed in"));
        if (!badgeDenied) throw new Error("The badge relay did not require an authenticated session");
        const identity = await invoke<{ publicKey: string; privateKey: string }>("generate_identity", {});
        const { privateKey } = identity;
        await new Promise<void>((resolve, reject) => {
          const request = indexedDB.open("korero-device");
          request.onerror = () => reject(request.error);
          request.onsuccess = () => {
            const database = request.result;
            const transaction = database.transaction(["identities", "local"], "readwrite");
            transaction.onerror = () => reject(transaction.error);
            transaction.oncomplete = () => { database.close(); resolve(); };
            transaction.objectStore("identities").put({ id: "default", ...identity });
            const local = transaction.objectStore("local");
            local.put({ key: "username", value: "Electron voice peer" });
            local.put({ key: "capture:screen", value: { audioMode: "source" } });
            local.put({ key: "audio", value: {
              transmitMode: "pushToTalk", talkShortcut: { code: "F8", alt: false, ctrl: false, shift: false, meta: false },
            } });
          };
        });
        localStorage.setItem("korero:identity-mode", "local");
        const { status, body } = await invoke<{ status: number; body: unknown }>("authenticate_identity", {
          origin, serverId, privateKey, deviceName: "Electron", action: { operation: "register", displayName: "Electron voice peer" },
        });
        if (status !== 201) throw new Error("Electron sign-in failed");
        if (!body || typeof body !== "object" || Object.keys(body).some((key) => key !== "account")) {
          throw new Error("The desktop sign-in exposed session credentials to the renderer");
        }
        await invoke("start_session", { origin });
      }, { origin: server.origin, serverId });
      const state = await until(() => page.evaluate(async () => {
        const [state] = await window.koreroDesktop.invoke<{ snapshot: (Snapshot & { targetAudioBitrate: number }) | null }[]>("voice_state", {});
        return state?.snapshot;
      }), Boolean);
      if (!state) throw new Error("Electron session did not connect");
      const { connectionId, targetAudioBitrate } = state;
      const channelId = state.channels.find(({ name }) => name === "Lobby")!.id;

      const throttled = () => app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.webContents.getBackgroundThrottling());
      if (!await throttled()) throw new Error("An idle desktop window must throttle background work");

      // The renderer restores the signed-in session and handles subsequent channel changes.
      await page.reload();
      const command = (kind: string, payload: Record<string, unknown> = {}) => page.evaluate(
        ({ kind, args }) => window.koreroDesktop.invoke(kind, args), { kind, args: { origin: server.origin, ...payload } });
      const producers = () => peer.evaluate(() => window.harness.rpc<{ connectionId: string; producerId: string }[]>("media.producers"));
      await command("join_channel", { channelId });
      await until(throttled, (enabled) => enabled === false);
      const producer = await until(async () => (await producers()).find((entry) => entry.connectionId === connectionId), Boolean);
      if (!producer) throw new Error("Electron did not publish a producer");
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

      await page.getByRole("link", { name: "Account settings", exact: true }).click();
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

      await command("set_presence", { muted: true });
      await until(async () => !(await producers()).some(({ connectionId: id }) => id === connectionId), Boolean);
      await command("set_presence", { muted: false });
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
      for (const direction of ["send", "receive"]) {
        const result = await command("media_request", { connectionId, channelId: whisperRoom, kind: "media.transport.create",
          payload: { direction, kind: "video" } }).then(() => "allowed", (error: Error) => error.message);
        if (!result.includes("The active channel changed")) throw new Error(`Unexpected desktop screen transport result across channels: ${result}`);
      }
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
      async function shareScreen(button: string) {
        await page.getByRole("button", { name: button, exact: true }).click();
        const setup = page.getByRole("dialog", { name: "Share screen" });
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
      await shareScreen("Share another screen");
      await until(activeScreens, (count) => count === 2);

      await page.getByRole("link", { name: "Account settings" }).click();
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

      await command("join_channel", { channelId });
      await watch.waitFor();
      if (await stopWatching.count() || await activeScreens()) throw new Error("Rejoining voice restored a previous screen share");
      await shareScreen("Screenshare");
      await until(activeScreens, (count) => count === 1);
      await command("join_channel", { channelId: whisperRoom });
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
    } finally { await app.close(); }
    if (pageErrors.length) throw new AggregateError(pageErrors, "Desktop media triggered renderer errors");
    console.log("Desktop voice and screen sharing passed, including cleanup on leave and channel switch and channel-scoped access.");
  } finally { await browser.close(); owner.close(); }
} finally { await server.cleanup(); }
