# Compiled Direct3D 11 shaders

GPUI draws on Windows with 16 small shader programs. Its build script normally makes them with Microsoft's `fxc.exe`, which only runs on Windows. The `.cso` files here are the same shaders, compiled on Linux, so that `scripts/package-windows.sh` can build a release there.

- Source: `src/shaders.hlsl` of `gpui_renderer_d3d11`, Apache-2.0, unchanged. The exact version and checksum are in `VERSION`.
- Compiler: vkd3d-shader (LGPL-2.1-or-later), the HLSL compiler of the Wine project, driven by `hlslc.c`. Only its output is kept here. Nothing from Microsoft is used or included.
- Settings: `vs_4_1` and `ps_4_1`, the profiles GPUI's build script asks for.

`vkd3d.patch` changes three things in the compiler, because the Direct3D 11 specification is stricter than Wine:

1. Shader model 4 programs that read structured buffers must say so with `enableRawAndStructuredBuffers` (specification 18.7.3.2).
2. The pixel position must be interpolated without perspective (specification 22.3, `position`).
3. The address of a structured read selects one component instead of a swizzle (specification 22.4.12).

After a GPUI update, run `scripts/build-windows-shaders.sh`. On a Windows machine with the Windows SDK, leave `GPUI_SHADERS_DIR` unset and GPUI compiles the shaders itself.
