const std = @import("std");

const lanes = 32;

pub fn swapRedBlue(pixels: []u8) void {
    const mask: @Vector(lanes, i32) = comptime blk: {
        var m: [lanes]i32 = undefined;
        for (0..lanes / 4) |p| {
            m[p * 4] = p * 4 + 2;
            m[p * 4 + 1] = p * 4 + 1;
            m[p * 4 + 2] = p * 4;
            m[p * 4 + 3] = p * 4 + 3;
        }
        break :blk m;
    };
    var i: usize = 0;
    while (i + lanes <= pixels.len) : (i += lanes) {
        const chunk: @Vector(lanes, u8) = pixels[i..][0..lanes].*;
        pixels[i..][0..lanes].* = @shuffle(u8, chunk, undefined, mask);
    }
    while (i + 4 <= pixels.len) : (i += 4) std.mem.swap(u8, &pixels[i], &pixels[i + 2]);
}

test "swaps every pixel once" {
    var data: [4 * 13]u8 = undefined;
    for (&data, 0..) |*b, i| b.* = @intCast(i);
    swapRedBlue(&data);
    for (0..13) |p| {
        try std.testing.expectEqual(@as(u8, @intCast(p * 4 + 2)), data[p * 4]);
        try std.testing.expectEqual(@as(u8, @intCast(p * 4)), data[p * 4 + 2]);
        try std.testing.expectEqual(@as(u8, @intCast(p * 4 + 3)), data[p * 4 + 3]);
    }
}
