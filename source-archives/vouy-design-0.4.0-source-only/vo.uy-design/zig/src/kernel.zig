const std = @import("std");
const rtree = @import("rtree.zig");
const snap = @import("snap.zig");
const stroke = @import("stroke.zig");
const pixels = @import("pixels.zig");
const field = @import("field.zig");
const lens = @import("lens.zig");

pub const abi_version: u32 = 2;

export fn vdk_abi_version() u32 {
    return abi_version;
}

export fn vdk_index_len(leaves: usize) usize {
    return rtree.entryCount(leaves);
}

export fn vdk_index_build(boxes: [*]const rtree.Box, count: usize, out: [*]rtree.Entry, out_len: usize) bool {
    return rtree.build(boxes[0..count], out[0..out_len]);
}

export fn vdk_index_query(entries: [*]const rtree.Entry, len: usize, leaves: usize, area: *const rtree.Box, out: [*]u32, out_len: usize) usize {
    return rtree.query(entries[0..len], leaves, area.*, out[0..out_len]);
}

export fn vdk_snap(moving: *const rtree.Box, x_edges: [*]const f32, x_len: usize, y_edges: [*]const f32, y_len: usize, others: [*]const rtree.Box, count: usize, threshold: f32, spacing: bool, out: *snap.Result) void {
    out.* = snap.solve(moving.*, x_edges[0..x_len], y_edges[0..y_len], others[0..count], threshold, spacing);
}

export fn vdk_simplify(points: [*]const stroke.Point, count: usize, tolerance: f32, keep: [*]u8) usize {
    return stroke.simplify(points[0..count], tolerance, keep[0..count]);
}

export fn vdk_swap_red_blue(data: [*]u8, len: usize) void {
    pixels.swapRedBlue(data[0..len]);
}

export fn vdk_field_scratch(w: usize, h: usize) usize {
    return field.scratchLen(w, h);
}

export fn vdk_field_build(mask: [*]const u8, w: usize, h: usize, limit: f32, smooth: f32, scratch: [*]f32, scratch_len: usize, out: [*]field.Cell) f32 {
    return field.build(mask[0 .. w * h], w, h, limit, smooth, scratch[0..scratch_len], out[0 .. w * h]);
}

/// `far` may be null. `lut` holds `lens.lut_steps + 1` entries, pictures are RGBA.
export fn vdk_lens(params: *const lens.Params, lut: [*]const [4]f32, cover: [*]const u8, w: usize, h: usize, cells: [*]const field.Cell, fw: usize, fh: usize, near: [*]const u8, nw: usize, nh: usize, far: ?[*]const u8, rw: usize, rh: usize, out: [*]u8) void {
    const distant: ?lens.Image = if (far) |data| .{ .data = data[0 .. rw * rh * 4], .w = rw, .h = rh } else null;
    lens.draw(params, lut[0 .. lens.lut_steps + 1], cover[0 .. w * h], w, h, cells[0 .. fw * fh], fw, fh, .{ .data = near[0 .. nw * nh * 4], .w = nw, .h = nh }, distant, out[0 .. w * h * 4]);
}

test {
    std.testing.refAllDecls(@This());
    _ = rtree;
    _ = snap;
    _ = stroke;
    _ = pixels;
    _ = field;
    _ = lens;
}
