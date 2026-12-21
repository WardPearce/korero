export type VoiceE2eeSupport = "script" | "streams";

/**
 * How this browser can transform encoded media frames: `RTCRtpScriptTransform` where it exists, else Chromium's
 * `createEncodedStreams()`, else not at all. Clients without either can't join end-to-end encrypted channels.
 */
export function voiceE2eeSupport(): VoiceE2eeSupport | null {
  const scope = globalThis as { RTCRtpScriptTransform?: unknown; RTCRtpSender?: { prototype?: { createEncodedStreams?: unknown } } };
  if (typeof scope.RTCRtpScriptTransform === "function") return "script";
  if (typeof scope.RTCRtpSender?.prototype?.createEncodedStreams === "function") return "streams";
  return null;
}
