//! Signed distance field of a shape, from its coverage mask.
//!
//! Every cell the outline runs through keeps a short straight piece of it
//! (normal and offset, both from the coverage). An exact Euclidean distance
//! transform finds the nearest of these cells, and the distance is then
//! measured to the piece itself, so edges between cell borders stay exact.

const std = @import("std");

/// `depth` is the smoothed distance to the outline in cells, positive inside,
/// `gx` and `gy` its slope (length 1 near the outline, 0 on ridges),
/// `edge` the distance without smoothing.
pub const Cell = extern struct { depth: f32, gx: f32, gy: f32, edge: f32 };

const none: f32 = -1;
const far: f32 = 1e6;

pub fn scratchLen(w: usize, h: usize) usize {
    return w * h * 2 + (w + 1) * 8;
}

/// Signed distance from a cell centre to the outline inside the cell, positive
/// when the centre is inside. `nx`, `ny` is the unit normal, `a` the coverage.
fn edgeOffset(nx: f32, ny: f32, a: f32) f32 {
    const gx = @max(@abs(nx), @abs(ny));
    const gy = @min(@abs(nx), @abs(ny));
    const a1 = 0.5 * gy / gx;
    if (a < a1) return @sqrt(2 * gx * gy * a) - 0.5 * (gx + gy);
    if (a < 1 - a1) return (a - 0.5) * gx;
    return 0.5 * (gx + gy) - @sqrt(2 * gx * gy * (1 - a));
}

fn isEdge(mask: []const u8, w: usize, i: usize) bool {
    const a = mask[i];
    if (a == 0) return false;
    if (a < 255) return true;
    return mask[i - 1] == 0 or mask[i + 1] == 0 or mask[i - w] == 0 or mask[i + w] == 0;
}

/// Writes the outline pieces into `cells` (depth = nx, gx = ny, gy = offset) and marks them in `row`.
fn findEdges(mask: []const u8, w: usize, h: usize, cells: []Cell, row: []f32) usize {
    @memset(row, none);
    var count: usize = 0;
    const Block = @Vector(16, u8);
    for (1..h - 1) |y| {
        var x: usize = 1;
        while (x < w - 1) {
            const i = y * w + x;
            if (x + 17 <= w) {
                const here: Block = mask[i..][0..16].*;
                const first: Block = @splat(mask[i]);
                const flat = @reduce(.And, here == first) and mask[i - 1] == mask[i] and mask[i + 16] == mask[i] and
                    @reduce(.And, @as(Block, mask[i - w ..][0..16].*) == first) and @reduce(.And, @as(Block, mask[i + w ..][0..16].*) == first);
                if (flat and (mask[i] == 0 or mask[i] == 255)) {
                    x += 16;
                    continue;
                }
            }
            if (isEdge(mask, w, i)) {
                const s = struct {
                    fn at(m: []const u8, k: usize) f32 {
                        return @floatFromInt(m[k]);
                    }
                }.at;
                const d = 1.4142135;
                const nw = s(mask, i - w - 1);
                const ne = s(mask, i - w + 1);
                const sw = s(mask, i + w - 1);
                const se = s(mask, i + w + 1);
                const gx = ne + se - nw - sw + d * (s(mask, i + 1) - s(mask, i - 1));
                const gy = sw + se - nw - ne + d * (s(mask, i + w) - s(mask, i - w));
                const len = @sqrt(gx * gx + gy * gy);
                const nx = if (len > 1e-3) gx / len else 1;
                const ny = if (len > 1e-3) gy / len else 0;
                cells[i] = .{ .depth = nx, .gx = ny, .gy = edgeOffset(nx, ny, s(mask, i) / 255), .edge = 0 };
                row[i] = @floatFromInt(y);
                count += 1;
            }
            x += 1;
        }
    }
    return count;
}

/// For every cell the row of the nearest marked cell in its column.
fn nearestInColumn(w: usize, h: usize, row: []f32) void {
    for (1..h) |y| {
        const above = row[(y - 1) * w ..][0..w];
        for (row[y * w ..][0..w], above) |*r, a| r.* = if (r.* < 0) a else r.*;
    }
    var y = h - 1;
    while (y > 0) {
        y -= 1;
        const fy: f32 = @floatFromInt(y);
        const below = row[(y + 1) * w ..][0..w];
        for (row[y * w ..][0..w], below) |*r, b| {
            const near = b >= 0 and (r.* < 0 or b - fy < fy - r.*);
            r.* = if (near) b else r.*;
        }
    }
}

/// Distance from the point `dx`, `dy` (relative to the centre of the cell) to its outline piece.
fn pieceDistance(c: Cell, dx: f32, dy: f32) f32 {
    const perp = dx * c.depth + dy * c.gx + c.gy;
    const along = @abs(dx * c.gx - dy * c.depth);
    const over = @max(along - 0.5 / @max(@abs(c.depth), @abs(c.gx)), 0);
    return perp * perp + over * over;
}

/// The nearest piece in the 3 x 3 cells around `at`, squared.
fn refine(cells: []const Cell, row: []const f32, w: usize, h: usize, x: usize, y: usize, sx: usize, sy: usize, close: bool) f32 {
    const fx: f32 = @as(f32, @floatFromInt(x)) - @as(f32, @floatFromInt(sx));
    const fy: f32 = @as(f32, @floatFromInt(y)) - @as(f32, @floatFromInt(sy));
    const own = cells[sy * w + sx];
    var best = pieceDistance(own, fx, fy);
    const flat = @abs(own.depth) < 0.3827;
    const steep = @abs(own.gx) < 0.3827;
    var oy: i32 = -1;
    while (oy <= 1) : (oy += 1) {
        var ox: i32 = -1;
        while (ox <= 1) : (ox += 1) {
            if (ox == 0 and oy == 0) continue;
            // Far away only the neighbours along the outline can be nearer.
            if (!close and ((flat and ox == 0) or (steep and oy == 0))) continue;
            const cx: usize = @intCast(@as(i32, @intCast(sx)) + ox);
            const cy: usize = @intCast(@as(i32, @intCast(sy)) + oy);
            if (cx >= w or cy >= h) continue;
            const i = cy * w + cx;
            if (row[i] != @as(f32, @floatFromInt(cy))) continue;
            best = @min(best, pieceDistance(cells[i], fx - @as(f32, @floatFromInt(ox)), fy - @as(f32, @floatFromInt(oy))));
        }
    }
    return best;
}

fn boxRow(line: []f32, tmp: []f32, r: usize) void {
    const n = line.len;
    @memcpy(tmp[0..n], line);
    const inv = 1 / @as(f32, @floatFromInt(2 * r + 1));
    var sum: f32 = tmp[0] * @as(f32, @floatFromInt(r + 1));
    for (1..r + 1) |i| sum += tmp[@min(i, n - 1)];
    for (0..n) |x| {
        line[x] = sum * inv;
        sum += tmp[@min(x + r + 1, n - 1)] - tmp[x -| r];
    }
}

fn boxColumns(src: []const f32, dst: []f32, sum: []f32, w: usize, h: usize, r: usize) void {
    const lead: f32 = @floatFromInt(r + 1);
    for (sum, src[0..w]) |*s, v| s.* = v * lead;
    for (1..r + 1) |i| {
        for (sum, src[@min(i, h - 1) * w ..][0..w]) |*s, v| s.* += v;
    }
    const inv = 1 / @as(f32, @floatFromInt(2 * r + 1));
    for (0..h) |y| {
        const add = src[@min(y + r + 1, h - 1) * w ..][0..w];
        const sub = src[(y -| r) * w ..][0..w];
        for (dst[y * w ..][0..w], sum, add, sub) |*o, *s, p, m| {
            o.* = s.* * inv;
            s.* += p - m;
        }
    }
}

/// Fills `out` and returns the largest distance inside the shape, at most `limit`.
/// Distances stop at `limit` cells. The mask needs an empty border. `smooth` is the
/// width of the smoothing as a share of the depth. Returns 0 when there is no outline.
pub fn build(mask: []const u8, w: usize, h: usize, limit: f32, smooth: f32, scratch: []f32, out: []Cell) f32 {
    if (w < 3 or h < 3 or mask.len != w * h or out.len != mask.len or scratch.len < scratchLen(w, h)) return 0;
    const row = scratch[0 .. w * h];
    const dist = scratch[w * h ..][0 .. w * h];
    const line = scratch[w * h * 2 ..];
    if (findEdges(mask, w, h, out, row) == 0) return 0;
    nearestInColumn(w, h, row);

    const sites = line[0 .. w + 1];
    const starts = line[w + 1 ..][0 .. w + 1];
    const heights = line[(w + 1) * 2 ..][0 .. w + 1];
    var deepest: f32 = 0;
    // The smoothing looks this far past the bevel.
    const reach = limit * (1 + 2 * smooth) + 2;
    for (0..h) |y| {
        const fy: f32 = @floatFromInt(y);
        const rows = row[y * w ..][0..w];
        // Lower envelope of the parabolas of all columns (Felzenszwalb and Huttenlocher).
        var k: usize = 0;
        for (0..w) |x| {
            if (rows[x] < 0) continue;
            const g = fy - rows[x];
            const fx: f32 = @floatFromInt(x);
            const height = g * g + fx * fx;
            var start: f32 = -far;
            while (k > 0) {
                start = (height - heights[k - 1]) / (2 * (fx - sites[k - 1]));
                if (start > starts[k - 1]) break;
                k -= 1;
                start = -far;
            }
            sites[k] = fx;
            starts[k] = start;
            heights[k] = height;
            k += 1;
        }
        var j: usize = 0;
        for (0..w) |x| {
            const fx: f32 = @floatFromInt(x);
            while (j + 1 < k and starts[j + 1] < fx) j += 1;
            const sx: usize = @trunc(sites[j]);
            const g = fy - rows[sx];
            const dx = fx - sites[j];
            const inside = mask[y * w + x] > 127;
            var d = @sqrt(dx * dx + g * g);
            if (d > reach + 1) {
                d = reach;
            } else {
                d = @min(@sqrt(refine(out, row, w, h, x, y, sx, @trunc(rows[sx]), d < 4)), reach);
            }
            if (inside) deepest = @max(deepest, d);
            dist[y * w + x] = if (inside) d else -d;
        }
    }

    const depth = @min(deepest, limit);
    const sigma = smooth * depth;
    const radius: usize = @max(1, @as(usize, @trunc(@min((@sqrt(4 * sigma * sigma + 1) - 1) / 2 + 0.5, 256))));
    for (out, dist) |*o, d| o.edge = d;
    const tmp = line[0..w];
    const sum = line[w..][0..w];
    for (0..h) |y| {
        const l = dist[y * w ..][0..w];
        for (0..3) |_| boxRow(l, tmp, radius);
    }
    boxColumns(dist, row, sum, w, h, radius);
    boxColumns(row, dist, sum, w, h, radius);
    boxColumns(dist, row, sum, w, h, radius);

    const blend = 1 / @max(2 * sigma, 1);
    for (0..h) |y| {
        const up = row[(y -| 1) * w ..][0..w];
        const here = row[y * w ..][0..w];
        const down = row[@min(y + 1, h - 1) * w ..][0..w];
        for (out[y * w ..][0..w], 0..) |*o, x| {
            const t = std.math.clamp(o.edge * blend, 0, 1);
            o.depth = o.edge + (here[x] - o.edge) * t * t * (3 - 2 * t);
            o.gx = (here[@min(x + 1, w - 1)] - here[x -| 1]) * 0.5;
            o.gy = (down[x] - up[x]) * 0.5;
        }
    }
    return depth;
}

fn testDisc(comptime n: usize, r: f32, mask: *[n * n]u8) void {
    for (0..n) |y| for (0..n) |x| {
        var hit: u32 = 0;
        for (0..16) |j| for (0..16) |i| {
            const px = @as(f32, @floatFromInt(x)) + (@as(f32, @floatFromInt(i)) + 0.5) / 16 - n / 2;
            const py = @as(f32, @floatFromInt(y)) + (@as(f32, @floatFromInt(j)) + 0.5) / 16 - n / 2;
            if (px * px + py * py < r * r) hit += 1;
        };
        mask[y * n + x] = @intCast((hit * 255 + 128) / 256);
    };
}

test "a disc has the distances of a disc" {
    const n = 64;
    var mask: [n * n]u8 = undefined;
    testDisc(n, 23.3, &mask);
    var out: [n * n]Cell = undefined;
    var scratch: [scratchLen(n, n)]f32 = undefined;
    const depth = build(&mask, n, n, 40, 0.1, &scratch, &out);
    try std.testing.expectApproxEqAbs(@as(f32, 23), depth, 0.8);
    for (0..n) |y| for (0..n) |x| {
        const px = @as(f32, @floatFromInt(x)) + 0.5 - n / 2;
        const py = @as(f32, @floatFromInt(y)) + 0.5 - n / 2;
        try std.testing.expectApproxEqAbs(23.3 - @sqrt(px * px + py * py), out[y * n + x].edge, 0.2);
    };
}

test "edges between cells are exact" {
    const n = 32;
    for (0..5) |step| {
        const part: u8 = @intCast(step * 60);
        var mask: [n * n]u8 = @splat(0);
        for (4..28) |y| {
            mask[y * n + 5] = part;
            for (6..28) |x| mask[y * n + x] = 255;
        }
        var out: [n * n]Cell = undefined;
        var scratch: [scratchLen(n, n)]f32 = undefined;
        _ = build(&mask, n, n, 20, 0.1, &scratch, &out);
        const left = 6 - @as(f32, @floatFromInt(part)) / 255;
        for (6..14) |x| try std.testing.expectApproxEqAbs(@as(f32, @floatFromInt(x)) + 0.5 - left, out[16 * n + x].edge, 0.01);
        try std.testing.expectApproxEqAbs(@as(f32, 1), out[16 * n + 7].gx, 0.02);
    }
}

test "empty and tiny masks are fine" {
    var mask: [25]u8 = @splat(0);
    var out: [25]Cell = undefined;
    var scratch: [scratchLen(5, 5)]f32 = undefined;
    try std.testing.expectEqual(@as(f32, 0), build(&mask, 5, 5, 10, 0.2, &scratch, &out));
    try std.testing.expectEqual(@as(f32, 0), build(mask[0..4], 2, 2, 10, 0.2, &scratch, out[0..4]));
    mask[12] = 200;
    try std.testing.expect(build(&mask, 5, 5, 10, 0.2, &scratch, &out) > 0);
}
