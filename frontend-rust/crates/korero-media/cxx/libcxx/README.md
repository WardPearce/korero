`__config_site` and `__assertion_handler` from Chromium's `buildtools/third_party/libc++` at
`refs/branch-heads/7339` (M140). The prebuilt libwebrtc bundles Chromium's libc++, whose headers it
ships without these two generated files. Compiling against them gives the same ABI
(`std::__Cr`, ABI version 2). BSD-style (Chromium) and Apache-2.0 WITH LLVM-exception (LLVM).
