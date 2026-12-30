const std = @import("std");

const allocator = std.heap.wasm_allocator;

/// Allocate `len` bytes in WASM linear memory. Returns 0 on failure or zero length.
export fn alloc(len: usize) usize {
    if (len == 0) return 0;
    const slice = allocator.alloc(u8, len) catch return 0;
    return @intFromPtr(slice.ptr);
}

/// Free `len` bytes previously allocated by `alloc`.
export fn free(ptr: usize, len: usize) void {
    if (ptr == 0 or len == 0) return;
    const raw: [*]u8 = @ptrFromInt(ptr);
    allocator.free(raw[0..len]);
}

inline fn isAsciiAlnum(c: u8) bool {
    return (c >= 'a' and c <= 'z') or
        (c >= 'A' and c <= 'Z') or
        (c >= '0' and c <= '9') or
        c == '_';
}

inline fn isAsciiSpace(c: u8) bool {
    return c == ' ' or c == '\t' or c == '\n' or c == '\r' or c == 0x0b or c == 0x0c;
}

inline fn toLowerAscii(c: u8) u8 {
    return if (c >= 'A' and c <= 'Z') c + 32 else c;
}

/// Fast BPE-approximated token counter operating directly on UTF-8 bytes.
export fn count_tokens(ptr: [*]const u8, len: usize) u32 {
    if (len == 0) return 0;
    const data = ptr[0..len];
    var tokens: u32 = 0;
    var i: usize = 0;

    while (i < data.len) {
        const c = data[i];
        if (isAsciiSpace(c)) {
            i += 1;
            continue;
        }
        if (c >= 0x80) {
            // Count each UTF-8 multibyte codepoint as ~1 token (leading byte only).
            if ((c & 0xC0) != 0x80) {
                tokens += 1;
            }
            i += 1;
            continue;
        }
        if (isAsciiAlnum(c)) {
            const start = i;
            while (i < data.len and isAsciiAlnum(data[i])) : (i += 1) {}
            const word_len: u32 = @intCast(i - start);
            tokens += (word_len + 3) / 4;
            continue;
        }
        // Punctuation / operator: pair common 2-char operators into 1 token.
        if (i + 1 < data.len) {
            const n = data[i + 1];
            const is_pair = (c == '=' and (n == '=' or n == '>')) or
                (c == '!' and n == '=') or
                (c == '<' and (n == '=' or n == '<')) or
                (c == '>' and (n == '=' or n == '>')) or
                (c == '&' and n == '&') or
                (c == '|' and n == '|') or
                (c == ':' and n == ':') or
                (c == '-' and n == '>') or
                (c == '/' and n == '/');
            if (is_pair) {
                tokens += 1;
                i += 2;
                continue;
            }
        }
        tokens += 1;
        i += 1;
    }

    return tokens;
}

/// Counts logical lines in UTF-8 text. Empty text has 0 lines.
export fn count_lines(ptr: [*]const u8, len: usize) u32 {
    if (len == 0) return 0;
    const data = ptr[0..len];
    var lines: u32 = 0;
    for (data) |c| {
        if (c == '\n') lines += 1;
    }
    if (data[data.len - 1] != '\n') {
        lines += 1;
    }
    return lines;
}

/// Case-insensitive ASCII substring search. Returns 0-based byte offset or -1.
export fn search_substring(
    hay_ptr: [*]const u8,
    hay_len: usize,
    needle_ptr: [*]const u8,
    needle_len: usize,
) i32 {
    if (needle_len == 0) return 0;
    if (needle_len > hay_len) return -1;

    const hay = hay_ptr[0..hay_len];
    const needle = needle_ptr[0..needle_len];
    const last_start = hay_len - needle_len;
    const first_lower = toLowerAscii(needle[0]);

    var i: usize = 0;
    while (i <= last_start) : (i += 1) {
        if (toLowerAscii(hay[i]) != first_lower) continue;
        var j: usize = 1;
        while (j < needle_len and toLowerAscii(hay[i + j]) == toLowerAscii(needle[j])) : (j += 1) {}
        if (j == needle_len) {
            return @intCast(i);
        }
    }
    return -1;
}

/// Standard 32-bit FNV-1a hash over raw bytes.
export fn fnv1a_hash(ptr: [*]const u8, len: usize) u32 {
    var hash: u32 = 0x811c9dc5;
    if (len == 0) return hash;
    const data = ptr[0..len];
    for (data) |b| {
        hash ^= @as(u32, b);
        hash *%= 0x01000193;
    }
    return hash;
}
