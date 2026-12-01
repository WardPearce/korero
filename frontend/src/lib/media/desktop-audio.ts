import { t } from "#lib/i18n";
import { call, desktopApp } from "../connection/platform";
import type { AudioPreferences } from "../preferences";
import deepFilterUrl from "./deep-filter-processor.js?url&no-inline";
import workletUrl from "./voice-processor.js?url&no-inline";

export function usesDeepFilter(profile: AudioPreferences) {
  return desktopApp() && profile.noiseSuppression && profile.deepFilter;
}

/** `deepFilter` turns off the browser's noise suppression, which would otherwise run first. */
export async function openMicrophone(profile: AudioPreferences, deepFilter = false) {
  const constraints: MediaTrackConstraints = {
    channelCount: 1,
    echoCancellation: profile.echoCancellation,
    noiseSuppression: profile.noiseSuppression && !deepFilter,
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

let deepFilterModel: Promise<WebAssembly.Module> | undefined;

/** Creates the DeepFilterNet3 node. The 34 MB model ships with the desktop app only, not in `dist`. */
export async function deepFilterProcessor(audio: AudioContext) {
  deepFilterModel ??= call<Uint8Array<ArrayBuffer>>("deep_filter_model").then((bytes) => WebAssembly.compile(bytes)).catch((error) => {
    deepFilterModel = undefined;
    throw error;
  });
  const [module] = await Promise.all([deepFilterModel, loadWorklet(audio, deepFilterUrl)]);
  const node = new AudioWorkletNode(audio, "korero-deep-filter", {
    channelCount: 1,
    channelCountMode: "explicit",
    outputChannelCount: [1],
    // 100 dB leaves the attenuation unlimited.
    processorOptions: { module, attenuationLimit: 100 },
  });
  let timeout: ReturnType<typeof setTimeout> | undefined;
  try {
    await new Promise<void>((resolve, reject) => {
      timeout = setTimeout(() => reject(new Error(t("errors.deepFilterTimeout"))), 5000);
      node.onprocessorerror = () => reject(new Error(t("errors.deepFilterFailed")));
      node.port.onmessage = ({ data }: MessageEvent<{ type: "ready" } | { type: "error"; message: string }>) => {
        if (data.type === "ready") resolve();
        else reject(new Error(data.message));
      };
    });
  } catch (error) {
    disposeDeepFilter(node);
    throw error;
  } finally {
    clearTimeout(timeout);
    node.onprocessorerror = null;
    node.port.onmessage = null;
  }
  return node;
}

export function disposeDeepFilter(node: AudioWorkletNode) {
  node.onprocessorerror = null;
  node.port.onmessage = null;
  node.disconnect();
  node.port.postMessage("dispose");
  node.port.close();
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
