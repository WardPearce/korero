# Korero.chat client

The SvelteKit client builds to `frontend/dist`. Electron packages those assets for
desktop. Capacitor copies the same build into the Android and iOS projects.
The client connects to a separately deployed Bun/Elysia and mediasoup server
using the [v2 protocol](protocol.md).

The [TypeScript SDK](../sdk/) provides the HTTP client, identity and direct-message
cryptography, and browser and mobile sessions. The Svelte client subscribes to SDK
state events and retains the platform adapters for Android transport, audio, and
the Electron bridge.

## Server connections

At launch the client signs in to every saved server and keeps those sessions
open. The rail selects which server the workspace shows. Background servers
still deliver direct messages, pokes and unread counts. A server that needs a
certificate decision, server password or enrollment waits until you select it
and finish the connect dialog. Voice uses one channel at a time. Joining a
channel leaves any channel on another server, and push-to-talk follows the
server you are talking on.

Contacts below the server list appear when this device sends or receives a direct
message. The client groups accounts that prove possession of the same identity key
and shows their messages in one timeline. Each message keeps its original server.
For new messages the client prefers a verified online peer on a shared server and
uses an eligible offline queue when needed. An uncertain send can be retried on its
original server with the same encrypted packet.

Closing a DM hides it from Contacts on this device until another message is sent
or received. Blocking applies to the contact’s verified routes and is sent to
each supporting server when it is connected. The client also filters messages
from locally blocked contacts during reconnects and on older servers.

Right-click a message to copy its text, edit it or delete it. Senders can edit their own messages, and
a member with `deleteChannels` in the channel can delete another member's message.
Direct messages follow the same rules for their sender. The client shows the
`editedAt` marker after an edit is accepted.

Image and video attachments, direct image and video links, YouTube links and other
web links show previews below the message. Several images and videos sent in one message
form a gallery grid, and the viewer steps through them with its arrows or the `←` and `→`
keys. The composer takes up to 10 files from the file picker, drag and drop or the
clipboard, and shows them as thumbnails you can open in the same viewer before sending.
Click an image to open it full screen. You
can zoom with the wheel, a pinch, a double-click, the toolbar or the `+`, `-` and `0` keys.
Videos play in a [Video.js](https://videojs.org) player themed with the app colours and
never start on their own. A YouTube link shows a thumbnail. The `youtube-nocookie.com`
player loads only after you press play, and it is the only frame the content security
policy allows. Other links show a card with the page's title, description and image,
which the server fetches (see [link previews](protocol.md)). **Settings → Chat →
Preview media automatically**, on by default, controls whether previews load as messages
appear. When it is off, each message has a button that loads its previews.

Search a channel from the search button in its header. The server searches the
channel's stored messages, and **Jump** opens the surrounding messages.

The client keeps every direct message it decrypts in a separate IndexedDB database,
`korero-direct-messages`, on the device. This covers live delivery, the offline queue
and server history, including messages from background servers. Conversations show
archived messages after the server's retention ends or on servers without persistence.
The search field on the direct messages page searches this archive. The archive holds
plaintext and is protected only by the device's own storage protection. Removing a
server deletes its archive, and signing out of a hosted account deletes the archive of
that identity. A packet that fails signature verification is shown as an error and is
never archived. A message deleted while this device was offline stays in its archive.

## On-device speech

**Settings → Speech** enables Kokoro text-to-speech in the Tauri app, run natively by
[Sherpa-ONNX](https://github.com/k2-fsa/sherpa-onnx) (`frontend/src-tauri/src/speech/`). Enabling it
downloads the Kokoro 82M v1.0 model from Sherpa-ONNX's GitHub release into the app's local data folder
(the cache folder on iOS), checks it against the SHA-256 pinned in `catalog.rs`, and unpacks only the
files the engine reads. An interrupted download resumes. Later launches load the local copy. Desktop
uses the FP32 model (350 MB download, about 540 MB of memory while loaded), which generates about twice
as fast as the int8 model per CPU core; Android and iOS use the int8 model (132 MB, about 340 MB).

Text is phonemized with espeak-ng (`piper-phonemize-sys`, using the model's own `espeak-ng-data`) so
names and slang outside Kokoro's lexicon are still spoken; iOS, which has no espeak-ng build, reads with
the lexicon. Generation runs on a dedicated native thread with at most two inference threads, streams
each sentence to the interface as raw PCM over a Tauri channel as soon as it is ready, and stops between
sentences when cancelled. The interface plays it through the same Tone.js output as the app's other
sounds, under the master volume and the speech volume setting. The model unloads after five idle minutes
and when speech is turned off; the download stays. Message text, including decrypted direct messages, is
not sent to a speech service. Electron and Capacitor builds cannot generate speech and play only the
pre-recorded announcements below.

Sherpa-ONNX's native libraries are downloaded by its build script: linked statically on desktop
(Windows builds use the static C runtime, see `src-tauri/.cargo/config.toml`), and copied into the
Android `jniLibs` and the iOS xcframework when those projects exist. A new model is a `catalog.rs`
entry, plus a branch in `engine.rs` for a new model family.

When speech is on, a message's context menu offers **Read aloud**, and a separate default-off setting reads incoming
pokes and their messages automatically.

Notification sounds are spoken by default, except channel messages and direct messages, which keep a
tone. Spoken sounds play pre-recorded lines in Kokoro's Heart voice from `src/lib/speech/clips`, so
they work without downloading the model. **Settings → Notifications → Sound style** switches every
sound between spoken lines and tones at once. While speech is on, a sound's spoken phrase can be
changed; a changed phrase, or a voice or speed other than Heart at 1×, is generated live, falling
back to the recorded line if generation fails. Custom phrases are stored on the device and blank
phrases use the default event text.

After changing a `speech.events.*` line in `en.json`, run `node scripts/generate-speech-clips.mjs`
from `frontend/` (needs ffmpeg and Rust) to re-record the changed clips with the native engine; `tests/speech-clips.test.ts` fails
until the clips match the text.

## Electron desktop

Electron serves the local app from a secure custom origin with a sandboxed
renderer. The renderer runs the SDK session, as the web and Android clients do.
The Electron main process only relays its HTTPS requests and signaling socket,
through a connection pinned to the approved server certificate, like Android's
native transport. The renderer uses `mediasoup-client` for voice, camera and
screen sharing. Electron supplies microphone and camera permissions and the
screen or window picker.

Enhanced noise suppression in Audio settings runs FastEnhancer Base on the
microphone before voice activity detection and the noise gate. Electron bundles
the 450 KB [48 kHz ONNX model](../frontend/electron/vendor/fastenhancer/). A
dedicated worker runs the model with the app's bundled ONNX Runtime WebAssembly.
The audio worklet exchanges 512-sample mono frames with the worker and applies a
fixed three-hop delay of 32 ms. Capture restores Chromium noise suppression on
initialization failure or sustained missed audio deadlines.

Install Bun 1.4.5 and Node.js 22.12 or newer.
If you previously selected individual audio devices, choose them again in Audio
settings. The renderer uses Chromium device IDs and falls back to system defaults
when a saved device is unavailable.

From the repository root, start the server in one terminal.

```sh
cd backend
bun install --frozen-lockfile --ignore-scripts
bun run prepare:worker
bun run start
```

Launch the desktop client in a second terminal.

```sh
cd frontend
bun install --frozen-lockfile
bun run electron:dev
```

`bun run electron:pack` builds Linux x86-64 AppImage, Debian, RPM, Snap, and ZIP
packages in `frontend/desktop-dist`. On Fedora install `libxcrypt-compat` for
Electron Builder's bundled FPM and `rpm-build` for `rpmbuild`.

While you are in a voice channel, the desktop app grabs the talk, whisper, and
voice control shortcuts system-wide where it can. There is no setting for this.
Linux uses X11 grabs. Windows registers a hotkey and polls the key state through
Koffi to detect the release. A shortcut needs Ctrl, Alt, or Super, or a function
key, to be grabbed. Shortcuts that cannot be grabbed, and all shortcuts in
Wayland-only sessions and on macOS, work while the window is focused.

When connecting to a server with a private certificate, verify the displayed
certificate SHA-256 fingerprint with the operator before approving it. See
[server identity](server-identity.md) for details.

## Capacitor mobile

The Android and iOS apps use the system WebView for chat, voice, and camera
sharing. Join a voice channel with the app open. An active call can continue
when you switch apps or lock the screen. Android runs a foreground service for
the call, and iOS uses the system background audio mode. Leaving the channel or
disconnecting ends background audio.
Audio device selection and processing controls, whisper transmission, and
system-wide shortcuts are desktop features. Screen capture depends on the
system WebView.

The mobile WebView requires an HTTPS certificate trusted by the device.
Configure a trusted certificate for your server or reverse proxy and explicitly
allow the app origins in the server configuration.

```toml
[server]
origins = ["https://localhost", "capacitor://localhost"]
```

Append these values to any origins already configured. The first is used by
Android and the second by iOS.

From `frontend/`, run the following after changing the client.

```sh
bun install --frozen-lockfile
bun run mobile:sync
```

- Android uses JDK 21 and Android SDK 36. Run `bun run mobile:android` to open
  Android Studio, or run `cd android && ./gradlew assembleDebug` to build the
  APK at `android/app/build/outputs/apk/debug/app-debug.apk`. [Capacitor Android](https://capacitorjs.com/docs/android)
- iOS uses macOS and Xcode 26 or newer. Run `bun run mobile:ios` to open the
  Xcode project, then select a team and a device or simulator. [Capacitor iOS](https://capacitorjs.com/docs/ios)

## Move an existing identity

Before switching clients, export an encrypted backup from **Settings → Identity**
in the previous installation. Import that backup in Electron or Capacitor to use
the same server accounts. Add saved servers and configure local preferences in
the new installation.

## Verify

Run `bun run check` in `frontend/` and run `bun run check` and `bun run test`
in `backend/`. The frontend SDK test exercises the built app against a temporary
server. The audio checks exercise signaling and media with synthetic input. Run
the Electron checks from a graphical desktop session.

```sh
cd frontend
bun run build
cd ../backend
bunx --bun playwright install chromium
bun run test:e2e:frontend
bun run test:e2e
bun run test:e2e:desktop
```

Pass `--desktop` to `bun run test:e2e:frontend` to include the Electron SDK flow.
