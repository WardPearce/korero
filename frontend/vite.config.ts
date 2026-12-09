import { existsSync, readFileSync } from "node:fs";
import { isIP } from "node:net";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { parse } from "smol-toml";
import { defineConfig, searchForWorkspaceRoot } from "vite";

/** ONNX Runtime's WebAssembly for Kokoro speech; the package's exports hide its `dist` folder. */
const ortDist = dirname(fileURLToPath(import.meta.resolve("onnxruntime-web")));
const ortAssets = [
  { find: /^#ort-wasm(?=\?url$)/, replacement: resolve(ortDist, "ort-wasm-simd-threaded.jsep.wasm") },
  { find: /^#ort-mjs(?=\?url$)/, replacement: resolve(ortDist, "ort-wasm-simd-threaded.jsep.mjs") },
];

function loadBackendConfig() {
  const backend = resolve(import.meta.dirname, "../backend");
  const directory = resolve(backend, process.env.VOICE_DATA_DIR ?? "data");
  const file = process.env.VOICE_CONFIG ? resolve(backend, process.env.VOICE_CONFIG)
    : [resolve(directory, "server.toml"), resolve(backend, "server.toml")].find(existsSync);
  return file ? parse(readFileSync(file, "utf8")) : {};
}

export default defineConfig(({ command, isPreview }) => {
  const config = command === "serve" && !isPreview ? loadBackendConfig() : {};
  const server = config.server as { port?: number; public_addresses?: string[] } | undefined;
  const port = Number(process.env.VOICE_SERVER_PORT ?? server?.port ?? 8443);
  if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("Invalid backend server port");
  const addresses = process.env.VOICE_SERVER_PUBLIC_ADDRESSES;
  const address = (addresses === undefined ? server?.public_addresses : JSON.parse(addresses))?.[0];
  const voiceServer = typeof address === "string" && address ? `${isIP(address) === 6 ? `[${address}]` : address}:${port}` : "";
  const tls = config.tls as { mode?: string } | undefined;
  const backendProtocol = (process.env.VOICE_TLS_MODE ?? tls?.mode) === "proxy" ? "http" : "https";

  return {
    plugins: [
      tailwindcss(),
      sveltekit({
        preprocess: vitePreprocess(),
        adapter: adapter({ pages: "dist", assets: "dist", fallback: "index.html" }),
        alias: { "#lib": "./src/lib" },
        csp: {
          mode: "auto",
          directives: {
            // On-device inference compiles WebAssembly. Watch Party loads the official IFrame API when it displays a YouTube source.
            "script-src": ["self", "wasm-unsafe-eval", "https://www.youtube.com/iframe_api", "https://www.youtube.com/s/player/", "https://s.ytimg.com/yts/"],
            "worker-src": ["self", "blob:"], // Tone.js creates a Blob worker for UI sounds.
            "object-src": ["none"],
            "frame-src": ["https://www.youtube-nocookie.com"], // Restrict video frames to YouTube’s privacy-enhanced embed host.
            "base-uri": ["none"],
          },
        },
      }),
    ],
    clearScreen: false,
    resolve: { alias: ortAssets },
    worker: { format: "es" },
    // The SDK is imported from source; pre-bundling would cache a stale copy after SDK edits.
    optimizeDeps: { exclude: ["korero-chat"] },
    define: {
      "import.meta.env.VITE_DEFAULT_SERVER": JSON.stringify(voiceServer),
      "import.meta.env.VITE_DEV_ACCOUNT_PROVIDER": JSON.stringify(`localhost:${port}`),
    },
    server: {
      host: "127.0.0.1",
      port: 1420,
      strictPort: true,
      fs: { allow: [searchForWorkspaceRoot(import.meta.dirname), resolve(import.meta.dirname, "../sdk")] },
      proxy: {
        "/api/v1/hosted-account/": {
          target: `${backendProtocol}://127.0.0.1:${port}`,
          // The development backend generates a self-signed loopback certificate.
          secure: false,
          changeOrigin: true,
        },
      },
      // Ignore SDK files from earlier desktop builds.
      watch: {
        ignored: ["**/.native/**"],
      },
    },
  };
});
