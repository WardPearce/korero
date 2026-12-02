import adapter from "@sveltejs/adapter-static";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

export default {
  preprocess: vitePreprocess(),
  kit: {
    adapter: adapter({ pages: "dist", assets: "dist", fallback: "index.html" }),
    alias: { "#lib": "./src/lib" },
    csp: {
      mode: "auto",
      directives: {
        // DeepFilterNet compiles its bundled model. Watch Party loads the official IFrame API when it displays a YouTube source.
        "script-src": ["self", "wasm-unsafe-eval", "https://www.youtube.com/iframe_api", "https://www.youtube.com/s/player/", "https://s.ytimg.com/yts/"],
        "worker-src": ["self", "blob:"], // Tone.js creates a Blob worker for UI sounds.
        "object-src": ["none"],
        "frame-src": ["https://www.youtube-nocookie.com"], // Restrict video frames to YouTube’s privacy-enhanced embed host.
        "base-uri": ["none"],
      },
    },
  },
};
