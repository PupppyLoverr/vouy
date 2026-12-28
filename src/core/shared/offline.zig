const std = @import("std");
const io_mod = @import("io.zig");

pub const remote_provider_message = "offline mode allows only local models (Ollama, llama.cpp)";

var command_line_enabled = std.atomic.Value(bool).init(false);

pub fn enabled() bool {
    return command_line_enabled.load(.acquire) or
        std.mem.eql(u8, io_mod.getenv("VOUY_OFFLINE") orelse "", "1");
}

pub fn setFromFlag(value: bool) void {
    if (value) command_line_enabled.store(true, .release);
}

pub fn clearCommandLineFlag() void {
    command_line_enabled.store(false, .release);
}

pub fn allowsHost(host: []const u8) bool {
    return std.mem.eql(u8, host, "localhost") or
        std.mem.eql(u8, host, "127.0.0.1") or
        std.mem.eql(u8, host, "::1");
}

pub fn allowsBaseUrl(url: []const u8) bool {
    const scheme_end = std.mem.indexOf(u8, url, "://") orelse return false;
    const authority_start = scheme_end + 3;
    const authority_end = authority_start + (std.mem.indexOfAny(u8, url[authority_start..], "/?#") orelse url.len - authority_start);
    const authority = url[authority_start..authority_end];
    if (authority.len == 0 or std.mem.indexOfScalar(u8, authority, '@') != null) return false;

    if (authority[0] == '[') {
        const close = std.mem.indexOfScalar(u8, authority, ']') orelse return false;
        if (close + 1 < authority.len and authority[close + 1] != ':') return false;
        return allowsHost(authority[1..close]);
    }
    const host_end = std.mem.indexOfScalar(u8, authority, ':') orelse authority.len;
    return allowsHost(authority[0..host_end]);
}

test "offline provider hosts must match the exact loopback names" {
    try std.testing.expect(allowsBaseUrl("http://localhost:11434/v1"));
    try std.testing.expect(allowsBaseUrl("https://127.0.0.1:8080/v1"));
    try std.testing.expect(allowsBaseUrl("http://[::1]:9000/v1"));
    try std.testing.expect(!allowsBaseUrl("http://localhost.example:11434/v1"));
    try std.testing.expect(!allowsBaseUrl("http://0.0.0.0:11434/v1"));
    try std.testing.expect(!allowsBaseUrl("http://user@localhost:11434/v1"));
}
