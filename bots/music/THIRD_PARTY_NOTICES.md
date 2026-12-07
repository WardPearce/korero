# Third-party notices

The Kōrero music bot is licensed under the GNU Affero General Public License v3.0 only (see `LICENSE`), the same
licence as the Kōrero SDK it links against. No third-party source code is copied into this package; the components
below are used as dependencies or as separate programs. Their full licence texts ship inside each package
(`node_modules/<name>/LICENSE*`) and, in the Docker image, under `/usr/share/doc` (Debian packages) and
`/opt/yt-dlp/lib/python3*/site-packages/*.dist-info` (Python packages).

## Node.js packages bundled with the bot

| Package | Version | Licence | Use |
| --- | --- | --- | --- |
| korero-chat | 0.1.28 | AGPL-3.0-only | Kōrero authentication, signalling, chat |
| mediasoup-client | 3.26.0 | ISC | WebRTC negotiation with Kōrero's mediasoup SFU |
| @roamhq/wrtc (+ platform binary) | 0.10.0 | BSD-2-Clause | Native WebRTC for Node.js (bundles Google's libwebrtc, BSD-3-Clause, and its third-party components) |
| undici | 8.14.1 | MIT | HTTPS and WebSocket with a pinned server certificate |
| @noble/curves, @noble/hashes | 2.4.0 | MIT | Ed25519 identity signatures (via korero-chat) |
| awaitqueue, fake-mediastreamtrack, h264-profile-level-id | — | ISC | mediasoup-client dependencies |
| debug, ms, sdp-transform, supports-color, events, @lukeed/uuid, @lukeed/csprng, domexception | — | MIT | Transitive dependencies |
| webidl-conversions | 7.0.0 | BSD-2-Clause | Transitive dependency |

Run `npm ls --omit=dev --all` for the exact tree resolved from `package-lock.json`.

## Programs the bot runs

These are separate executables started as child processes; they are not linked into the bot.

| Program | Licence | Notes |
| --- | --- | --- |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Unlicense | Installed from PyPI as `yt-dlp[default]` |
| [yt-dlp-ejs](https://github.com/yt-dlp/ejs) | Unlicense AND MIT AND ISC | YouTube JavaScript challenge solver scripts, installed with `yt-dlp[default]` |
| Python packages pulled in by `yt-dlp[default]` (brotli, certifi, mutagen, pycryptodomex, requests, urllib3, websockets, …) | MIT, MPL-2.0, BSD, Apache-2.0, Public Domain | See each package's `dist-info` |
| [Deno](https://deno.com) | MIT | JavaScript runtime used by yt-dlp for EJS |
| [FFmpeg](https://ffmpeg.org) | LGPL-2.1-or-later / GPL-2.0-or-later | Debian's build, which enables GPL components |
| [Node.js](https://nodejs.org) | MIT | Bot runtime (official `node` image) |
| [tini](https://github.com/krallin/tini) | MIT | Init process in the container |

## Content

The bot plays media from YouTube on request. Operators are responsible for making sure their use, and the content
played, complies with YouTube's Terms of Service, copyright law and any licences that apply where they run it.
