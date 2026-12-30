//! Draws the backdrop as it looks through a glass bevel, with its light.

const std = @import("std");
const Cell = @import("field.zig").Cell;

const Vec = @Vector(4, f32);

pub const lut_steps = 256;

/// Lengths are in cells of the field unless they say device pixels.
pub const Params = extern struct {
    /// Device pixel to field: x' = f0 x + f1 y + f2, y' = f3 x + f4 y + f5.
    field: [6]f32,
    /// Offset in the field to device pixels, 2 x 2, rows first.
    spread: [4]f32,
    /// Slope of the field to a direction in device space.
    normal: [4]f32,
    depth: f32,
    /// Width of the bright line at the outline.
    rim: f32,
    /// Size of a device pixel.
    pixel: f32,
    light: [2]f32,
    intensity: f32,
    splay: f32,
    /// Position of the first output pixel in the near backdrop, in device pixels.
    near: [2]f32,
    /// Shifts above this many device pixels read the far backdrop. Negative: always.
    near_limit: f32,
    /// Position of the first output pixel in the far backdrop, in its pixels, and its scale.
    far: [2]f32,
    far_scale: f32,
    /// Blur of the backdrop in device pixels.
    blur: f32,
    /// 0 when all channels bend alike.
    split: u32,
    /// Colour of the glass, 0..255, and its strength.
    tint: [4]f32 = .{ 0, 0, 0, 0 },
    /// Above 0 the backdrop is lightened, below 0 darkened, by this share.
    adapt: f32 = 0,
};

pub const Image = struct {
    data: []const u8,
    w: usize,
    h: usize,

    fn at(self: Image, x: usize, y: usize) Vec {
        const c: @Vector(4, u8) = self.data[(y * self.w + x) * 4 ..][0..4].*;
        return @floatFromInt(c);
    }

    fn sample(self: Image, x: f32, y: f32) Vec {
        const mx: f32 = @floatFromInt(self.w - 1);
        const my: f32 = @floatFromInt(self.h - 1);
        const fx = std.math.clamp(x - 0.5, 0, mx);
        const fy = std.math.clamp(y - 0.5, 0, my);
        const x0: usize = @trunc(fx);
        const y0: usize = @trunc(fy);
        const x1 = @min(x0 + 1, self.w - 1);
        const y1 = @min(y0 + 1, self.h - 1);
        const tx: Vec = @splat(fx - @as(f32, @floatFromInt(x0)));
        const ty: Vec = @splat(fy - @as(f32, @floatFromInt(y0)));
        const a = self.at(x0, y0);
        const c = self.at(x0, y1);
        const top = a + (self.at(x1, y0) - a) * tx;
        const bottom = c + (self.at(x1, y1) - c) * tx;
        return top + (bottom - top) * ty;
    }
};

fn sampleField(cells: []const Cell, w: usize, h: usize, x: f32, y: f32) Vec {
    const fx = std.math.clamp(x - 0.5, 0, @as(f32, @floatFromInt(w - 1)));
    const fy = std.math.clamp(y - 0.5, 0, @as(f32, @floatFromInt(h - 1)));
    const x0: usize = @trunc(fx);
    const y0: usize = @trunc(fy);
    const x1 = @min(x0 + 1, w - 1);
    const y1 = @min(y0 + 1, h - 1);
    const tx: Vec = @splat(fx - @as(f32, @floatFromInt(x0)));
    const ty: Vec = @splat(fy - @as(f32, @floatFromInt(y0)));
    const get = struct {
        fn get(c: Cell) Vec {
            return .{ c.depth, c.gx, c.gy, c.edge };
        }
    }.get;
    const a = get(cells[y0 * w + x0]);
    const c = get(cells[y1 * w + x0]);
    const top = a + (get(cells[y0 * w + x1]) - a) * tx;
    const bottom = c + (get(cells[y1 * w + x1]) - c) * tx;
    return top + (bottom - top) * ty;
}

/// How far each channel moves at `t` of the bevel, as a share of the depth.
fn bend(lut: []const [4]f32, t: f32) Vec {
    const u = @sqrt(std.math.clamp(t, 0, 1)) * lut_steps;
    const i: usize = @min(@as(usize, @trunc(u)), lut_steps - 1);
    const f: Vec = @splat(u - @as(f32, @floatFromInt(i)));
    const a: Vec = lut[i];
    const b: Vec = lut[i + 1];
    return a + (b - a) * f;
}

/// `out` gets premultiplied pixels, already multiplied with the coverage.
pub fn draw(p: *const Params, lut: []const [4]f32, cover: []const u8, w: usize, h: usize, cells: []const Cell, fw: usize, fh: usize, near: Image, far: ?Image, out: []u8) void {
    const cell_len = @max(@sqrt(p.spread[0] * p.spread[0] + p.spread[2] * p.spread[2]), 1e-6);
    const glow_end = p.depth * (0.6 + 1.9 * p.splay);
    const glow_gain = p.intensity * (0.2 + 0.32 * p.splay);
    // A line thinner than a pixel keeps its light but not its width.
    const rim_end = 2.2 * @max(p.rim, 0.9 * p.pixel);
    const rim_gain = p.intensity * @min(p.rim / (0.9 * p.pixel), 1);
    const shade_end = p.depth * 0.9;
    const lit_end = if (p.intensity > 0) @max(@max(glow_end, rim_end), shade_end) else 0;

    for (0..h) |y| {
        for (0..w) |x| {
            const i = y * w + x;
            const px = out[i * 4 ..][0..4];
            if (cover[i] == 0) {
                px.* = .{ 0, 0, 0, 0 };
                continue;
            }
            const dx = @as(f32, @floatFromInt(x)) + 0.5;
            const dy = @as(f32, @floatFromInt(y)) + 0.5;
            const f = sampleField(cells, fw, fh, p.field[0] * dx + p.field[1] * dy + p.field[2], p.field[3] * dx + p.field[4] * dy + p.field[5]);
            const d = @max(f[0], 0);
            var gx = f[1];
            var gy = f[2];
            const steep = @sqrt(gx * gx + gy * gy);
            if (steep > 1) {
                gx /= steep;
                gy /= steep;
            }

            var color: Vec = undefined;
            // Radius of the outline's turn here, in cells: huge along straight sides.
            var turn: f32 = 1e9;
            if (d >= p.depth) {
                color = backdrop(p, near, far, dx, dy, 0, 0);
            } else {
                const t = d / p.depth;
                const here = bend(lut, t);
                // Where the picture is squeezed one sample would skip pixels of it.
                const next = bend(lut, t + 0.5 * p.pixel / p.depth);
                const before = bend(lut, t - 0.5 * p.pixel / p.depth);
                const squeeze = @abs(1 + (next[1] - before[1]) * p.depth / p.pixel) / @max(p.blur, 1);
                const fringe = if (p.split != 0) @abs(here[2] - here[0]) * p.depth * cell_len / @max(p.blur, 1) else 0;
                const taps: usize = @trunc(std.math.clamp(@ceil(@max(squeeze, fringe * 0.4)), 1, 8));
                if (steep > 1e-3) turn = radius(cells, fw, fh, p.field[0] * dx + p.field[1] * dy + p.field[2], p.field[3] * dx + p.field[4] * dy + p.field[5], gx, gy);
                // No ray reaches past the centre of a corner, where the picture would cross itself.
                const scale = p.depth * turn / (turn + @max(here[1] * p.depth, 0));
                // Tight corners part the colours less.
                const parting = turn / (turn + 2 * p.depth);
                const ux = (p.spread[0] * gx + p.spread[1] * gy) * scale;
                const uy = (p.spread[2] * gx + p.spread[3] * gy) * scale;
                const ulen = @max(@sqrt(ux * ux + uy * uy), 1e-6);
                color = @splat(0);
                for (0..taps) |j| {
                    const s = (@as(f32, @floatFromInt(j)) + 0.5) / @as(f32, @floatFromInt(taps)) - 0.5;
                    const b = if (taps == 1) here else bend(lut, t + s * p.pixel / p.depth);
                    const ox = dx + s * ux / ulen;
                    const oy = dy + s * uy / ulen;
                    if (p.split == 0) {
                        color += backdrop(p, near, far, ox, oy, ux * b[1], uy * b[1]);
                    } else {
                        // The taps also walk through the colours, so fringes are soft.
                        const k = (s + 0.5) * 0.6;
                        const red = b[1] + (b[0] - b[1]) * (1 - k) * parting;
                        const blue = b[1] + (b[2] - b[1]) * (1 - k) * parting;
                        const green = b[1] + (b[2] - b[0]) * s * 0.4 * parting;
                        const cr = backdrop(p, near, far, ox, oy, ux * red, uy * red);
                        const cg = backdrop(p, near, far, ox, oy, ux * green, uy * green);
                        const cb = backdrop(p, near, far, ox, oy, ux * blue, uy * blue);
                        color += Vec{ cr[0], cg[1], cb[2], cg[3] };
                    }
                }
                color /= @splat(@floatFromInt(taps));
            }

            if (p.adapt != 0 or p.tint[3] > 0) color = tone(p, color);
            const edge = @max(f[3], 0);
            if (@min(edge, d) < lit_end) color = light(p, color, edge, d, gx, gy, @min(steep, 1), glow_end, glow_gain, rim_end, rim_gain, shade_end);
            const c: Vec = @splat(@as(f32, @floatFromInt(cover[i])) / 255);
            const v = std.math.clamp(color * c + @as(Vec, @splat(0.5)), @as(Vec, @splat(0)), @as(Vec, @splat(255)));
            const a: u8 = @trunc(v[3]);
            px.* = .{ @min(@as(u8, @trunc(v[0])), a), @min(@as(u8, @trunc(v[1])), a), @min(@as(u8, @trunc(v[2])), a), a };
        }
    }
}

/// Radius of the bend of the line of equal depth through a point, from how the slope turns along
/// it. Only corners that turn inwards count.
fn radius(cells: []const Cell, w: usize, h: usize, x: f32, y: f32, gx: f32, gy: f32) f32 {
    const len = @sqrt(gx * gx + gy * gy);
    const tx = -gy / len;
    const ty = gx / len;
    const step: f32 = 2;
    const a = sampleField(cells, w, h, x - tx * step, y - ty * step);
    const b = sampleField(cells, w, h, x + tx * step, y + ty * step);
    const al = @max(@sqrt(a[1] * a[1] + a[2] * a[2]), 1e-6);
    const bl = @max(@sqrt(b[1] * b[1] + b[2] * b[2]), 1e-6);
    const closing = -((b[1] / bl - a[1] / al) * tx + (b[2] / bl - a[2] / al) * ty);
    return if (closing > 1e-6) 2 * step / closing else 1e9;
}

/// The backdrop at an output position, moved by `sx`, `sy` device pixels.
fn backdrop(p: *const Params, near: Image, far: ?Image, x: f32, y: f32, sx: f32, sy: f32) Vec {
    const img = far orelse return near.sample(x + sx + p.near[0], y + sy + p.near[1]);
    const shift = @sqrt(sx * sx + sy * sy);
    const mix = if (p.near_limit <= 0) 1 else std.math.clamp((shift / p.near_limit - 0.6) * 2.5, 0, 1);
    if (mix <= 0) return near.sample(x + sx + p.near[0], y + sy + p.near[1]);
    const b = img.sample((x + sx) * p.far_scale + p.far[0], (y + sy) * p.far_scale + p.far[1]);
    if (mix >= 1) return b;
    const a = near.sample(x + sx + p.near[0], y + sy + p.near[1]);
    return a + (b - a) * @as(Vec, @splat(mix));
}

/// Keeps what is behind away from the text on the glass, more the closer it is to it, then lays
/// the tint over it.
fn tone(p: *const Params, color: Vec) Vec {
    var out = color;
    const alpha = color[3];
    const luma = std.math.clamp((0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]) / @max(alpha, 1), 0, 1);
    const by = 0.62 * @abs(p.adapt);
    if (p.adapt > 0) {
        const k: Vec = @splat(by * (0.4 + 0.6 * (1 - luma)));
        out += (@as(Vec, @splat(alpha)) - color) * k;
    } else {
        out *= @as(Vec, @splat(1 - by * (0.4 + 0.6 * luma)));
    }
    out[3] = alpha;
    const t: Vec = @splat(p.tint[3]);
    return out + (Vec{ p.tint[0], p.tint[1], p.tint[2], 255 } - out) * t;
}

fn light(p: *const Params, color: Vec, edge: f32, d: f32, gx: f32, gy: f32, steep: f32, glow_end: f32, glow_gain: f32, rim_end: f32, rim_gain: f32, shade_end: f32) Vec {
    const nx = p.normal[0] * gx + p.normal[1] * gy;
    const ny = p.normal[2] * gx + p.normal[3] * gy;
    const len = @max(@sqrt(nx * nx + ny * ny), 1e-6);
    // The slope points inwards, the light meets the side that looks at it.
    const facing = -(nx * p.light[0] + ny * p.light[1]) / len;
    const front = @max(facing, 0);
    const back = @max(-facing, 0);
    const soft = steep * steep;

    var shade: f32 = 0;
    if (d < shade_end) {
        const t = 1 - d / shade_end;
        shade = p.intensity * t * t * (0.07 + 0.16 * back * soft);
    }
    var lit: f32 = 0;
    if (edge < rim_end) {
        const t = 1 - (edge / rim_end) * (edge / rim_end);
        const side = 0.12 + 0.98 * front * @sqrt(@sqrt(front)) + 0.6 * back * @sqrt(back);
        lit = @min(rim_gain * t * t * side, 1);
        // A line that stays visible where the backdrop is as bright as the light.
        shade += rim_gain * t * (0.1 + 0.12 * back) * (1 - side * 0.5);
    }
    if (d < glow_end) {
        const t = 1 - d / glow_end;
        lit += (1 - lit) * glow_gain * t * t * (0.12 + 0.88 * front * soft + 0.2 * back * soft);
    }
    const inner = (d / p.depth - 0.34) / 0.32;
    if (@abs(inner) < 1) {
        const band = (1 - inner * inner) * (1 - inner * inner);
        lit += (1 - lit) * p.intensity * band * soft * (0.16 * front * front + 0.12 * back * back + 0.015);
    }
    const dark: Vec = .{ 1 - shade, 1 - shade, 1 - shade, 1 };
    const keep: Vec = @splat(1 - @min(lit, 1));
    const white: Vec = @splat(255 * @min(lit, 1));
    return color * dark * keep + white;
}

fn plain(depth: f32) Params {
    return .{
        .field = .{ 1, 0, 0, 0, 1, 0 },
        .spread = .{ 1, 0, 0, 1 },
        .normal = .{ 1, 0, 0, 1 },
        .depth = depth,
        .rim = 1,
        .pixel = 1,
        .light = .{ -1, 0 },
        .intensity = 0,
        .splay = 0,
        .near = .{ 0, 0 },
        .near_limit = 1e6,
        .far = .{ 0, 0 },
        .far_scale = 1,
        .blur = 0,
        .split = 0,
    };
}

test "adapt keeps the backdrop on the side of its text and tint colours it" {
    var p = plain(6);
    p.adapt = 1;
    const black: Vec = .{ 0, 0, 0, 255 };
    const white: Vec = .{ 255, 255, 255, 255 };
    try std.testing.expect(tone(&p, black)[0] > 150 and tone(&p, white)[0] == 255);
    p.adapt = -1;
    try std.testing.expect(tone(&p, white)[0] < 100 and tone(&p, black)[0] == 0);
    p.adapt = 0;
    p.tint = .{ 255, 0, 0, 0.5 };
    try std.testing.expectEqual(Vec{ 127.5, 0, 0, 255 }, tone(&p, black));
}

test "the flat middle shows the backdrop as it is and the rim is lit" {
    const n = 16;
    var cells: [n * n]Cell = undefined;
    var picture: [n * n * 4]u8 = undefined;
    for (0..n * n) |i| {
        const x: f32 = @floatFromInt(i % n);
        cells[i] = .{ .depth = x + 0.5, .gx = 1, .gy = 0, .edge = x + 0.5 };
        picture[i * 4 ..][0..4].* = .{ @intCast(i % 200), 40, 90, 255 };
    }
    const cover: [n * n]u8 = @splat(255);
    var lut: [lut_steps + 1][4]f32 = undefined;
    for (&lut, 0..) |*v, i| v.* = @splat(1 - @as(f32, @floatFromInt(i)) / lut_steps);
    var out: [n * n * 4]u8 = undefined;
    const img: Image = .{ .data = &picture, .w = n, .h = n };
    var p = plain(6);
    draw(&p, &lut, &cover, n, n, &cells, n, n, img, null, &out);
    for (0..n * n) |i| {
        if (i % n >= 6) try std.testing.expectEqualSlices(u8, picture[i * 4 ..][0..4], out[i * 4 ..][0..4]);
    }
    try std.testing.expect(out[0] > 2);
    p.intensity = 1;
    draw(&p, &lut, &cover, n, n, &cells, n, n, img, null, &out);
    try std.testing.expect(out[1] > 150);
    try std.testing.expectEqualSlices(u8, picture[15 * 4 ..][0..4], out[15 * 4 ..][0..4]);
}
