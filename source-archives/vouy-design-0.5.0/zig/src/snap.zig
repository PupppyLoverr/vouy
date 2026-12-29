const std = @import("std");
const Box = @import("rtree.zig").Box;

pub const Kind = enum(u32) { none = 0, align_line = 1, spacing = 2 };

pub const Hit = extern struct {
    delta: f32,
    line: f32,
    gap: f32,
    kind: u32,
    a: u32,
    b: u32,
};

pub const Result = extern struct {
    x: Hit,
    y: Hit,
};

const no_index = std.math.maxInt(u32);
const miss: Hit = .{ .delta = 0, .line = 0, .gap = 0, .kind = 0, .a = no_index, .b = no_index };

const Span = struct { lo: f32, hi: f32, cross_lo: f32, cross_hi: f32 };

fn spanOf(b: Box, comptime vertical: bool) Span {
    return if (vertical)
        .{ .lo = b.y0, .hi = b.y1, .cross_lo = b.x0, .cross_hi = b.x1 }
    else
        .{ .lo = b.x0, .hi = b.x1, .cross_lo = b.y0, .cross_hi = b.y1 };
}

fn alignAxis(edges: []const f32, others: []const Box, threshold: f32, comptime vertical: bool) Hit {
    var best = miss;
    var best_distance = threshold;
    for (others, 0..) |other, i| {
        const s = spanOf(other, vertical);
        const lines = [4]f32{ s.lo, (s.lo + s.hi) * 0.5, s.hi, s.lo };
        const targets: @Vector(4, f32) = lines;
        for (edges) |edge| {
            const deltas = targets - @as(@Vector(4, f32), @splat(edge));
            const distance = @reduce(.Min, @abs(deltas));
            if (distance > best_distance or (best.kind != 0 and distance == best_distance)) continue;
            for (lines[0..3]) |line| {
                if (@abs(line - edge) == distance) {
                    best = .{ .delta = line - edge, .line = line, .gap = 0, .kind = @backingInt(Kind.align_line), .a = @intCast(i), .b = no_index };
                    best_distance = distance;
                    break;
                }
            }
        }
    }
    return best;
}

fn spacingAxis(moving: Box, others: []const Box, threshold: f32, comptime vertical: bool) Hit {
    const m = spanOf(moving, vertical);
    var before: ?usize = null;
    var after: ?usize = null;
    for (others, 0..) |other, i| {
        const s = spanOf(other, vertical);
        if (s.cross_lo >= m.cross_hi or s.cross_hi <= m.cross_lo) continue;
        if (s.hi <= m.lo + threshold) {
            if (before == null or s.hi > spanOf(others[before.?], vertical).hi) before = i;
        } else if (s.lo >= m.hi - threshold) {
            if (after == null or s.lo < spanOf(others[after.?], vertical).lo) after = i;
        }
    }
    var best = miss;
    var best_distance = threshold;
    const size = m.hi - m.lo;
    if (before != null and after != null) {
        const left = spanOf(others[before.?], vertical).hi;
        const right = spanOf(others[after.?], vertical).lo;
        const gap = (right - left - size) * 0.5;
        const delta = left + gap - m.lo;
        if (gap >= 0 and @abs(delta) <= best_distance) {
            best = .{ .delta = delta, .line = left, .gap = gap, .kind = @backingInt(Kind.spacing), .a = @intCast(before.?), .b = @intCast(after.?) };
            best_distance = @abs(delta);
        }
    }
    if (before) |near| chain(m, others, near, vertical, true, &best, &best_distance);
    if (after) |near| chain(m, others, near, vertical, false, &best, &best_distance);
    return best;
}

fn chain(m: Span, others: []const Box, near: usize, comptime vertical: bool, leading: bool, best: *Hit, best_distance: *f32) void {
    const n = spanOf(others[near], vertical);
    var gap: f32 = std.math.inf(f32);
    var far: usize = near;
    for (others, 0..) |other, i| {
        if (i == near) continue;
        const s = spanOf(other, vertical);
        if (s.cross_lo >= m.cross_hi or s.cross_hi <= m.cross_lo) continue;
        const g = if (leading) n.lo - s.hi else s.lo - n.hi;
        if (g > 0 and g < gap) {
            gap = g;
            far = i;
        }
    }
    if (far == near) return;
    const delta = if (leading) n.hi + gap - m.lo else n.lo - gap - m.hi;
    if (@abs(delta) <= best_distance.*) {
        best.* = .{ .delta = delta, .line = if (leading) n.hi else n.lo, .gap = gap, .kind = @backingInt(Kind.spacing), .a = @intCast(near), .b = @intCast(far) };
        best_distance.* = @abs(delta);
    }
}

pub fn solve(moving: Box, x_edges: []const f32, y_edges: []const f32, others: []const Box, threshold: f32, spacing: bool) Result {
    var x = alignAxis(x_edges, others, threshold, false);
    var y = alignAxis(y_edges, others, threshold, true);
    if (spacing) {
        const sx = spacingAxis(moving, others, threshold, false);
        const sy = spacingAxis(moving, others, threshold, true);
        if (sx.kind != 0 and (x.kind == 0 or @abs(sx.delta) < @abs(x.delta))) x = sx;
        if (sy.kind != 0 and (y.kind == 0 or @abs(sy.delta) < @abs(y.delta))) y = sy;
    }
    return .{ .x = x, .y = y };
}

fn at(x: f32, y: f32, w: f32, h: f32) Box {
    return .{ .x0 = x, .y0 = y, .x1 = x + w, .y1 = y + h };
}

test "aligns the nearest edge" {
    const moving = at(102, 300, 50, 50);
    const r = solve(moving, &.{ 102, 127, 152 }, &.{ 300, 325, 350 }, &.{at(0, 0, 100, 100)}, 4, true);
    try std.testing.expectEqual(@as(f32, -2), r.x.delta);
    try std.testing.expectEqual(@as(f32, 100), r.x.line);
    try std.testing.expectEqual(@as(u32, 0), r.y.kind);
}

test "aligns centres" {
    const moving = at(23, 200, 50, 50);
    const r = solve(moving, &.{ 23, 48, 73 }, &.{ 200, 225, 250 }, &.{at(0, 0, 100, 100)}, 4, false);
    try std.testing.expectEqual(@as(f32, 2), r.x.delta);
}

test "ignores lines past the threshold" {
    const moving = at(300, 300, 50, 50);
    const r = solve(moving, &.{ 300, 325, 350 }, &.{ 300, 325, 350 }, &.{at(0, 0, 100, 100)}, 4, true);
    try std.testing.expectEqual(@as(u32, 0), r.x.kind);
    try std.testing.expectEqual(@as(f32, 0), r.x.delta);
}

test "centres between two neighbours" {
    const others = [_]Box{ at(0, 0, 40, 40), at(200, 0, 40, 40) };
    const moving = at(97, 5, 50, 33);
    const r = solve(moving, &.{}, &.{}, &others, 6, true);
    try std.testing.expectEqual(@backingInt(Kind.spacing), r.x.kind);
    try std.testing.expectEqual(@as(f32, -2), r.x.delta);
    try std.testing.expectEqual(@as(f32, 55), r.x.gap);
}

test "repeats the gap of a row" {
    const others = [_]Box{ at(0, 0, 40, 40), at(60, 0, 40, 40) };
    const moving = at(123, 0, 40, 40);
    const r = solve(moving, &.{}, &.{}, &others, 6, true);
    try std.testing.expectEqual(@as(f32, -3), r.x.delta);
    try std.testing.expectEqual(@as(f32, 20), r.x.gap);
    try std.testing.expectEqual(@as(u32, 1), r.x.a);
}
