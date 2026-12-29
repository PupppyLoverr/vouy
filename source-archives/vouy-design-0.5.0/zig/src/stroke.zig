const std = @import("std");

pub const Point = extern struct { x: f32, y: f32 };

fn distanceSquared(p: Point, a: Point, b: Point) f32 {
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const len = dx * dx + dy * dy;
    var t: f32 = 0;
    if (len > 0) t = std.math.clamp(((p.x - a.x) * dx + (p.y - a.y) * dy) / len, 0, 1);
    const ex = p.x - (a.x + dx * t);
    const ey = p.y - (a.y + dy * t);
    return ex * ex + ey * ey;
}

const Range = struct { first: u32, last: u32 };

pub fn simplify(points: []const Point, tolerance: f32, keep: []u8) usize {
    if (keep.len != points.len) return 0;
    if (points.len <= 2) {
        @memset(keep, 1);
        return points.len;
    }
    @memset(keep, 0);
    keep[0] = 1;
    keep[points.len - 1] = 1;
    var kept: usize = 2;
    const limit = tolerance * tolerance;
    var stack: [64]Range = undefined;
    var depth: usize = 1;
    stack[0] = .{ .first = 0, .last = @intCast(points.len - 1) };
    while (depth > 0) {
        depth -= 1;
        var range = stack[depth];
        while (range.last - range.first > 1) {
            var worst: f32 = limit;
            var at: u32 = 0;
            for (range.first + 1..range.last) |i| {
                const d = distanceSquared(points[i], points[range.first], points[range.last]);
                if (d > worst) {
                    worst = d;
                    at = @intCast(i);
                }
            }
            if (at == 0) break;
            keep[at] = 1;
            kept += 1;
            const left: Range = .{ .first = range.first, .last = at };
            const right: Range = .{ .first = at, .last = range.last };
            const left_longer = at - range.first > range.last - at;
            stack[depth] = if (left_longer) left else right;
            depth += 1;
            range = if (left_longer) right else left;
        }
    }
    return kept;
}

test "drops points on a straight line" {
    var points: [50]Point = undefined;
    for (&points, 0..) |*p, i| p.* = .{ .x = @floatFromInt(i), .y = 0 };
    var keep: [50]u8 = undefined;
    try std.testing.expectEqual(@as(usize, 2), simplify(&points, 0.1, &keep));
}

test "keeps corners" {
    const points = [_]Point{ .{ .x = 0, .y = 0 }, .{ .x = 5, .y = 0.01 }, .{ .x = 10, .y = 0 }, .{ .x = 10, .y = 5 }, .{ .x = 10, .y = 10 } };
    var keep: [5]u8 = undefined;
    try std.testing.expectEqual(@as(usize, 3), simplify(&points, 0.5, &keep));
    try std.testing.expectEqualSlices(u8, &.{ 1, 0, 1, 0, 1 }, &keep);
}

test "handles the deepest split order" {
    const gpa = std.testing.allocator;
    const n = 20000;
    const points = try gpa.alloc(Point, n);
    defer gpa.free(points);
    for (points, 0..) |*p, i| {
        const t: f32 = @floatFromInt(i);
        p.* = .{ .x = t, .y = @sin(t * 0.7) * t };
    }
    const keep = try gpa.alloc(u8, n);
    defer gpa.free(keep);
    const kept = simplify(points, 0.01, keep);
    var count: usize = 0;
    for (keep) |k| count += k;
    try std.testing.expectEqual(kept, count);
}
