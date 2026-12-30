const std = @import("std");

pub const fanout: usize = 16;

pub const Box = extern struct {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,

    pub fn intersects(a: Box, b: Box) bool {
        return a.x0 <= b.x1 and b.x0 <= a.x1 and a.y0 <= b.y1 and b.y0 <= a.y1;
    }

    fn cover(a: Box, b: Box) Box {
        return .{
            .x0 = @min(a.x0, b.x0),
            .y0 = @min(a.y0, b.y0),
            .x1 = @max(a.x1, b.x1),
            .y1 = @max(a.y1, b.y1),
        };
    }

    fn finite(a: Box) bool {
        return std.math.isFinite(a.x0) and std.math.isFinite(a.y0) and std.math.isFinite(a.x1) and std.math.isFinite(a.y1);
    }
};

pub const Entry = extern struct {
    box: Box,
    id: u32,
};

pub fn entryCount(leaves: usize) usize {
    if (leaves == 0) return 0;
    var total = leaves;
    var level = leaves;
    while (level > 1) {
        level = (level + fanout - 1) / fanout;
        total += level;
    }
    return total;
}

fn spread(value: u16) u32 {
    var v: u32 = value;
    v = (v | (v << 8)) & 0x00ff00ff;
    v = (v | (v << 4)) & 0x0f0f0f0f;
    v = (v | (v << 2)) & 0x33333333;
    v = (v | (v << 1)) & 0x55555555;
    return v;
}

fn curveKey(box: Box, all: Box) u32 {
    const w = @max(all.x1 - all.x0, 1e-6);
    const h = @max(all.y1 - all.y0, 1e-6);
    const cx = std.math.clamp(((box.x0 + box.x1) * 0.5 - all.x0) / w, 0, 1);
    const cy = std.math.clamp(((box.y0 + box.y1) * 0.5 - all.y0) / h, 0, 1);
    const qx: u16 = @intFromFloat(cx * 65535);
    const qy: u16 = @intFromFloat(cy * 65535);
    return spread(qx) | (spread(qy) << 1);
}

const SortContext = struct {
    all: Box,

    fn lessThan(ctx: SortContext, a: Entry, b: Entry) bool {
        const ka = curveKey(a.box, ctx.all);
        const kb = curveKey(b.box, ctx.all);
        return if (ka == kb) a.id < b.id else ka < kb;
    }
};

pub fn build(boxes: []const Box, out: []Entry) bool {
    if (boxes.len == 0) return out.len == 0;
    if (out.len != entryCount(boxes.len)) return false;
    var all = boxes[0];
    for (boxes) |b| {
        if (!b.finite()) return false;
        all = all.cover(b);
    }
    for (boxes, 0..) |b, i| out[i] = .{ .box = b, .id = @intCast(i) };
    std.mem.sortUnstable(Entry, out[0..boxes.len], SortContext{ .all = all }, SortContext.lessThan);

    var start: usize = 0;
    var len = boxes.len;
    while (len > 1) {
        const parents = start + len;
        const parent_len = (len + fanout - 1) / fanout;
        for (0..parent_len) |p| {
            const first = start + p * fanout;
            const last = @min(first + fanout, start + len);
            var box = out[first].box;
            for (out[first + 1 .. last]) |child| box = box.cover(child.box);
            out[parents + p] = .{ .box = box, .id = @intCast(first) };
        }
        start = parents;
        len = parent_len;
    }
    return true;
}

pub fn query(entries: []const Entry, leaves: usize, area: Box, out: []u32) usize {
    if (leaves == 0 or entries.len != entryCount(leaves)) return 0;
    var found: usize = 0;
    var stack: [fanout * 9]u32 = undefined;
    var depth: usize = 0;
    const root = entries.len - 1;
    if (!entries[root].box.intersects(area)) return 0;
    stack[depth] = @intCast(root);
    depth += 1;
    while (depth > 0) {
        depth -= 1;
        const at = stack[depth];
        const entry = entries[at];
        if (at < leaves) {
            if (found < out.len) out[found] = entry.id;
            found += 1;
            continue;
        }
        const first: usize = entry.id;
        const level_end = levelEnd(leaves, first);
        const last = @min(first + fanout, level_end);
        for (first..last) |child| {
            if (entries[child].box.intersects(area)) {
                stack[depth] = @intCast(child);
                depth += 1;
            }
        }
    }
    return found;
}

fn levelEnd(leaves: usize, at: usize) usize {
    var end = leaves;
    var level = leaves;
    while (at >= end) {
        level = (level + fanout - 1) / fanout;
        end += level;
    }
    return end;
}

fn bruteForce(boxes: []const Box, area: Box, hits: []bool) usize {
    var n: usize = 0;
    for (boxes, 0..) |b, i| {
        hits[i] = b.intersects(area);
        if (hits[i]) n += 1;
    }
    return n;
}

test "matches a full scan for many sizes" {
    const gpa = std.testing.allocator;
    var prng = std.Random.DefaultPrng.init(7);
    const random = prng.random();
    for ([_]usize{ 1, 2, 15, 16, 17, 255, 256, 257, 4097 }) |n| {
        const boxes = try gpa.alloc(Box, n);
        defer gpa.free(boxes);
        for (boxes) |*b| {
            const x = random.float(f32) * 4000 - 2000;
            const y = random.float(f32) * 4000 - 2000;
            b.* = .{ .x0 = x, .y0 = y, .x1 = x + random.float(f32) * 120, .y1 = y + random.float(f32) * 120 };
        }
        const entries = try gpa.alloc(Entry, entryCount(n));
        defer gpa.free(entries);
        try std.testing.expect(build(boxes, entries));
        const ids = try gpa.alloc(u32, n);
        defer gpa.free(ids);
        const hits = try gpa.alloc(bool, n);
        defer gpa.free(hits);
        for (0..40) |_| {
            const x = random.float(f32) * 4000 - 2000;
            const y = random.float(f32) * 4000 - 2000;
            const area: Box = .{ .x0 = x, .y0 = y, .x1 = x + 500, .y1 = y + 300 };
            const want = bruteForce(boxes, area, hits);
            const got = query(entries, n, area, ids);
            try std.testing.expectEqual(want, got);
            for (ids[0..got]) |id| try std.testing.expect(hits[id]);
        }
    }
}

test "rejects bad input" {
    var out: [1]Entry = undefined;
    try std.testing.expect(!build(&.{.{ .x0 = std.math.nan(f32), .y0 = 0, .x1 = 1, .y1 = 1 }}, &out));
    try std.testing.expect(!build(&.{ .{ .x0 = 0, .y0 = 0, .x1 = 1, .y1 = 1 }, .{ .x0 = 0, .y0 = 0, .x1 = 1, .y1 = 1 } }, &out));
    var ids: [1]u32 = undefined;
    try std.testing.expectEqual(@as(usize, 0), query(&.{}, 0, .{ .x0 = 0, .y0 = 0, .x1 = 1, .y1 = 1 }, &ids));
}

test "reports the full count when the buffer is small" {
    var boxes: [40]Box = undefined;
    for (&boxes) |*b| b.* = .{ .x0 = 0, .y0 = 0, .x1 = 1, .y1 = 1 };
    var entries: [entryCount(40)]Entry = undefined;
    try std.testing.expect(build(&boxes, &entries));
    var ids: [3]u32 = undefined;
    try std.testing.expectEqual(@as(usize, 40), query(&entries, 40, boxes[0], &ids));
}
