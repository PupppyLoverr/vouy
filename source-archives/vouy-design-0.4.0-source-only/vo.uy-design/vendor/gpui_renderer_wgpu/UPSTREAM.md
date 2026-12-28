# gpui_renderer_wgpu

A copy of [gpui_renderer_wgpu](https://crates.io/crates/gpui_renderer_wgpu) 0.3.0, Apache-2.0, without its benchmarks. Changes, all in `src/wgpu_context.rs` and `src/wgpu_renderer.rs` and marked with "vo.uy Design":

- OpenGL is started only when Vulkan finds no graphics card that can show the window. Upstream starts both, and the driver that is not used stays in memory.
- On a computer without a graphics card, software Vulkan is taken at once.
- The checks of indirect draws are off, because the renderer has none.
- The pipeline for video surfaces is not made. Upstream makes it and never uses it here.

To see every change, compare `src` with the crate. When gpui is updated, take the new crate and apply them again, or drop this folder if upstream does the same.
