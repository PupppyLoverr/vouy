//! Loops over whole columns of numbers, eight at a time.
//! The rules for calling this file are in docs/zig.md.

const std = @import("std");

/// A broken rule stops the process instead of unwinding into the caller.
pub const panic = std.debug.no_panic;

/// Goes up with every change to an exported function or type.
pub export fn aevora_abi_version() u32 {
    return 2;
}

const lanes = 8;
const Lane = @Vector(lanes, f64);
const Hits = @Vector(lanes, bool);

pub const Box = extern struct { x0: f64, y0: f64, x1: f64, y1: f64 };

pub const Columns = extern struct {
    x0: [*]const f64,
    y0: [*]const f64,
    x1: [*]const f64,
    y1: [*]const f64,
    len: usize,

    fn box(self: Columns, slot: usize) Box {
        return .{ .x0 = self.x0[slot], .y0 = self.y0[slot], .x1 = self.x1[slot], .y1 = self.y1[slot] };
    }
};

fn load(column: [*]const f64, start: usize) Lane {
    return column[start..][0..lanes].*;
}

fn all(value: f64) Lane {
    return @splat(value);
}

/// For every pattern of hits, the lanes that were hit, moved to the front.
const to_front: [256]@Vector(lanes, u8) = blk: {
    @setEvalBranchQuota(10_000);
    var table: [256][lanes]u8 = @splat(@splat(0));
    for (&table, 0..) |*row, hits| {
        var at: usize = 0;
        for (0..lanes) |lane| {
            if (hits >> lane & 1 == 0) continue;
            row[at] = lane;
            at += 1;
        }
    }
    var vectors: [256]@Vector(lanes, u8) = undefined;
    for (&vectors, table) |*vector, row| vector.* = row;
    break :blk vectors;
};

fn touchEight(c: Columns, i: usize, view: Box) Hits {
    return (load(c.x0, i) <= all(view.x1)) & (load(c.x1, i) >= all(view.x0)) &
        (load(c.y0, i) <= all(view.y1)) & (load(c.y1, i) >= all(view.y0));
}

fn touchOne(b: Box, view: Box) bool {
    return b.x0 <= view.x1 and b.x1 >= view.x0 and b.y0 <= view.y1 and b.y1 >= view.y0;
}

/// Writes the slots of the boxes that share at least an edge with `view`, and
/// returns how many. `out` has room for every slot.
///
/// Eight slots are written at the end of the list, which then moves past the
/// hits only. The list never gets ahead of the boxes, so eight always fit.
pub export fn aevora_touching(columns: *const Columns, view: *const Box, out: [*]u32) usize {
    const c = columns.*;
    var found: usize = 0;
    var i: usize = 0;
    while (c.len - i >= lanes) : (i += lanes) {
        const hits: u8 = @bitCast(touchEight(c, i, view.*));
        const first: @Vector(lanes, u32) = @splat(@truncate(i));
        out[found..][0..lanes].* = first + to_front[hits];
        found += @popCount(hits);
    }
    while (i < c.len) : (i += 1) {
        if (!touchOne(c.box(i), view.*)) continue;
        out[found] = @truncate(i);
        found += 1;
    }
    return found;
}

pub const no_slot = std.math.maxInt(u32);

/// The nearest line on one axis. Moving by `by` puts a line of the moving box
/// on the line at `at`, which belongs to the box in `slot`.
pub const Near = extern struct { by: f64 = 0, at: f64 = 0, slot: u32 = no_slot };

pub const Nearest = extern struct { x: Near = .{}, y: Near = .{} };

/// The search on one axis. `limit` shrinks to the best distance so far, and of
/// two lines at the same distance the first stays.
const Search = struct {
    ours: [3]f64,
    limit: f64,
    near: Near = .{},

    fn init(from: f64, to: f64, limit: f64) Search {
        return .{ .ours = .{ from, (from + to) / 2, to }, .limit = limit };
    }

    /// Which of eight boxes have a line that is closer than the limit.
    fn eight(self: Search, from: Lane, to: Lane) u8 {
        const limit = all(self.limit);
        const in_reach: u8 = @bitCast((from - all(self.ours[2]) < limit) & (all(self.ours[0]) - to < limit));
        if (in_reach == 0) return 0;
        var hits: Hits = @splat(false);
        for ([3]Lane{ from, (from + to) / all(2), to }) |theirs| {
            for (self.ours) |ours| hits |= @abs(theirs - all(ours)) < limit;
        }
        return @bitCast(hits);
    }

    fn one(self: *Search, from: f64, to: f64, slot: usize) void {
        for ([3]f64{ from, (from + to) / 2, to }) |theirs| {
            for (self.ours) |ours| {
                const by = theirs - ours;
                if (!(@abs(by) < self.limit)) continue;
                self.limit = @abs(by);
                self.near = .{ .by = by, .at = theirs, .slot = @truncate(slot) };
            }
        }
    }
};

fn nearest(c: Columns, moving: Box, limit: f64, skip: []const u32) Nearest {
    var x: Search = .init(moving.x0, moving.x1, limit);
    var y: Search = .init(moving.y0, moving.y1, limit);
    var skipped: usize = 0;
    var i: usize = 0;
    while (i < c.len) : (i += lanes) {
        var left: u8 = 0xff;
        if (c.len - i >= lanes) {
            left = x.eight(load(c.x0, i), load(c.x1, i)) | y.eight(load(c.y0, i), load(c.y1, i));
        } else {
            left >>= @intCast(lanes - (c.len - i));
        }
        while (left != 0) : (left &= left - 1) {
            const slot = i + @ctz(left);
            while (skipped < skip.len and skip[skipped] < slot) skipped += 1;
            if (skipped < skip.len and skip[skipped] == slot) continue;
            const b = c.box(slot);
            x.one(b.x0, b.x1, slot);
            y.one(b.y0, b.y1, slot);
        }
    }
    return .{ .x = x.near, .y = y.near };
}

/// Finds the nearest left, middle or right line and the nearest top, middle or
/// bottom line to those of `moving`, closer than `limit`. `skip` is sorted.
pub export fn aevora_snap(
    columns: *const Columns,
    moving: *const Box,
    limit: f64,
    skip: [*]const u32,
    skip_len: usize,
    out: *Nearest,
) void {
    out.* = nearest(columns.*, moving.*, limit, skip[0..skip_len]);
}

const Small = @Vector(lanes, f32);

pub const Points = extern struct { x: [*]const f32, y: [*]const f32, weight: [*]const f32, len: usize };

const Push = struct {
    x: Small = @splat(0),
    y: Small = @splat(0),

    fn add(self: *Push, at_x: f32, at_y: f32, x: Small, y: Small, weight: Small, soft: f32) void {
        const dx = @as(Small, @splat(at_x)) - x;
        const dy = @as(Small, @splat(at_y)) - y;
        const strength = weight / (dx * dx + dy * dy + @as(Small, @splat(soft)));
        self.x += dx * strength;
        self.y += dy * strength;
    }
};

/// For each place in `x` and `y`, adds up how hard all points push it away:
/// `weight * away / (distance * distance + soft)`. `soft` is above zero.
pub export fn aevora_push(
    from: *const Points,
    x: [*]const f32,
    y: [*]const f32,
    len: usize,
    soft: f32,
    out_x: [*]f32,
    out_y: [*]f32,
) void {
    const whole = from.len - from.len % lanes;
    var rest: [3][lanes]f32 = @splat(@splat(0));
    for (whole..from.len, 0..) |i, lane| {
        rest[0][lane] = from.x[i];
        rest[1][lane] = from.y[i];
        rest[2][lane] = from.weight[i];
    }
    for (x[0..len], y[0..len], out_x[0..len], out_y[0..len]) |at_x, at_y, *to_x, *to_y| {
        var push: Push = .{};
        var i: usize = 0;
        while (i < whole) : (i += lanes) {
            push.add(at_x, at_y, from.x[i..][0..lanes].*, from.y[i..][0..lanes].*, from.weight[i..][0..lanes].*, soft);
        }
        if (whole < from.len) push.add(at_x, at_y, rest[0], rest[1], rest[2], soft);
        to_x.* = @reduce(.Add, push.x);
        to_y.* = @reduce(.Add, push.y);
    }
}

const testing = std.testing;

/// Boxes ten wide and ten high in a row, twenty apart.
fn Row(comptime count: usize) type {
    return struct {
        x0: [count]f64 = undefined,
        y0: [count]f64 = @splat(0),
        x1: [count]f64 = undefined,
        y1: [count]f64 = @splat(10),

        fn init() @This() {
            var row: @This() = .{};
            for (&row.x0, &row.x1, 0..) |*x0, *x1, i| {
                x0.* = @floatFromInt(i * 20);
                x1.* = x0.* + 10;
            }
            return row;
        }

        fn columns(self: *const @This()) Columns {
            return .{ .x0 = &self.x0, .y0 = &self.y0, .x1 = &self.x1, .y1 = &self.y1, .len = count };
        }
    };
}

test "every pattern of hits comes out in order" {
    for (to_front, 0..) |row, hits| {
        var at: usize = 0;
        for (0..lanes) |lane| {
            if (hits >> @intCast(lane) & 1 == 0) continue;
            try testing.expectEqual(lane, @as([lanes]u8, row)[at]);
            at += 1;
        }
    }
}

test "any number of boxes gives ascending slots and writes no further" {
    inline for (.{ 0, 1, 3, 5, 7, 8, 9, 15, 16, 17, 31 }) |count| {
        const row: Row(count) = .init();
        const columns = row.columns();
        var out: [count + 1]u32 = @splat(no_slot);
        const everything: Box = .{ .x0 = -1, .y0 = -1, .x1 = 1e6, .y1 = 11 };
        try testing.expectEqual(count, aevora_touching(&columns, &everything, &out));
        for (out[0..count], 0..) |slot, i| try testing.expectEqual(i, slot);
        try testing.expectEqual(no_slot, out[count]);
    }
}

test "a shared edge touches" {
    const row: Row(11) = .init();
    const columns = row.columns();
    var out: [11]u32 = undefined;
    const view: Box = .{ .x0 = 30, .y0 = 10, .x1 = 160, .y1 = 20 };
    try testing.expectEqual(8, aevora_touching(&columns, &view, &out));
    try testing.expectEqualSlices(u32, &.{ 1, 2, 3, 4, 5, 6, 7, 8 }, out[0..8]);
}

test "the nearest line wins and skipped boxes do not count" {
    const row: Row(20) = .init();
    const columns = row.columns();
    const moving: Box = .{ .x0 = 203, .y0 = 14, .x1 = 213, .y1 = 24 };
    var near: Nearest = .{};
    aevora_snap(&columns, &moving, 4.5, &.{}, 0, &near);
    try testing.expectEqual(Near{ .by = 2, .at = 205, .slot = 10 }, near.x);
    try testing.expectEqual(Near{ .by = -4, .at = 10, .slot = 0 }, near.y);
    aevora_snap(&columns, &moving, 4.5, &.{ 0, 1, 10 }, 3, &near);
    try testing.expectEqual(Near{}, near.x);
    try testing.expectEqual(2, near.y.slot);
}

test "nothing in reach leaves the box alone" {
    const row: Row(9) = .init();
    const columns = row.columns();
    const moving: Box = .{ .x0 = 1000, .y0 = 1000, .x1 = 1010, .y1 = 1010 };
    var near: Nearest = undefined;
    for ([_]f64{ 5, 0, -1, std.math.nan(f64) }) |limit| {
        aevora_snap(&columns, &moving, limit, &.{}, 0, &near);
        try testing.expectEqual(Nearest{}, near);
    }
}

test "points push away and cancel out when they surround a place" {
    inline for (.{ 4, 8, 12 }) |count| {
        var x: [count]f32 = undefined;
        var y: [count]f32 = undefined;
        const weight: [count]f32 = @splat(1);
        for (0..count) |i| {
            const ring: f32 = @floatFromInt(i / 4 + 1);
            x[i] = ([4]f32{ 1, 0, -1, 0 })[i % 4] * ring;
            y[i] = ([4]f32{ 0, 1, 0, -1 })[i % 4] * ring;
        }
        const from: Points = .{ .x = &x, .y = &y, .weight = &weight, .len = count };
        var out_x: [2]f32 = undefined;
        var out_y: [2]f32 = undefined;
        aevora_push(&from, &.{ 0, 100 }, &.{ 0, 0 }, 2, 0.05, &out_x, &out_y);
        try testing.expectEqual(0, out_x[0]);
        try testing.expectEqual(0, out_y[0]);
        try testing.expectApproxEqRel(@as(f32, count) / 100, out_x[1], 0.01);
    }
}
