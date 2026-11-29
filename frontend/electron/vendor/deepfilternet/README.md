# DeepFilterNet3 WASM

`df_bg.wasm` is the SIMD build distributed in
[`@lofcz/deepfilternet-web` 0.1.0](https://www.npmjs.com/package/@lofcz/deepfilternet-web/v/0.1.0).
It includes the DeepFilterNet3 model weights. The binary is distributed under
the accompanying MIT and Apache 2.0 licence options. [Build source at the published revision](https://github.com/lofcz/DeepFilterNet/tree/773cf0ca65da1f82bc63ee5d8fd15d9314190231/packages/web).

SHA-256 `596034b83a03b546f33daa14b791bcdb59655cb3a07053ac39ddb0ba42c52fa4`.

When updating the binary, check the wasm-bindgen imports and exports used by
[worklet](../../../src/lib/media/deep-filter-processor.js) and run its tests against the
replacement.
