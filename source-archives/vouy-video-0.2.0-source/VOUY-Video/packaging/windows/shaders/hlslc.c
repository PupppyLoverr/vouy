/* Compiles GPUI's Direct3D 11 shaders with vkd3d-shader (LGPL) instead of Microsoft's fxc.exe.
 *   hlslc in.hlsl entry profile out.cso     like fxc /T profile /E entry /O3 /Fo out.cso in.hlsl
 *   hlslc -d in.cso                         prints the assembly
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vkd3d_shader.h>

static struct vkd3d_shader_code load(const char *path) {
    struct vkd3d_shader_code c = {0};
    FILE *f = fopen(path, "rb");
    if (!f) { fprintf(stderr, "cannot open %s\n", path); exit(2); }
    fseek(f, 0, SEEK_END); c.size = ftell(f); fseek(f, 0, SEEK_SET);
    char *p = malloc(c.size + 1);
    if (fread(p, 1, c.size, f) != c.size) exit(2);
    p[c.size] = 0; c.code = p; fclose(f);
    return c;
}

int main(int argc, char **argv) {
    int dis = argc == 3 && !strcmp(argv[1], "-d");
    if (!dis && argc != 5) { fprintf(stderr, "usage: hlslc in.hlsl entry profile out.cso | hlslc -d in.cso\n"); return 2; }
    const struct vkd3d_shader_compile_option options[] = {
        {VKD3D_SHADER_COMPILE_OPTION_API_VERSION, VKD3D_SHADER_API_VERSION_2_2},
        {VKD3D_SHADER_COMPILE_OPTION_STRIP_DEBUG, 1},
        {VKD3D_SHADER_COMPILE_OPTION_IEEE_754_FP, 0},
        {VKD3D_SHADER_COMPILE_OPTION_BACKWARD_COMPATIBILITY, VKD3D_SHADER_COMPILE_OPTION_CONST_GLOBAL_UNIFORMS},
    };
    struct vkd3d_shader_hlsl_source_info hlsl = {.type = VKD3D_SHADER_STRUCTURE_TYPE_HLSL_SOURCE_INFO};
    struct vkd3d_shader_compile_info info = {.type = VKD3D_SHADER_STRUCTURE_TYPE_COMPILE_INFO};
    struct vkd3d_shader_code out;
    char *messages = NULL;
    info.source = load(dis ? argv[2] : argv[1]);
    info.source_name = "shaders.hlsl";
    info.log_level = VKD3D_SHADER_LOG_INFO;
    info.options = options;
    if (dis) {
        info.source_type = VKD3D_SHADER_SOURCE_DXBC_TPF;
        info.target_type = VKD3D_SHADER_TARGET_D3D_ASM;
        info.option_count = 1;
    } else {
        hlsl.entry_point = argv[2]; hlsl.profile = argv[3];
        info.next = &hlsl;
        info.source_type = VKD3D_SHADER_SOURCE_HLSL;
        info.target_type = VKD3D_SHADER_TARGET_DXBC_TPF;
        info.option_count = sizeof(options) / sizeof(options[0]);
    }
    int ret = vkd3d_shader_compile(&info, &out, &messages);
    if (messages && *messages) fprintf(stderr, "%s\n", messages);
    if (ret < 0) { fprintf(stderr, "vkd3d-shader failed: %d\n", ret); return 1; }
    FILE *f = dis ? stdout : fopen(argv[4], "wb");
    if (!f) return 2;
    fwrite(out.code, 1, out.size, f);
    return fclose(f) ? 2 : 0;
}
