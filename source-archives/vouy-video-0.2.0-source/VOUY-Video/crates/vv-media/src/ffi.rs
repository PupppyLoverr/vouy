//! Declarations for `native/vvmedia.c`. Struct layouts must match it field by field.

use std::ffi::{c_char, c_int, c_void};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Info {
    pub duration: f64,
    pub video_duration: f64,
    pub audio_duration: f64,
    pub bit_rate: i64,
    pub width: i32,
    pub height: i32,
    pub rate_num: i32,
    pub rate_den: i32,
    pub rotation: i32,
    pub has_video: i32,
    pub has_audio: i32,
    pub has_alpha: i32,
    pub has_cover: i32,
    pub channels: i32,
    pub sample_rate: i32,
    pub full_range: i32,
    pub still: i32,
    pub duration_guess: i32,
    pub video_codec: [c_char; 32],
    pub audio_codec: [c_char; 32],
    pub pixel_format: [c_char; 32],
    pub primaries: [c_char; 32],
    pub transfer: [c_char; 32],
    pub space: [c_char; 32],
    pub container: [c_char; 64],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Pic {
    pub pts: i64,
    pub duration: i64,
    pub w: i32,
    pub h: i32,
    pub layout: i32,
    pub rgb: i32,
    pub flt: i32,
    pub alpha: i32,
    pub depth: i32,
    pub shift: i32,
    pub bytes: i32,
    pub log2_cw: i32,
    pub log2_ch: i32,
    pub full: i32,
    pub matrix: i32,
    pub transfer: i32,
    pub primaries: i32,
    pub siting: i32,
    pub sar_num: i32,
    pub sar_den: i32,
    pub transpose: i32,
    pub flip_x: i32,
    pub flip_y: i32,
    pub key: i32,
    pub bytes_total: i32,
    pub icc: *const u8,
    pub icc_size: i64,
    pub data: [*const u8; 4],
    pub stride: [i64; 4],
}

// The pointers belong to a frame that outlives every use, and rows are shared out without overlap.
unsafe impl Send for Pic {}
unsafe impl Sync for Pic {}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Sound {
    pub pts: i64,
    pub samples: i32,
    pub rate: i32,
    pub channels: i32,
    pub tb_num: i32,
    pub tb_den: i32,
}

#[repr(C)]
pub struct VideoOut {
    pub encoder: *const c_char,
    pub pix_fmt: *const c_char,
    pub options: *const *const c_char,
    pub width: i32,
    pub height: i32,
    pub rate_num: i32,
    pub rate_den: i32,
    pub tb_num: i32,
    pub tb_den: i32,
    pub gop: i32,
    pub b_frames: i32,
    pub threads: i32,
    pub bit_rate: i64,
    pub qscale: i32,
    pub full: i32,
    pub matrix: i32,
    pub transfer: i32,
    pub primaries: i32,
    pub hdr10: i32,
    pub sar_num: i32,
    pub sar_den: i32,
    pub matrix3x3: *const i32,
}

#[repr(C)]
pub struct AudioOut {
    pub encoder: *const c_char,
    pub in_rate: i32,
    pub out_rate: i32,
    pub bits: i32,
    pub bit_rate: i64,
}

macro_rules! opaque {
    ($($n:ident),*) => {$(
        #[repr(C)]
        pub struct $n {
            _p: [u8; 0],
        }
    )*};
}
opaque!(In, AvFrame, Sws, Res, Out, Codec);

/// Gets a finished picture: its bytes, what travels beside it, when it is shown and decoded, and whether it needs no other.
pub type Take = extern "C" fn(*mut c_void, *const u8, c_int, *const u8, c_int, i64, c_int);

pub const NO_PTS: i64 = i64::MIN;
pub const NO_SKIP: i64 = i64::MIN;

unsafe extern "C" {
    pub fn vv_init(sink: extern "C" fn(c_int, *const c_char));
    pub fn vv_error_text(code: c_int, out: *mut c_char, size: c_int);
    pub fn vv_error_code(which: c_int) -> c_int;
    pub fn vv_version() -> *const c_char;
    pub fn vv_license() -> *const c_char;

    pub fn vv_in_open(path: *const c_char, kind: c_int, threads: c_int, out: *mut *mut In) -> c_int;
    pub fn vv_in_free(i: *mut In);
    pub fn vv_in_info(i: *mut In, f: *const AvFrame, o: *mut Info);
    pub fn vv_in_count(i: *mut In, limit: c_int) -> c_int;
    pub fn vv_in_is_still_format(i: *mut In) -> c_int;
    pub fn vv_in_scan_samples(path: *const c_char) -> i64;
    pub fn vv_in_next(i: *mut In, out: *mut *mut AvFrame) -> c_int;
    pub fn vv_in_zero(i: *const In) -> i64;
    pub fn vv_in_time_base(i: *const In, num: *mut i32, den: *mut i32);
    pub fn vv_in_rewind_only(i: *const In) -> c_int;
    pub fn vv_in_uneven(i: *const In) -> c_int;
    pub fn vv_in_skip_before(i: *mut In, pts: i64);
    pub fn vv_in_keyframe(i: *mut In, pts: i64) -> i64;
    pub fn vv_in_seek(i: *mut In, pts: i64) -> c_int;

    pub fn vv_frame_free(f: *mut AvFrame);
    pub fn vv_frame_pic(i: *const In, f: *const AvFrame, o: *mut Pic);
    pub fn vv_frame_sound(i: *const In, f: *const AvFrame, o: *mut Sound);
    pub fn vv_scale(ctx: *mut *mut Sws, src: *const AvFrame, w: c_int, h: c_int, kind: c_int, threads: c_int, out: *mut *mut AvFrame) -> c_int;
    pub fn vv_scale_free(ctx: *mut *mut Sws);

    pub fn vv_res_new(out_rate: c_int) -> *mut Res;
    pub fn vv_res_free(r: *mut Res);
    pub fn vv_res_reset(r: *mut Res);
    pub fn vv_res_matches(r: *const Res, f: *const AvFrame) -> c_int;
    pub fn vv_res_room(r: *mut Res, f: *const AvFrame) -> c_int;
    pub fn vv_res_push(r: *mut Res, f: *const AvFrame, skip: c_int, out: *mut f32, room: c_int) -> c_int;
    pub fn vv_res_silence(r: *mut Res, like: *const AvFrame, samples: c_int, out: *mut f32, room: c_int) -> c_int;

    pub fn vv_out_new(path: *const c_char, muxer: *const c_char, options: *const *const c_char, metadata: *const *const c_char, out: *mut *mut Out) -> c_int;
    pub fn vv_out_free(o: *mut Out);
    pub fn vv_out_add_video(o: *mut Out, v: *const VideoOut) -> c_int;
    pub fn vv_out_add_audio(o: *mut Out, a: *const AudioOut) -> c_int;
    pub fn vv_out_start(o: *mut Out) -> c_int;
    pub fn vv_out_take(o: *mut Out, take: Take, user: *mut c_void);
    pub fn vv_out_flush(o: *mut Out) -> c_int;
    pub fn vv_out_head(o: *const Out, data: *mut *const u8) -> c_int;
    #[allow(clippy::too_many_arguments)]
    pub fn vv_out_packet(o: *mut Out, data: *const u8, size: c_int, side: *const u8, side_size: c_int, pts: i64, place: i64, key: c_int) -> c_int;
    pub fn vv_out_picture(o: *mut Out, p: *mut Pic) -> c_int;
    pub fn vv_out_send(o: *mut Out, pts: i64) -> c_int;
    pub fn vv_out_send_frame(o: *mut Out, f: *const AvFrame, pts: i64) -> c_int;
    pub fn vv_out_audio(o: *mut Out, samples: *const f32, n: c_int) -> c_int;
    pub fn vv_out_bytes(o: *const Out) -> i64;
    pub fn vv_out_chapters(o: *mut Out, times: *const f64, titles: *const *const c_char, count: c_int, end: f64) -> c_int;
    pub fn vv_out_light(o: *mut Out, max_cll: c_int, max_fall: c_int);
    pub fn vv_out_finish(o: *mut Out, in_rate: c_int) -> c_int;
    pub fn vv_try_encoder(name: *const c_char, pix_fmt: *const c_char) -> c_int;

    #[allow(clippy::too_many_arguments)]
    pub fn vv_image_new(
        encoder: *const c_char,
        pix_fmt: *const c_char,
        w: c_int,
        h: c_int,
        qscale: c_int,
        full: c_int,
        matrix: c_int,
        transfer: c_int,
        primaries: c_int,
        out: *mut *mut Codec,
        frame: *mut *mut AvFrame,
        p: *mut Pic,
    ) -> c_int;
    pub fn vv_image_encode(e: *mut Codec, f: *mut AvFrame, take: extern "C" fn(*mut c_void, *const u8, i64), user: *mut c_void) -> c_int;
    pub fn vv_image_free(e: *mut Codec, f: *mut AvFrame);
}
