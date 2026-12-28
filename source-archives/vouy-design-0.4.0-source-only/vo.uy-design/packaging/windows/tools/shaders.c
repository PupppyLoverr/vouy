/* Compiles the shaders of gpui_renderer_d3d11 as its build.rs does with fxc /O3.
 * Usage: shaders.exe D3DCOMPILER_DLL SHADERS_HLSL OUT_DIR
 * For each shader it writes NAME.cso and, from the same compiler, the listing NAME.asm. */
#include <windows.h>
#include <d3dcompiler.h>
#include <stdio.h>

static const char *MODULES[] = {
    "quad", "opaque_quad", "shadow", "path_tile", "underline",
    "monochrome_sprite", "subpixel_sprite", "polychrome_sprite",
};
static const char *STAGES[2][2] = {{"vertex", "vs"}, {"fragment", "ps"}};

static int save(const char *path, ID3DBlob *blob) {
    FILE *f = fopen(path, "wb");
    if (!f) return 0;
    size_t size = blob->lpVtbl->GetBufferSize(blob);
    int ok = fwrite(blob->lpVtbl->GetBufferPointer(blob), 1, size, f) == size;
    return fclose(f) == 0 && ok;
}

int main(int argc, char **argv) {
    if (argc != 4) return fprintf(stderr, "usage: shaders DLL HLSL OUT\n"), 2;
    HMODULE dll = LoadLibraryA(argv[1]);
    if (!dll) return fprintf(stderr, "can not load %s\n", argv[1]), 1;
    pD3DCompile compile = (pD3DCompile)(void *)GetProcAddress(dll, "D3DCompile");
    pD3DDisassemble disassemble = (pD3DDisassemble)(void *)GetProcAddress(dll, "D3DDisassemble");
    if (!compile || !disassemble) return fprintf(stderr, "%s is not a shader compiler\n", argv[1]), 1;

    FILE *f = fopen(argv[2], "rb");
    if (!f) return fprintf(stderr, "can not open %s\n", argv[2]), 1;
    fseek(f, 0, SEEK_END);
    long size = ftell(f);
    rewind(f);
    char *source = malloc(size > 0 ? size : 1);
    if (size <= 0 || !source || fread(source, 1, size, f) != (size_t)size) return fprintf(stderr, "can not read %s\n", argv[2]), 1;
    fclose(f);

    for (size_t m = 0; m < sizeof MODULES / sizeof *MODULES; m++) {
        for (int s = 0; s < 2; s++) {
            char entry[64], profile[16], path[MAX_PATH];
            snprintf(entry, sizeof entry, "%s_%s", MODULES[m], STAGES[s][0]);
            snprintf(profile, sizeof profile, "%s_4_1", STAGES[s][1]);
            ID3DBlob *code = NULL, *messages = NULL, *listing = NULL;
            HRESULT hr = compile(source, size, "shaders.hlsl", NULL, NULL, entry, profile, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &code, &messages);
            if (messages) fprintf(stderr, "%s: %s", entry, (char *)messages->lpVtbl->GetBufferPointer(messages));
            if (FAILED(hr) || !code) return fprintf(stderr, "%s failed: %08lx\n", entry, (unsigned long)hr), 1;
            hr = disassemble(code->lpVtbl->GetBufferPointer(code), code->lpVtbl->GetBufferSize(code), 0, NULL, &listing);
            if (FAILED(hr) || !listing) return fprintf(stderr, "%s has no valid code: %08lx\n", entry, (unsigned long)hr), 1;
            snprintf(path, sizeof path, "%s/%s_%s.cso", argv[3], MODULES[m], STAGES[s][1]);
            if (!save(path, code)) return fprintf(stderr, "can not write %s\n", path), 1;
            snprintf(path, sizeof path, "%s/%s_%s.asm", argv[3], MODULES[m], STAGES[s][1]);
            if (!save(path, listing)) return fprintf(stderr, "can not write %s\n", path), 1;
        }
    }
    return 0;
}
