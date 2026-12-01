# Voice Memos Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hold-to-record voice memos in channel and direct composers, sent as attachments and played inline.

**Architecture:** Frontend only. A memo is an audio file sent through the existing attachment paths (channel
`uploadAttachments`, direct `direct.send(..., files)`). Pure helpers in `voice-memo.ts` pick the format, name and
length limit; a `VoiceMemoButton` component owns the gesture and `MediaRecorder`; an `AudioAttachment` component plays
any audio attachment.

**Tech Stack:** Svelte 5 (runes), TypeScript, `MediaRecorder`, `bun:test`, svelte-check, Lucide icons, i18n (`en.json`).

**Spec:** `docs/superpowers/specs/2026-12-02-voice-memos-design.md`

## Global Constraints

- No backend, protocol or SDK change.
- Memo extensions: `weba` → `audio/webm`, `ogg` → `audio/ogg`, `m4a` → `audio/mp4`. `.webm` stays video.
- Tap threshold 400 ms; maximum length 5 minutes, or less when the server's `workspace.maxAttachmentBytes` would be
  exceeded.
- The mic button is only shown where `attaching` is true in `ChatComposer` and the composer is not editing.
- A memo sends as its own message; typed text and draft files stay in the draft. In channels it carries `replyTo` when a
  reply draft is set.
- Audio bytes download only on first play. The download button stays.
- All user-visible strings go through `$_` with keys in `frontend/src/lib/i18n/locales/en.json`.
- Svelte files: validate with the Svelte MCP autofixer (svelte-file-editor agent / svelte-code-writer skill).

## Review Focus

- Microphone permission denied, or no input device → recording never starts, error shown via the composer's
  `reportDraft`; the button returns to idle with no stuck stream (track stopped).
- Pointer released outside the button / `pointercancel` (touch scroll, app backgrounded) → cancel, never a phantom send.
- Release while the microphone is still opening (permission prompt) → treated as cancelled/too short; the stream
  opened afterwards is stopped immediately.
- A browser with no supported memo format (`voiceMemoFormat` returns undefined) → mic button hidden.
- Component unmount mid-recording (channel switch) → recorder stopped, tracks stopped, nothing sent.

---

### Task 1: Recognise audio attachments

**Files:**
- Modify: `frontend/src/lib/chat/embeds.ts`
- Modify: `frontend/src/lib/chat/chat-attachments.ts` (`attachmentPreview`)
- Test: `frontend/tests/embeds.test.ts`

**Interfaces:**
- Produces: `audioType(name: string): string | undefined` in `embeds.ts`. `mediaType`/`mediaKind` are unchanged (galleries,
  drafts and link embeds stay image/video). `attachmentPreview(file)` accepts names where `mediaType(name) ?? audioType(name)`
  is defined.

- [ ] **Step 1: Write the failing test** in `tests/embeds.test.ts`:

```ts
test("audio attachments are recognised without becoming video", () => {
  expect(audioType("voice-memo.weba")).toBe("audio/webm");
  expect(audioType("memo.OGG")).toBe("audio/ogg");
  expect(audioType("memo.m4a")).toBe("audio/mp4");
  expect(audioType("song.mp3")).toBe("audio/mpeg");
  expect(audioType("clip.webm")).toBeUndefined();
  expect(mediaKind("voice-memo.weba")).toBeUndefined();
});
```

- [ ] **Step 2: Run** `cd frontend && bun test tests/embeds.test.ts` — expect FAIL (`audioType` not exported).
- [ ] **Step 3: Implement** an `audioTypes` table (`weba → audio/webm`; `ogg, oga, opus → audio/ogg`;
  `m4a → audio/mp4`; `mp3 → audio/mpeg`; `wav → audio/wav`; `flac → audio/flac`) and `audioType`, reusing `extension()`. Update
  `attachmentPreview` to use `mediaType(file.name) ?? audioType(file.name)`.
- [ ] **Step 4: Run** `bun test tests/embeds.test.ts` — expect PASS.

### Task 2: Voice memo helpers and recorder

**Files:**
- Create: `frontend/src/lib/media/voice-memo.ts`
- Test: `frontend/tests/voice-memo.test.ts`

**Interfaces:**
- Produces:
  - `type VoiceMemoFormat = { mimeType: string; extension: "weba" | "ogg" | "m4a" }`
  - `voiceMemoFormat(supported: (type: string) => boolean): VoiceMemoFormat | undefined` — tries in order
    `audio/webm;codecs=opus`→weba, `audio/ogg;codecs=opus`→ogg, `audio/mp4`→m4a.
  - `voiceMemoName(format: VoiceMemoFormat, at: Date): string` → `voice-memo-YYYY-MM-DD-HHMMSS.<ext>` (local time).
  - `voiceMemoBitsPerSecond = 32000`; `maxVoiceMemoMs = 300000`.
  - `voiceMemoLimitMs(maxBytes: number): number` — `min(300000, floor(maxBytes * 8 * 0.9 / 32000 * 1000))`.
  - `releaseOutcome(heldMs: number, cancelled: boolean): "send" | "tooShort" | "cancel"` — cancelled wins; `< 400` is tooShort.
  - `class VoiceMemoRecorder` with `static async start(stream: MediaStream, format: VoiceMemoFormat): VoiceMemoRecorder`,
    `stop(): Promise<Blob>` (resolves after the final `dataavailable`), `cancel(): void`. Both `stop` and `cancel` stop
    every track of the stream.

- [ ] **Step 1: Write failing tests** for the pure helpers:

```ts
test("memo format prefers opus in webm, then ogg, then mp4", () => {
  expect(voiceMemoFormat(() => true)).toEqual({ mimeType: "audio/webm;codecs=opus", extension: "weba" });
  expect(voiceMemoFormat((t) => t.startsWith("audio/ogg"))?.extension).toBe("ogg");
  expect(voiceMemoFormat((t) => t === "audio/mp4")?.extension).toBe("m4a");
  expect(voiceMemoFormat(() => false)).toBeUndefined();
});
test("memo names carry the time and an audio extension", () => {
  expect(voiceMemoName({ mimeType: "audio/mp4", extension: "m4a" }, new Date(2026, 11, 2, 9, 5, 7)))
    .toBe("voice-memo-2026-12-02-090507.m4a");
});
test("memo length is capped by time and by the attachment limit", () => {
  expect(voiceMemoLimitMs(32 * 1048576)).toBe(300000);
  expect(voiceMemoLimitMs(1048576)).toBe(Math.floor(1048576 * 8 * 0.9 / 32000 * 1000));
});
test("release outcome", () => {
  expect(releaseOutcome(399, false)).toBe("tooShort");
  expect(releaseOutcome(400, false)).toBe("send");
  expect(releaseOutcome(5000, true)).toBe("cancel");
});
```

- [ ] **Step 2: Run** `bun test tests/voice-memo.test.ts` — expect FAIL.
- [ ] **Step 3: Implement** the helpers and `VoiceMemoRecorder` (`new MediaRecorder(stream, { mimeType, audioBitsPerSecond: 32000 })`,
  `start(1000)` timeslice, collect chunks, Blob typed with the format's base MIME without codecs).
- [ ] **Step 4: Run** `bun test tests/voice-memo.test.ts` — expect PASS.

### Task 3: Inline audio player

**Files:**
- Create: `frontend/src/lib/components/chat/embeds/AudioAttachment.svelte`
- Modify: `frontend/src/lib/components/chat/MessageAttachments.svelte`
- Modify: `frontend/src/lib/i18n/locales/en.json` (`chat.embed.playAudio`, `chat.embed.pauseAudio`, `chat.embed.audioPosition`)

**Interfaces:**
- Consumes: `audioType` (Task 1), `attachmentPreview(file: AttachmentRef): Promise<Blob>`.
- Produces: `<AudioAttachment file={AttachmentRef} />`.

- [ ] **Step 1: Implement** `AudioAttachment`: a play/pause `IconButton`-style button (Lucide `Play`/`Pause`), a range
  input for position (`aria-label` `chat.embed.audioPosition`, drag seeks), and `m:ss / m:ss` text. On first play call
  `attachmentPreview`, create an object URL (revoked on destroy), set it on a hidden `<audio>`, then `play()`. Show a
  loading state while fetching and fall back to nothing (the download button remains) on error. WebM from
  `MediaRecorder` reports `duration === Infinity` until fully read: when so, seek to `1e9` once on `loadedmetadata`,
  then back to 0, to obtain the real duration. Only one memo plays at a time: pause other instances via a module-level
  `current` audio element.
- [ ] **Step 2: Render it** in `MessageAttachments.svelte` for each file where `audioType(name)` is defined, above the
  download buttons.
- [ ] **Step 3: Validate** with the Svelte autofixer, then `bun run check` — expect 0 errors.

### Task 4: Hold-to-record button in the composer

**Files:**
- Create: `frontend/src/lib/components/chat/VoiceMemoButton.svelte`
- Modify: `frontend/src/lib/components/chat/ChatComposer.svelte`
- Modify: `frontend/src/lib/i18n/locales/en.json` (`chat.composer.voiceMemo`, `voiceMemoHold`, `voiceMemoRelease`,
  `voiceMemoUnavailable`, `voiceMemoMicrophone`)

**Interfaces:**
- Consumes: Task 2 exports; `openMicrophone(profile)` from `#lib/media/desktop-audio`; the audio profile from
  `getAudioSettings().profile` (`#lib/media/audio.svelte`) — confirm the context is set above the composer, otherwise
  use `defaultAudio` from `#lib/preferences`.
- Produces: `<VoiceMemoButton disabled={boolean} maxBytes={number} onsend={(file: File) => Promise<void>} onerror={(message: string) => void} />`.
  Exposes recording state for the composer via `bind:recording` (`{ elapsedMs: number } | null`).

- [ ] **Step 1: Implement `VoiceMemoButton`.** Hidden when `voiceMemoFormat(MediaRecorder.isTypeSupported)` is
  undefined or `MediaRecorder` is missing. `pointerdown` (primary button only) → `setPointerCapture`, open microphone,
  start recorder, tick `elapsedMs`. `pointerup` → `releaseOutcome(heldMs, leftButton)`; `send` → `stop()` then
  `onsend(new File([blob], voiceMemoName(...), { type }))`; `tooShort` → cancel and `onerror($_("chat.composer.voiceMemoHold"))`.
  Leaving the button's bounds while captured (check `pointermove` against `getBoundingClientRect`) marks cancelled;
  `pointercancel`, `Escape` and unmount cancel. Auto-stop and send at `voiceMemoLimitMs(maxBytes)`. Release before the
  microphone opened counts as tooShort and the late stream is stopped. Suppress `contextmenu` and touch-callout/
  user-select on the button. Microphone errors → `onerror($_("chat.composer.voiceMemoMicrophone"))`. Keyboard: Space
  /Enter keydown starts, keyup releases.
- [ ] **Step 2: Wire into `ChatComposer`.** Render the button in the `actions` snippet before Send when
  `attaching && !editing`. While `recording` is set, show a strip above the editor (reuse `.reply-draft` styling) with
  a pulsing red dot, the elapsed `m:ss` and `voiceMemoRelease` text ("Release to send · slide away to cancel").
  `onsend`: direct → `direct.send("", undefined, undefined, [file])`; channel → `workspace.runAction("message", () =>
  uploadAttachments(origin, connectionId, channelId, "", [file], undefined, { replyTo }))` and clear the reply draft on
  success. Validate size with `validAttachment` first. `onerror` → `reportDraft`.
- [ ] **Step 3: Validate** with the Svelte autofixer, then `bun run check` — expect 0 errors.

### Task 5: Verify

- [ ] `cd frontend && bun test` — all pass.
- [ ] `bun run check` — 0 errors.
- [ ] `bun run build` — succeeds.
- [ ] Manual (dev server): hold-record-release in a channel and a DM; tap shows hint; slide away cancels; memo plays
  inline with correct duration on the receiving side; download still works.
