# FastEnhancer Base at 48 kHz

`fastenhancer_b.onnx` is the stateful waveform model from the upstream
[48 kHz ONNX release](https://github.com/aask1357/fastenhancer/releases/tag/onnx-48khz-v1).
Korero includes the [upstream MIT licence](LICENSE).

SHA-256 `70e23bba3d41e80d30ebc5eba39d9df64f0e0315f31c772022bb17576c4d96bf`.

The model accepts 512 mono samples per call and returns 512 samples and updated
state. The output has one frame of model delay. Check the input and output
shapes in [the worker](../../../src/lib/media/noise-suppression.worker.ts) when
updating the model.
