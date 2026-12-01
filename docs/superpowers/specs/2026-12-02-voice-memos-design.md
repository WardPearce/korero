# Voice memos — design

## Intent

Let people send short voice recordings in channel chats and encrypted direct messages, recorded with a hold-to-record
button and played back with one click.

## Goals

- A microphone button beside Send in both channel and direct composers, shown only where attaching files is allowed.
- Hold to record; release sends immediately as its own message (answering the reply draft if one is set). Any typed
  text stays in the draft.
- Slide the pointer off the button, or press Escape, to cancel. A tap shorter than ~400 ms sends nothing and shows a
  "Hold to record" hint.
- Recording stops automatically at 5 minutes, or earlier when the recording would exceed the server's attachment size
  limit.
- Every audio attachment renders a compact player (play/pause, draggable progress, elapsed/total time). Bytes load on
  first play; the download button stays.

## Non-goals

Waveforms, playback speed, transcription, previewing a memo before it sends.

## Constraints

- No backend or protocol change: a memo is an ordinary attachment. Channel memos go through `uploadAttachments`;
  direct memos through `direct.send(..., files)`, which encrypts them with `sealAttachments`.
- `.webm` is treated as video by `embeds.ts`, so memos must use audio extensions: `.weba` (audio/webm), `.ogg`
  (audio/ogg), or `.m4a` (audio/mp4), chosen from what `MediaRecorder.isTypeSupported` reports.
- Must work with pointer events on touch devices (Capacitor) and desktop (Electron/browser).

## Approaches

- **Memo as an attachment (chosen).** Reuses channel and encrypted direct attachment paths, rendering, limits and
  permissions; frontend-only.
- A dedicated memo message type was rejected: protocol, backend and SDK changes for no user-visible gain.
- Release-to-review was rejected in favour of release-to-send, matching the hold-to-record system asked for.

## Left to the builder

Exact recorder bitrate, visual styling of the recording strip and player, and i18n key names.
