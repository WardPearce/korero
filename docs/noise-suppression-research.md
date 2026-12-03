# Noise suppression research

## 2026-12-03 update — replacing DeepFilterNet3

Korero's previous opt-in desktop suppressor was DeepFilterNet3. The desktop voice
context runs at 48 kHz, and the renderer compiles the bundled 34.1 MB WASM module
and sends it to an AudioWorklet ahead of voice activity detection and gating.
The worklet adds 448 samples (9.3 ms) of buffering, and the original model paper
reports 40 ms of algorithmic latency. Chromium suppression is available when the
neural filter fails. [Desktop context](../frontend/src/lib/media/desktop-voice.ts),
[filter loading](https://github.com/WardPearce/korero/blob/bf4e39bfc51712d9de0f0fc05d02bd5a3cdb4a6a/frontend/src/lib/media/desktop-audio.ts),
[worklet](https://github.com/WardPearce/korero/blob/bf4e39bfc51712d9de0f0fc05d02bd5a3cdb4a6a/frontend/src/lib/media/deep-filter-processor.js),
[voice graph](../frontend/src/lib/media/web-voice.ts),
[bundled build](https://github.com/WardPearce/korero/tree/bf4e39bfc51712d9de0f0fc05d02bd5a3cdb4a6a/frontend/electron/vendor/deepfilternet),
[DeepFilterNet3 paper](https://arxiv.org/pdf/2305.08227).

### Korero's replacement

Korero uses FastEnhancer Base for enhanced desktop suppression. The official
450 KB ONNX model replaces the 34.1 MB DeepFilterNet3 WASM module. Inference runs
in a dedicated worker using the WASM runtime already shipped for Kokoro. The
model delays output by 512 samples, and Korero budgets two hops for delivering
processed frames, for a total of 1,536 samples (32 ms) before activity detection.
The prior bundled processor delayed the measured clips by 1,888 samples (39.3
ms), including worklet buffering. [Model provenance](../frontend/electron/vendor/fastenhancer/README.md),
[worker](../frontend/src/lib/media/noise-suppression.worker.ts),
[worklet](../frontend/src/lib/media/noise-suppression-processor.js).

An offline comparison used 27 matched 48 kHz test pairs from two speakers in
VoiceBank+DEMAND. The sample included the first 11 pairs in archive order and
eight additional pairs per speaker drawn with Python's `Random(12)` from sorted
names. Each utterance started with fresh model state. DeepFilterNet3 ran through
Korero's previous worklet in 128-sample blocks. FastEnhancer ran one frame at a
time with single-threaded ONNX Runtime WebAssembly. Outputs were aligned by
cross-correlation before scoring. PESQ-WB was measured after resampling to 16
kHz. [Edinburgh test set](https://datashare.ed.ac.uk/handle/10283/2791),
[FastEnhancer 48 kHz models](https://github.com/aask1357/fastenhancer/releases/tag/onnx-48khz-v1).

| Filter | PESQ-WB | STOI | SI-SDR (dB) | p99 processing call on Ryzen 7 7800X3D |
| --- | ---: | ---: | ---: | ---: |
| Noisy input | 2.09 | 0.930 | 9.26 | |
| Previous DeepFilterNet3, 100 dB limit | 2.20 | 0.862 | 8.66 | 0.76 ms |
| DeepFilterNet3, 25 dB limit | 2.40 | 0.882 | 9.14 | 0.75 ms |
| FastEnhancer Base | 2.96 | 0.951 | 18.10 | 1.78 ms |
| FastEnhancer Small | 3.04 | 0.952 | 18.30 | 2.69 ms |

Base uses less CPU than Small and fits the worker's 10.67 ms scheduling budget
on the test host. These are objective scores on a limited sample and timings
from a single machine. Real microphone recordings and load tests on slower
desktops would give a better estimate of perceived quality and underruns.

### Other candidates

**FastEnhancer Base at 48 kHz** is the first candidate to try for lower delay and
size. Its 512-sample hop (10.67 ms) fits four 128-sample render quanta. The
authors publish a 450 KB ONNX export and report a single-thread native real-time
factor of 0.026 on an Apple M5. The independent `fastenhancer-web` 0.1.1 package
includes a SIMD AudioWorklet and embedded weights. Its README reports 1.63 ms median and
1.89 ms p99 per Base frame and a 391 KB gzip footprint for Base. Its Small
variant reports 4.77 ms p99, so a single synchronous inference can exceed a
2.67 ms render quantum at 48 kHz. These are different timing environments from
Korero. The upstream paper's quality tables use 16 kHz checkpoints, and no
matched native 48 kHz comparison against Korero's model was found for Base.
Both projects identify their code as MIT. The FastEnhancer ONNX release has no
separate weights licence statement, and the Web package's linked GitHub repo
returned 404. The published Web package contains compiled WASM and JavaScript.
Korero uses the ONNX model from the upstream MIT repository's release and
includes its licence notice.
[FastEnhancer model profiles](https://github.com/aask1357/fastenhancer#48khz),
[48 kHz weights](https://github.com/aask1357/fastenhancer/releases/tag/onnx-48khz-v1),
[upstream licence](https://github.com/aask1357/fastenhancer/blob/main/LICENSE),
[Web package metadata](https://registry.npmjs.org/fastenhancer-web/0.1.1),
[published package README](https://cdn.jsdelivr.net/npm/fastenhancer-web@0.1.1/README.md),
[Web Audio render size](https://www.w3.org/TR/webaudio-1.1/#enumdef-audiocontextrendersizecategory).

**GigaEdge Enhance `hybrid48`** is the easiest candidate to try with a supported
Web SDK. GigaEdge ships the SDK and pretrained models under MIT. Its AudioWorklet
sends audio to an ONNX Runtime WASM Worker using `MessageChannel` when shared
memory is unavailable. The model has 16 ms of output alignment delay. The
version 1.0.0 SDK also starts with 64 ms of output buffering and can increase it
in 32 ms steps. In the authors' one-thread headless Chromium file benchmark,
hybrid inference plus associated DSP and copies took 3.81 ms median and 5.81 ms
p99 per 16 ms of audio. On EARS–WHAM v2,
`hybrid48` scored 1.90 PESQ-WB and 2.93 DNSMOS OVRL. DPDFNet2 HR scored 2.21
and 2.99, respectively. DeepFilterNet3 was absent from the comparison. The
23.7 MB compressed Web SDK archive includes all three models. The SDK accepts
local model data and allows Korero to keep its existing echo cancellation and
gain control. [GigaEdge paper, §§4–6](https://arxiv.org/html/2611.13243v4),
[version 1.0.0 Web SDK](https://raw.githubusercontent.com/salute-developers/giga-edge-enhance/v1.0.0/web/packages/web-sdk/README.md),
[release](https://github.com/salute-developers/giga-edge-enhance/releases/tag/v1.0.0),
[SDK licence](https://github.com/salute-developers/giga-edge-enhance/blob/v1.0.0/LICENSE.txt),
[model licence](https://huggingface.co/ai-sage/GigaEdge-Enhance#license).

**DPDFNet2 HR** has full-band quality measurements alongside DeepFilterNet3.
Ceva publishes Apache-2.0 weights, including a 10 MB ONNX model, and sherpa-onnx
exposes stateful native inference at 48 kHz. The model alignment delay reported in the GigaEdge
comparison is 40 ms. In WorkAdventure's 50-clip VoiceBank+DEMAND experiment,
DeepFilterNet3 scored 3.22 PESQ-WB against 3.13 for DPDFNet2 HR and 3.02 for
DPDFNet8 HR. The 8–24 kHz log-spectral distances were 8.9, 16.2 and 17.7 dB,
respectively (lower is better). Both DPDFNet variants had higher DNSMOS OVRL
than DeepFilterNet3 on the experiment's three real clips, which were 16 kHz
recordings. The DPDFNet2 HR native run used 20% of the audio duration on one M4
core, and WorkAdventure did not complete a browser port. The headline DPDFNet
paper results use the models trained on 16 kHz speech. [Ceva model card](https://huggingface.co/Ceva-IP/DPDFNet),
[DPDFNet paper](https://arxiv.org/html/2512.16420v3),
[streaming runtime](https://k2-fsa.github.io/sherpa/onnx/speech-enhancement/dpdfnet.html),
[WorkAdventure experiment](https://github.com/workadventure/noise-suppression/blob/main/docs/experiments/fullband-denoisers/README.md),
[delay measurement](https://arxiv.org/html/2611.13243v4#S5.SS1).

**Inworld Voice Isolator realtime** is a reference for speech preservation.
Inworld's private full-band VIBE evaluation scores it at 0.718, ahead of streaming
DeepFilterNet3 (0.510) and FastEnhancer-L (0.589). Inworld explicitly licenses
both code and weights under Apache-2.0. The model has 58.2 million parameters,
a 233 MB checkpoint and 63 ms of model latency with the default 20 ms of
look-ahead. The official runtime is PyTorch. A community ONNX export measured
9.3 times real time on its CPU path at 40 ms pushes, and needed 80 ms pushes to
keep up on a laptop RTX 3080 on average. Use it as a listening reference when
testing speech preservation. [Inworld benchmark](https://inworld.ai/blog/introducing-voice-isolator),
[official model card](https://huggingface.co/inworld/voice-isolator),
[checkpoint size](https://huggingface.co/inworld/voice-isolator/tree/main),
[ONNX export benchmark](https://huggingface.co/moonbox-dev/voice-isolator-realtime-ONNX).

RNNoise remains the lightweight 48 kHz comparison with shipping AudioWorklet
examples. RNNoise 0.2 scored 1.53 PESQ-WB and 2.81 DNSMOS OVRL in GigaEdge's
EARS–WHAM v2 test. The GTCRN WASM port runs a 16 kHz model even when it accepts
48 kHz input, so it reduces the voice bandwidth to 8 kHz. [RNNoise worklet](https://github.com/jitsi/rnnoise#usage),
[GigaEdge paper, Table 3](https://arxiv.org/html/2611.13243v4#S6.SS1),
[GTCRN WASM](https://github.com/sapphi-red/gtcrn-wasm).

Use the previous DeepFilterNet3 build as the control in a blind listening test
against FastEnhancer Base and the GigaEdge hybrid. Include a DeepFilterNet3
render with a 25 dB attenuation limit. Korero previously used 100 dB (unlimited),
and WorkAdventure heard pumping and dropouts on its restaurant recording with
that setting. Its trials with 12–30 dB limits eliminated gaps after start-up.
Compare quiet speech, first syllables after a pause, keyboard, fan, room reverb
and nearby voices. Measure the delay from worklet input to output and count
dropouts with screen sharing active on a low-end desktop client. A replacement
for sound quality should win the listening test and keep its audio deadlines.
[Korero attenuation setting](https://github.com/WardPearce/korero/blob/bf4e39bfc51712d9de0f0fc05d02bd5a3cdb4a6a/frontend/src/lib/media/desktop-audio.ts),
[WorkAdventure listening experiment](https://github.com/workadventure/noise-suppression/blob/main/docs/experiments/fullband-denoisers/README.md#attenuation-limit-required).

## Original evaluation

Research date: 2026-11-29. This note compares ML noise suppressors that can run
in the Electron renderer and mobile WebViews through WebAssembly. Every claim links
to a primary source: upstream repositories, published packages, papers or specs.
Some figures are derived from reading source code rather than stated by the
authors, and those say so. Claims I could not check are marked **unverified**.

## Summary and recommendation

Use **RNNoise with the current xiph model** (the January 2025 model, after v0.2),
compiled to WebAssembly and run **inside korero's own AudioWorklet** ahead of the
existing activity detection and noise gate. Make it opt-in at first. When it is on,
request `noiseSuppression: false` from `getUserMedia` and keep echo cancellation.

- It is the only candidate that is fully permissively licensed (BSD-3-Clause code
  and weights), small (about 1.4 to 3.6 MB of WASM), single-threaded, fast enough
  for a 10 ms frame on a low-power CPU, and already proven in a browser
  AudioWorklet (Jitsi Meet).
- It runs at 48 kHz full band, which suits Opus. GTCRN does not: it is 16 kHz
  wideband.
- Added microphone latency is about 30 ms by my derivation: about 20 ms
  algorithmic plus at least 9.3 ms of 128-to-480 sample buffering. DeepFilterNet3
  would add about 50 ms.
- Build or vendor it from `xiph/rnnoise` directly. `@shiguredo/rnnoise-wasm`
  2025.1.5 is acceptable. Do not use `@sapphi-red/web-noise-suppressor` for
  RNNoise, because it bundles a 2022 fork that predates the v0.2 models.

**DeepFilterNet3** has the best published quality. It is now MIT/Apache-2.0 for
code and weights. It is not ready for korero's worklet:

- The upstream WASM build is about 20x too slow (16.7 ms per 10 ms frame in V8).
  The fix sits in unmerged pull requests.
- Community builds are 34 MB or fetch from a third-party CDN.
- Its 40 ms algorithmic latency is double RNNoise's.

Revisit it as a "high quality" option once upstream merges the tract 0.23 work.

**Do not pursue** Speex preprocess (classical, similar in kind to what Chromium
already does), ONNX Runtime Web (heavy, and threads need cross-origin isolation),
or Krisp and NVIDIA (closed).

## What korero does today

- `openMicrophone` in [desktop-audio.ts](../frontend/src/lib/media/desktop-audio.ts)
  asks `getUserMedia` for mono with `echoCancellation`, `noiseSuppression` and
  `autoGainControl` taken from `AudioPreferences`
  ([preferences.ts](../frontend/src/lib/preferences.ts)). The default is
  `noiseSuppression: true`.
- `microphoneProcessor` loads `voice-processor.js?url&no-inline` with
  `audioWorklet.addModule` and creates the `korero-voice` node.
- [voice-processor.js](../frontend/src/lib/media/voice-processor.js) works per
  128-sample render quantum. It applies the input level, push-to-talk and whisper
  gating, peak-based activity detection and an optional noise gate (threshold
  dB, attenuation dB, hold ms, 3 dB hysteresis), with a per-quantum gain ramp.
- In [web-voice.ts](../frontend/src/lib/media/web-voice.ts) the graph is
  `MediaStreamSource -> korero-voice -> MediaStreamAudioDestinationNode`. The
  destination track goes to mediasoup. Changing `input`, `echoCancellation`,
  `noiseSuppression` or `automaticGain` restarts sending. Other profile changes go
  to the worklet over its port.
- The `AudioContext` is created with no options in
  [desktop-voice.ts](../frontend/src/lib/media/desktop-voice.ts) and
  [browser-session.ts](../frontend/src/lib/connection/browser-session.ts). It
  therefore runs at the output device's rate, which may be 44.1 kHz. The Web Audio
  spec says the device rate is used when `sampleRate` is not given ([Web Audio
  1.1, AudioContext constructor](https://www.w3.org/TR/webaudio-1.1/#AudioContext-constructors)).
  [application-audio.ts](../frontend/src/lib/media/application-audio.ts) already
  uses `new AudioContext({ sampleRate: 48000 })` for application audio.
- Mobile: `browser-session.ts` builds `WebVoice` without a profile, so no
  worklet runs on Android or iOS. [frontend-architecture.md](frontend-architecture.md)
  says audio processing controls are desktop features. ML suppression would be
  desktop-only unless that changes.
- Electron 45.5.0 ships Chromium 156.0.8078.109 ([Electron DEPS at
  v45.5.0](https://github.com/electron/electron/blob/v45.5.0/DEPS)). The renderer
  sets no Content-Security-Policy and no COOP/COEP headers, and the `korero:`
  scheme is registered in [main.mjs](../frontend/electron/main.mjs).

### Is there a native audio path?

No. `frontend/.native/m140-linux-x86_64/` holds a prebuilt libwebrtc M140
(`WEBRTC_VERSION=140.7339.2`), libmediasoupclient and libsdptransform. It is
gitignored and is referenced only by Vite's watch ignore list. Commit `ffbf2f6`
("Replace native Rust client with Electron main-process implementation") removed
`frontend/native/` (Rust plus `cpp/voice.cpp`) and its WebRTC build. Its message
says "The renderer now handles voice locally". The directory is a leftover build
cache. The only native audio code left is application-audio capture through
`parec` in [application-audio.mjs](../frontend/electron/application-audio.mjs),
which does not touch the microphone. A native suppressor would only matter
outside the app, for example a PipeWire virtual microphone using DeepFilterNet's
LADSPA plugin ([ladspa/README.md](https://github.com/Rikorose/DeepFilterNet/blob/main/ladspa/README.md)).

## Comparison

| | RNNoise (xiph, current model) | DeepFilterNet3 | GTCRN | Speex DSP preprocess | Chromium WebRTC NS |
| --- | --- | --- | --- | --- | --- |
| Type | DSP + RNN (conv + 3x384 GRU) | DNN deep filtering | Tiny DNN | Classical | Classical (Wiener) |
| Code licence | BSD-3-Clause | MIT or Apache-2.0 | MIT | BSD-style (Xiph) | Already in Chromium |
| Weights licence | Shipped with no separate header; assumed BSD (unverified) | MIT or Apache-2.0 (README since 2026-11-06) | MIT (README of WASM port) | n/a | n/a |
| Last upstream activity | Commit 2025-02-22; release v0.2 2024-04-15 | Commit 2026-11-06; release v0.5.6 2023-08-31 | Commit 2026-08-03 | Commit 2025-07-05; release 1.2.1 2022-06-17 | Chromium 156 |
| Sample rate | 48 kHz only | 48 kHz only | 16 kHz (48 kHz via internal resampling) | Any | Any |
| Frame | 480 samples (10 ms) | 480 hop, 960 FFT | 256 at 16 kHz (768 at 48 kHz) | Caller-chosen (sapphi uses 128) | 10 ms |
| Algorithmic latency | About 20 ms (derived from source) | 40 ms (paper) | Unverified | Unverified | n/a |
| Published CPU | v0.1: 1.3% of one Haswell core; RTF 0.03 | RTF 0.19 on one notebook thread; WASM 16.7 ms per frame upstream, 0.8 ms in a fork | RTF 0.07 on i5-12400 (native) | Low (unverified) | n/a |
| WASM size | 1.44 MB (Jitsi, 2024 model), 3.6 MB (shiguredo, 2025 model), 0.15 MB (old 0.1 model) | 34 MB (lofcz fork, weights baked in) | 0.19 MB | 0.06 MB | n/a |
| Threads or SharedArrayBuffer | No | No (single-threaded build) | No | No | n/a |
| VoiceBank+DEMAND PESQ | 2.33 (v0.1, DF2 paper) | 3.17 | 2.87 | Not published | Not published |

Sources are given in each section below.

## RNNoise

**What it is.** A hybrid DSP and neural suppressor. The original paper describes
"20 ms windows with 50% overlap (10 ms offset)", critical-band gains estimated by
an RNN, and a pitch filter. The v0.1 network has 87,503 weights and costs
about 40 Mflops. It needed "around 1.3% of a single x86 core (Haswell
i7-4800MQ)" and 14% of a Raspberry Pi 3 core ([Valin, arXiv:1709.08243,
Sec. II and IV](https://arxiv.org/pdf/1709.08243)).

**Licence.** The repository is BSD-3-Clause ([COPYING](https://github.com/xiph/rnnoise/blob/main/COPYING)).
The model is not in git. `download_model.sh` fetches
`rnnoise_data-<sha256>.tar.gz` from `media.xiph.org`, with the hash pinned in
`model_version` ([download_model.sh](https://github.com/xiph/rnnoise/blob/main/download_model.sh),
[model_version](https://github.com/xiph/rnnoise/blob/main/model_version)). I
downloaded the current archive (`0a8755f8...`). The generated
`src/rnnoise_data.c` (78 MB of C source) and `rnnoise_data_little.c` have no
licence header. Treating them as covered by the repository's BSD licence is a
reasonable reading but is **unverified**. The README says the distributed models
"are now trained using only the publicly available datasets"
([README](https://github.com/xiph/rnnoise/blob/main/README), [datasets.txt](https://github.com/xiph/rnnoise/blob/main/datasets.txt)).

**Maintenance.** The latest release is v0.2 (2024-04-15). Its notes cite "improved
training, SSE4.1 and AVX2 optimizations, and run-time CPU detection" ([release
v0.2](https://github.com/xiph/rnnoise/releases/tag/v0.2)). After that release, the
model was replaced on 2024-08-12 and 2024-08-24, and again on 2025-01-30
("Augmentation/loss tuning, adding more noise data"). The last commit is
2025-02-22 ([commits](https://github.com/xiph/rnnoise/commits/main)). The GitHub
repository is a mirror. Upstream is `gitlab.xiph.org/xiph/rnnoise`
([README](https://github.com/xiph/rnnoise/blob/main/README)).

**Frame and model.** `FRAME_SIZE 480`, `WINDOW_SIZE (2*FRAME_SIZE)`
([denoise.h](https://github.com/xiph/rnnoise/blob/main/src/denoise.h)). The
current model is much larger than v0.1: conv 65->128, conv 128->384, then three
GRUs of 384 units (`rnnoise_data.h` in the model archive;
[rnn.c](https://github.com/xiph/rnnoise/blob/main/src/rnn.c)). There is also a
"little" model ([commit 904a876d](https://github.com/xiph/rnnoise/commit/904a876d)).
The input is float samples on a 16-bit scale. `@sapphi-red/web-noise-suppressor`
multiplies by 32767 before the call and divides after
(`dist/rnnoise/workletProcessor.js` in the npm package).

**Latency (derived).** `rnnoise_process_frame` applies the gains to
`delayed_X`, the previous frame's spectrum, and then synthesises it
([denoise.c](https://github.com/xiph/rnnoise/blob/main/src/denoise.c)). That is
one frame of look-ahead (10 ms) on top of the 10 ms overlap-add delay, about
20 ms in total. The paper states no delay figure, and xiph publishes no objective
quality figures for the v0.2 or later models (**unverified**).

**Quality.** These are third-party measurements of v0.1. On VoiceBank+DEMAND,
RNNoise scores PESQ 2.33 against 1.97 for the noisy input. On the DNS4 blind set,
DNSMOS SIG/BAK/OVL is 3.88/3.69/3.38, against 4.14/2.94/3.29 for the input
([DeepFilterNet2 paper, Tables 1-2](https://arxiv.org/pdf/2205.05474)). Note that
SIG falls below the noisy input, so v0.1 damages some speech.

### WASM ports

| Package | Licence | Wraps | Last publish | WASM |
| --- | --- | --- | --- | --- |
| [`@jitsi/rnnoise-wasm`](https://github.com/jitsi/rnnoise-wasm) 0.2.1 | Apache-2.0 (legacy `licenses` field, LICENSE file) | Async build: v0.1. Sync build: xiph `372f7b4` (2024-04-16, v0.2-era model) | 2025-02-03 | `rnnoise.wasm` 112 KB; `rnnoise-sync.js` with 1.44 MB of WASM inlined as base64 |
| [`@shiguredo/rnnoise-wasm`](https://github.com/shiguredo/rnnoise-wasm) 2025.1.5 | Apache-2.0 | xiph `70f1d256` (2025-02-22, current model), Emscripten 4.0.8, `-O2`, no SIMD | 2025-05-09 (repo commit 2026-07-14) | 3.6 MB inlined (`SINGLE_FILE=1`) |
| [`@timephy/rnnoise-wasm`](https://github.com/timephy/rnnoise-wasm) 1.0.0 | Apache-2.0 | Jitsi fork, "Updated RNNoise to 0.2", ships an AudioWorklet | 2024-08-07 | 1.44 MB inlined |
| [`@sapphi-red/web-noise-suppressor`](https://github.com/sapphi-red/web-noise-suppressor) 0.4.2 | MIT | `@shiguredo/rnnoise-wasm` **2022.2.0** (patched) | 2026-11-22 | `rnnoise.wasm` 153 KB, `rnnoise_simd.wasm` 157 KB |

Notes:

- The Jitsi README says the async `rnnoise.wasm` is still built from 0.1 for noise
  detection, and the sync version from 0.2 is "used for actual noise suppression
  within the context of an `AudioWorklet`" ([README](https://github.com/jitsi/rnnoise-wasm#usage);
  [build.sh](https://github.com/jitsi/rnnoise-wasm/blob/master/build.sh): `-Os`,
  `SINGLE_FILE=1`, `WASM_ASYNC_COMPILATION=0`).
- In its 2025.1.0 changelog, shiguredo moved from its own fork to upstream xiph,
  dropped SIMD for now and dropped custom model loading ([CHANGES.md](https://github.com/shiguredo/rnnoise-wasm/blob/develop/CHANGES.md)).
  Its build script still has SIMD as a TODO (`-msimd128 --enable-x86-rtcd`)
  ([build-rnnoise.sh](https://github.com/shiguredo/rnnoise-wasm/blob/develop/build-rnnoise.sh)).
  The project says it will not respond to issues or pull requests that were not
  first discussed on its Japanese-only Discord ([README](https://github.com/shiguredo/rnnoise-wasm#about-shiguredos-open-source-software)).
- sapphi-red pins `@shiguredo/rnnoise-wasm` `^2022.2.0`, resolved to 2022.2.0 with
  a patch ([pnpm-lock.yaml](https://github.com/sapphi-red/web-noise-suppressor/blob/main/pnpm-lock.yaml)).
  That version is from before shiguredo's "update RNNoise to v0.2", so its
  RNNoise node runs the old fork's model. The 150 KB WASM size is consistent with
  the v0.1 model.
- timephy's README says the Emscripten output "accesses `atob` and
  `self.location.href`", which are not available in `AudioWorkletGlobalScope`, so
  it ships polyfills ([README](https://github.com/timephy/rnnoise-wasm#changes)).

**Recommendation for korero.** Compile xiph/rnnoise at the current commit yourself
with Emscripten and `-msimd128`. The README recommends AVX2 or SSE4.1 for native
builds ([README](https://github.com/xiph/rnnoise/blob/main/README)), and a WASM
SIMD build should help similarly (**unverified**; there is a `vec_neon.h`/`vec_avx.h`
but no WASM SIMD path in `src/`). Export only `rnnoise_create`,
`rnnoise_process_frame`, `rnnoise_destroy`, `malloc` and `free`. Alternatively, vendor
`@shiguredo/rnnoise-wasm` 2025.1.5. Either way, pass the bytes into the worklet
rather than relying on base64 inlining (see Integration).

## DeepFilterNet (DF2 and DF3)

**What it is.** A two-stage, 48 kHz full-band enhancer. It first applies ERB-band
gains, then a deep filter on the low bands. In the DF3 paper: "48 kHz sampling
rate on 20 ms windows with a hop size of 10 ms. Additionally, a look-ahead of 2
frames is used resulting in an overall latency of 40 ms" ([Schröter et al.,
arXiv:2305.08227](https://arxiv.org/pdf/2305.08227)). The shipped DF3
`config.ini` matches: `sr = 48000`, `fft_size = 960`, `hop_size = 480`,
`df_lookahead = 2`, `conv_lookahead = 2`
([models/DeepFilterNet3.zip](https://github.com/Rikorose/DeepFilterNet/tree/main/models)).
The LADSPA plugin uses "a new model without any lookahead" with a minimum latency
of 20 ms ([ladspa/README.md](https://github.com/Rikorose/DeepFilterNet/blob/main/ladspa/README.md)).
The low-latency ONNX export `DeepFilterNet3_ll_onnx.tar.gz` (36 MB) is in
`models/`. Whether it has zero look-ahead is **unverified**.

**Quality** on VoiceBank+DEMAND, PESQ/CSIG/CBAK/COVL/STOI:

- DF2: 3.08/4.30/3.40/3.70/0.943
- DF3: 3.17/4.34/3.61/3.77/0.944

([DF3 paper, Table 1](https://arxiv.org/pdf/2305.08227)). DF2 on DNS4 blind
DNSMOS SIG/BAK/OVL is 4.20/4.43/3.88, against RNNoise's 3.88/3.69/3.38
([DF2 paper, Table 2](https://arxiv.org/pdf/2205.05474)).

**CPU.** DF2 has RTF 0.04 on a Core i5-8250U, with 2.31 M parameters and 0.36
GMACs. RNNoise is RTF 0.03 single-threaded on the same machine ([DF2 paper,
Table 1](https://arxiv.org/pdf/2205.05474)). DF3 has "real-time-factor of 0.19 on a
single threaded notebook CPU" ([DF3 abstract](https://arxiv.org/abs/2305.08227)).

**Licence.** All code is MIT or Apache-2.0. A 2026-11-06 commit changed the
README's licence section to "All code and model weights in this repository are
dual-licensed" ([commit 7b14b895](https://github.com/Rikorose/DeepFilterNet/commit/7b14b895)).
`libDF/Cargo.toml` declares `MIT/Apache-2.0`.

**Maintenance.** The last release is v0.5.6 (2023-08-31). Before the README licence
edit, the previous commit was 2024-10-17 ([commits](https://github.com/Rikorose/DeepFilterNet/commits/main)).
The repository is effectively dormant apart from that edit.

**WASM.** libDF has a `wasm` feature
([libDF/src/wasm.rs](https://github.com/Rikorose/DeepFilterNet/blob/main/libDF/src/wasm.rs)).
It exposes `df_create(model_bytes, atten_lim)`, `df_get_frame_length` and
`df_process_frame`. Each call returns a new `js_sys::Float32Array`, which means a
heap allocation per frame on the audio thread. The build uses
`wasm-pack build --target no-modules --features wasm`
([build_wasm_package.sh](https://github.com/Rikorose/DeepFilterNet/blob/main/scripts/build_wasm_package.sh)).
The `Build WASM Package` workflow has no successful run listed by the Actions API.
Its recent runs show `failure` (2026-08-14, 2026-08-20) and `action_required`
(2026-11-28) ([workflow](https://github.com/Rikorose/DeepFilterNet/actions/workflows/build_wasm.yml)).
Inference uses tract 0.21.4.

**The upstream WASM build is too slow for real time.** Open PR #695 bumps tract to
0.23, which has WASM SIMD kernels. It reports DF3 at "16.7 ms" average per
480-sample frame with tract 0.21.12, against "0.8 ms" with 0.23, under V8 in Node
([PR #695](https://github.com/Rikorose/DeepFilterNet/pull/695)). A 10 ms frame
must finish well under 10 ms. Related open PRs #683 and #687 add further SIMD
([#683](https://github.com/Rikorose/DeepFilterNet/pull/683),
[#687](https://github.com/Rikorose/DeepFilterNet/pull/687)). None of the three is
merged.

**Community builds (npm).**

- [`@lofcz/deepfilternet-web`](https://www.npmjs.com/package/@lofcz/deepfilternet-web)
  0.1.0 (MIT OR Apache-2.0, 2026-09-07) builds those PRs. It ships a 34 MB
  `df_bg.wasm` with DF3 weights baked in. Its worklet compiles synchronously with
  `new WebAssembly.Module` inside the worklet (`dist/worklet.js`). Its README
  example uses `noiseSuppression: false` with echo cancellation on.
- [`deepfilternet3-noise-filter`](https://www.npmjs.com/package/deepfilternet3-noise-filter)
  1.3.0 (Apache-2.0 OR MIT) loads WASM and the model from
  `https://cdn.mezon.ai/...` by default (README, `dist/index.esm.js`). A
  self-hosted desktop app should not fetch audio code from a third-party CDN.
- `@workadventure/noise-suppression` 0.2.0 (MIT, 152 MB unpacked) offers DTLN and
  DF3 ([npm](https://www.npmjs.com/package/@workadventure/noise-suppression)). I
  did not evaluate it.

**Verdict.** It has the best quality and clean licensing. Against it for now are
40 ms of latency, an unmerged performance fix upstream, multi-megabyte binaries
and dormant maintenance. If adopted later, run it in a dedicated Worker rather than
the AudioWorklet so a slow frame cannot glitch the render thread. That needs a
SharedArrayBuffer ring buffer and therefore cross-origin isolation (see below).

## GTCRN (via sapphi-red)

Not in the original candidate list, but `@sapphi-red/web-noise-suppressor`
0.4.2 now bundles it.

- GTCRN is an ICASSP 2024 model with "48.2 K parameters and 33.0 MMACs per
  second". It reports PESQ 2.87 on VCTK-DEMAND (RNNoise 2.29 in the same table)
  and streaming RTF 0.07 on an i5-12400 ([Xiaobin-Rong/gtcrn README](https://github.com/Xiaobin-Rong/gtcrn)).
  The licence is MIT, and the last commit is 2026-08-03.
- [`@sapphi-red/gtcrn-wasm`](https://github.com/sapphi-red/gtcrn-wasm) 0.0.3 (MIT)
  compiles the ONNX model with onnx2c and runs it with SIMD. It handles "16 kHz
  mono by default: 256-sample frames (16 ms)", with optional 48 kHz input that is
  "resampled to the 16 kHz model rate in wasm". Weights are MIT. The FFT is pffft,
  under an FFTPACK/UCAR licence, which adds another notice to ship.
- **It is a poor fit for korero.** At 16 kHz the output has no content above
  8 kHz, so it discards the full-band audio Opus at 48 kHz can carry. It is also a
  0.0.x package.

## Speex DSP preprocess

- `speex_preprocess` is a classical spectral suppressor with VAD and AGC
  ([xiph/speexdsp](https://github.com/xiph/speexdsp)). The licence is BSD-style
  Xiph ([COPYING](https://github.com/xiph/speexdsp/blob/master/COPYING)). The last
  release is 1.2.1 (2022-06-17), and the last commit 2025-07-05.
- In `@sapphi-red/web-noise-suppressor` it is a 56 KB WASM file
  ([speex-preprocess-wasm](https://github.com/sapphi-red/speex-preprocess-wasm), MIT
  per npm). It processes each 128-sample quantum directly at the context's sample
  rate, with no extra buffering (`dist/speex/workletProcessor.js`).
- It is the same kind of algorithm as Chromium's built-in suppressor (below), so it
  adds little for korero. Its algorithmic delay is **unverified**.

## Chromium built-in noise suppression (baseline)

- With `noiseSuppression: true`, Chromium runs the WebRTC audio processing module
  suppressor at `kHigh`:
  `apm_config.noise_suppression.level = ...NoiseSuppression::Level::kHigh`
  ([media/webrtc/helpers.cc at 156.0.8078.109](https://chromium.googlesource.com/chromium/src/+/refs/tags/156.0.8078.109/media/webrtc/helpers.cc)).
- The WebRTC `NoiseSuppressor` "Aggregates the Wiener filters into a single filter
  to use", so it is a classical statistical suppressor
  ([noise_suppressor.h](https://webrtc.googlesource.com/src/+/refs/heads/main/modules/audio_processing/ns/noise_suppressor.h)).
- It handles stationary noise and does little for keyboards, dogs and similar
  transient noise. That last point is general knowledge and **unverified** from a
  primary source.
- The constraint is defined in Media Capture and Streams. A source reports both
  `true` and `false` as capabilities when script can control it
  ([mediacapture-streams](https://www.w3.org/TR/mediacapture-streams/#dom-mediatrackcapabilities-noisesuppression)).

## Closed options

- **Krisp** ships a JavaScript SDK that runs its C++ engine as WebAssembly in a
  worker ([Krisp blog, 2023-03-24](https://krisp.ai/blog/breaking-the-audio-processing-barrier-on-the-web-with-krisp-js-sdk/)).
  It is proprietary. Access through an invitation-only SDK portal is
  **unverified** (reported by third-party integration guides). Jitsi Meet has a
  Krisp path next to RNNoise ([NoiseSuppressionEffect.ts](https://github.com/jitsi/jitsi-meet/blob/master/react/features/stream-effects/noise-suppression/NoiseSuppressionEffect.ts)).
  It does not fit a self-hosted open-source client.
- **NVIDIA Audio Effects SDK** (formerly Maxine AFX) targets Windows and Linux
  natively ([docs](https://docs.nvidia.com/maxine/afx/index.html)). It is
  proprietary and has no browser or WASM build documented.

## ONNX Runtime Web route

- [`onnxruntime-web`](https://www.npmjs.com/package/onnxruntime-web) 1.31.1 is
  MIT, published 2026-11-12, 150 MB unpacked.
- Multi-threading works "Only when the browser supports WebAssembly multi-threading
  and `crossOriginIsolated` mode is enabled". The proxy worker "cannot work in a
  Content Security Policy (CSP) restricted environment"
  ([ORT Web env flags](https://onnxruntime.ai/docs/tutorials/web/env-flags-and-session-options.html)).
- It could run DF3's ONNX export or GTCRN in a Worker. The runtime is far heavier
  than a purpose-built C or Rust build, and the dedicated ports above already
  avoid it.
- Running ORT inside `AudioWorkletGlobalScope` is **unverified**. Its loaders use
  `fetch`, which is not available there (see below).

## AudioWorklet constraints that shape integration

- **Render quantum.** The default is 128 frames ([Web Audio 1.1,
  AudioContextRenderSizeCategory](https://www.w3.org/TR/webaudio-1.1/#enumdef-audiocontextrendersizecategory)).
  The 1.1 draft adds `renderSizeHint`, but whether Chromium 156 accepts 480 is
  **unverified**. Do not depend on it.
- **No `fetch`, `atob` or `location`.** These come from
  `WindowOrWorkerGlobalScope`, which is included only by `Window` and
  `WorkerGlobalScope` ([HTML, WindowOrWorkerGlobalScope](https://html.spec.whatwg.org/multipage/webappapis.html#windoworworkerglobalscope);
  [Fetch, fetch method](https://fetch.spec.whatwg.org/#fetch-method)).
  `AudioWorkletGlobalScope` is `[Global=(Worklet, AudioWorklet)]` and derives
  from `WorkletGlobalScope` ([Web Audio 1.1](https://www.w3.org/TR/webaudio-1.1/#AudioWorkletGlobalScope)).
  This is why timephy polyfills `atob` and `self.location.href`.
- **`WebAssembly` is available.** The namespace and `Module`, `Instance` and
  `Memory` are `[Exposed=*]` ([WebAssembly JS API](https://webassembly.github.io/spec/js-api/)).
  `TextDecoder` and `TextEncoder` are `[Exposed=*]` in the Encoding standard
  ([Encoding](https://encoding.spec.whatwg.org/#interface-textdecoder)). Whether
  Chromium 156 exposes `TextDecoder` in worklets is **unverified**. Emscripten
  glue falls back to a JS decoder when it is absent (seen in sapphi's GTCRN glue).
- **Getting bytes in.** `processorOptions` is passed with `StructuredSerialize`
  ([Web Audio 1.1, AudioWorkletNode constructor](https://www.w3.org/TR/webaudio-1.1/#AudioWorkletNode-constructors)),
  so an `ArrayBuffer` of WASM bytes can be sent. sapphi-red does this: `loadRnnoise`
  fetches the bytes on the main thread (choosing SIMD with `wasm-feature-detect`),
  then the processor instantiates them asynchronously in its constructor and
  passes audio through until ready. Jitsi and shiguredo instead inline base64 and
  compile synchronously. That makes the worklet module 2 to 5 MB of JS, and the
  base64 decode may need `atob`. Posting a compiled `WebAssembly.Module` instead
  of bytes is **unverified** for worklets.
- **Threads and SharedArrayBuffer.** Shared memory needs a secure context and
  cross-origin isolation (`crossOriginIsolated`). This applies to shared
  `WebAssembly.Memory` too ([MDN SharedArrayBuffer](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer#security_requirements)).
  RNNoise, the GTCRN port and Speex are single-threaded and need none of it. Only
  a worker-hosted DF3 or ORT design would need COOP/COEP headers from the
  `korero:` protocol handler. Support for this in Android WebView and WKWebView
  for Capacitor's origins is **unverified**.
- **CSP.** korero sets none today. If one is added, WebAssembly needs
  `script-src 'wasm-unsafe-eval'` ([MDN script-src](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/script-src)).

### Buffering 128 into 480 (derived)

The quantum, 128 samples, does not divide the frame, 480 samples (gcd 32, lcm
1920). A processor gathers 480 input samples, denoises them and plays them out
128 at a time. Completed output only exists at multiples of 480 samples. The
backlog of unprocessed input at the end of a quantum takes values from 0 to 448 in
steps of 32. To avoid underrun, the output read position must therefore lag input
by at least **448 samples (9.33 ms at 48 kHz)**. sapphi-red's RNNoise worklet uses
a 1920-sample ring and reads 640 samples behind the write head (13.3 ms). Adding
RNNoise's own ~20 ms gives about **30 ms** of extra microphone latency. For DF3 it
would be about 50 ms.

## Interaction with browser NS and the noise gate

- **Browser NS.** Disable `noiseSuppression` in `getUserMedia` when ML suppression
  is on. Stacking a Wiener suppressor in front of a neural one gives the network
  input unlike its training data and compounds musical-noise artefacts. That is a
  reasoned recommendation, **unverified** by a korero listening test. Keep
  `echoCancellation` on: in Chromium the APM runs before the samples reach Web
  Audio, so AEC still sees the far-end reference. The lofcz DF3 README uses the
  same configuration. `autoGainControl` can stay user-controlled. AGC before
  RNNoise is fine, though very hot input may clip into the 16-bit scale.
- **Noise gate and activity detection.** Run ML suppression first, then the
  existing logic in `voice-processor.js`. The peak detector then sees the cleaned
  signal, so `activityThreshold` and `gateThresholdDb` work better, and users may
  not need the gate at all. Keep the gate as a user option rather than forcing it
  off. `rnnoise_process_frame` returns a voice probability
  ([rnnoise.h](https://github.com/xiph/rnnoise/blob/main/include/rnnoise.h)).
  It could later drive "activity" transmit mode more reliably than peak level.
- **Input level.** `inputLevel` is applied in the worklet. Apply it after
  suppression so the network sees the raw device level.

## Integration sketch for korero

This is a sketch only. Nothing here is implemented.

1. **Preference.** Add a voice-isolation setting to `AudioPreferences` alongside
   `noiseSuppression`. Either make `noiseSuppression` a three-way choice
   (`off | browser | rnnoise`) or add a boolean. Add it to the restart-triggering
   key list in `WebVoice.configure`, or toggle it live over the port because it
   lives in the worklet. Turning it on must also flip the `getUserMedia`
   constraint, which needs a restart.
2. **Sample rate.** Create the voice `AudioContext` with `{ sampleRate: 48000 }`
   in `desktop-voice.ts`. Chromium then resamples mic input and playback. The
   alternative is resampling to 48 kHz inside the worklet. RNNoise produces wrong
   results at any other rate, and sapphi's node only has the comment "Assumes
   sample rate to be 48kHz". Have the processor check the global `sampleRate` and
   bypass if it is not 48000.
3. **Loading.** In `microphoneProcessor`, fetch `rnnoise.wasm` once per app (Vite
   `?url` asset) and cache the `ArrayBuffer` or a compiled `WebAssembly.Module`.
   Pass the bytes as `processorOptions.wasm`. The worklet file is loaded with
   `?url&no-inline`, which copies it without bundling, so it cannot `import` the
   Emscripten glue. Either use a minimal hand-written import object (RNNoise needs
   little more than memory growth, and `-sSTANDALONE_WASM` or a manual
   `WebAssembly.instantiate` avoids the glue), or switch the worklet to Vite
   `?worker&url` bundling as timephy documents. Whether `?worker&url` output loads
   in `addModule` with korero's Vite config is **unverified**.
4. **Processor.** In `VoiceProcessor`:
   - in the constructor, start `WebAssembly.instantiate(options.wasm, imports)`.
     Until it resolves, pass audio through, or apply browser-style behaviour.
   - allocate one `DenoiseState`, and input and output pointers of 480 floats,
     once.
   - each `process()` call copies 128 input samples into a 1920-sample ring.
     Whenever 480 are available, scale by 32768 into the WASM heap, call
     `rnnoise_process_frame`, scale back, write into an output ring and keep the
     returned VAD probability.
   - read 128 samples from the output ring at a fixed 448 to 640 sample lag. Run
     the existing level, activity, gate and talk logic on that denoised block.
   - no allocation in `process()` (the libDF binding fails this); reuse typed
     arrays over `memory.buffer` and re-create the views if memory grows.
   - free the state when the port closes. `web-voice.ts` already calls
     `processor.port.close()`. Add an explicit message so WASM memory is freed
     before the node is dropped, as sapphi does in `destroy`.
5. **Settings page.** The monitor in `settings/audio/+page.svelte` opens the mic
   with `noiseSuppression: false` and its own context. Route it through the same
   processor so users can hear the effect.
6. **Notices.** The frontend has no third-party notice collection today.
   `backend/scripts/notices.ts` covers only the server, and
   `electron-builder.yml` has no licence entries. Shipping RNNoise in a binary
   requires reproducing its BSD-3 copyright and conditions. A wrapper adds
   Apache-2.0 (shiguredo or Jitsi) or MIT (sapphi). Emscripten-generated glue
   carries Emscripten's licence, and whether attribution is needed for emitted
   code is **unverified**.

## Open questions

- What is the actual WASM CPU cost of the current RNNoise model (3x384 GRU) on
  low-end laptops, with and without `-msimd128`? Running the packages locally was
  not permitted in this session. The v0.1 numbers (1.3% of a core) do not carry
  over to a model this much larger.
- Should korero ship the "little" model by default for lower CPU cost? There are
  no published quality numbers for either current model.
- Does Chromium 156 accept `renderSizeHint: 480` or `"hardware"` for an
  `AudioContext`, which would remove the ring buffer?
- Can a compiled `WebAssembly.Module` be posted into the worklet via
  `processorOptions`, avoiding a compile per node?
- Will ML suppression ever reach mobile? Today mobile builds skip the worklet, and
  the Capacitor WebView's AudioWorklet and WASM SIMD support would need testing.
- Does upstream DeepFilterNet merge PRs #683, #687 and #695? If so, a
  worker-hosted DF3 path with COOP/COEP on `korero:` becomes worth prototyping.
- Licence wording for the RNNoise model data files. Ask xiph to confirm the BSD
  licence covers `rnnoise_data*.c`, or treat it as BSD per the repository
  `COPYING`.
