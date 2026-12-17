import suppressionAsset from "../../../electron/vendor/fastenhancer/fastenhancer_b.onnx?url";
import { tauriDesktopApp } from "../connection/tauri";
import { t } from "#lib/i18n";
import { call, desktopApp } from "../connection/platform";
import type { AudioPreferences } from "../preferences";
import suppressionUrl from "./noise-suppression-processor.js?url&no-inline";
import workletUrl from "./voice-processor.js?url&no-inline";

export function usesEnhancedSuppression(profile: AudioPreferences) {
  return desktopApp() && profile.noiseSuppression && profile.deepFilter;
}

/** Enhanced suppression takes the place of Chromium's suppressor in the capture graph. */
export async function openMicrophone(profile: AudioPreferences, enhancedSuppression = false) {
  const constraints: MediaTrackConstraints = {
    channelCount: 1,
    echoCancellation: profile.echoCancellation,
    noiseSuppression: profile.noiseSuppression && !enhancedSuppression,
    autoGainControl: profile.automaticGain,
  };
  if (profile.input) {
    try {
      return await navigator.mediaDevices.getUserMedia({ audio: { ...constraints, deviceId: { exact: profile.input } } });
    } catch (error) {
      if (!(error instanceof DOMException) || !["OverconstrainedError", "NotFoundError"].includes(error.name)) throw error;
    }
  }
  return navigator.mediaDevices.getUserMedia({ audio: constraints });
}

const worklets = new WeakMap<AudioContext, Map<string, Promise<void>>>();

function loadWorklet(audio: AudioContext, url: string) {
  let loaded = worklets.get(audio);
  if (!loaded) worklets.set(audio, loaded = new Map());
  let module = loaded.get(url);
  if (!module) {
    module = audio.audioWorklet.addModule(url).catch((error) => {
      loaded.delete(url);
      throw error;
    });
    loaded.set(url, module);
  }
  return module;
}

let suppressionModel: Promise<Uint8Array> | undefined;
const suppressionWorkers = new WeakMap<AudioWorkletNode, Worker>();

export async function enhancedSuppressionProcessor(audio: AudioContext) {
  suppressionModel ??= (tauriDesktopApp()
    ? fetch(suppressionAsset).then(async (response) => {
      if (!response.ok) throw new Error("Could not load the noise suppression model.");
      return new Uint8Array(await response.arrayBuffer());
    })
    : call<Uint8Array>("noise_suppression_model")).catch((error: unknown) => {
    suppressionModel = undefined;
    throw error;
  });
  const [model] = await Promise.all([suppressionModel, loadWorklet(audio, suppressionUrl)]);
  const node = new AudioWorkletNode(audio, "korero-noise-suppression", {
    channelCount: 1,
    channelCountMode: "explicit",
    outputChannelCount: [1],
  });
  let timeout: ReturnType<typeof setTimeout> | undefined;
  try {
    const worker = new Worker(new URL("./noise-suppression.worker.ts", import.meta.url), { type: "module" });
    suppressionWorkers.set(node, worker);
    await new Promise<void>((resolve, reject) => {
      const failed = () => reject(new Error(t("errors.enhancedSuppressionFailed")));
      timeout = setTimeout(() => reject(new Error(t("errors.enhancedSuppressionTimeout"))), 5000);
      node.onprocessorerror = failed;
      worker.onerror = failed;
      node.port.onmessage = ({ data }: MessageEvent<{ type: "ready" } | { type: "error"; message: string }>) => {
        if (data.type === "ready") resolve();
        else reject(new Error(data.message));
      };
      const { port1, port2 } = new MessageChannel();
      node.port.postMessage(port1, [port1]);
      worker.postMessage({ model, port: port2 }, [port2]);
    });
    worker.onerror = () => node.dispatchEvent(new Event("processorerror"));
  } catch (error) {
    disposeEnhancedSuppression(node);
    throw error;
  } finally {
    clearTimeout(timeout);
    node.onprocessorerror = null;
    node.port.onmessage = null;
  }
  return node;
}

export function disposeEnhancedSuppression(node: AudioWorkletNode) {
  node.onprocessorerror = null;
  node.port.onmessage = null;
  node.disconnect();
  node.port.postMessage("dispose");
  node.port.close();
  suppressionWorkers.get(node)?.terminate();
  suppressionWorkers.delete(node);
}

export async function microphoneProcessor(audio: AudioContext, profile: AudioPreferences, whisper: boolean, reportActivity = false,
  reportSpeaking = false) {
  await loadWorklet(audio, workletUrl);
  return new AudioWorkletNode(audio, "korero-voice", {
    channelCount: 1,
    channelCountMode: "explicit",
    outputChannelCount: [1],
    processorOptions: { profile, whisper, reportActivity, reportSpeaking },
  });
}

export async function selectPlaybackDevice(audio: AudioContext, deviceId: string) {
  const context = audio as AudioContext & { setSinkId?: (id: string) => Promise<void> };
  if (!context.setSinkId) return;
  try {
    await context.setSinkId(deviceId);
  } catch (error) {
    if (!deviceId || !(error instanceof DOMException) || !["NotFoundError", "NotAllowedError"].includes(error.name)) throw error;
    await context.setSinkId("");
  }
}
