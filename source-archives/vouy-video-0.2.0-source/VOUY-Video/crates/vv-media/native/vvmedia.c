// SPDX-License-Identifier: AGPL-3.0-or-later
// A small, flat C layer over FFmpeg. It owns every FFmpeg struct so that the Rust side only sees
// plain numbers, plane pointers and opaque handles. The matching declarations are in src/ffi.rs.

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavcodec/bsf.h>
#include <libavfilter/avfilter.h>
#include <libavfilter/buffersink.h>
#include <libavfilter/buffersrc.h>
#include <libavformat/avformat.h>
#include <libavutil/audio_fifo.h>
#include <libavutil/avstring.h>
#include <libavutil/channel_layout.h>
#include <libavutil/display.h>
#include <libavutil/imgutils.h>
#include <libavutil/intreadwrite.h>
#include <libavutil/mastering_display_metadata.h>
#include <libavutil/opt.h>
#include <libavutil/pixdesc.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>

// ---- Log and errors

static void (*log_sink)(int, const char *);

static void on_log(void *ctx, int level, const char *fmt, va_list args) {
    char line[1024];
    int prefix = 0;
    if ((level & 0xff) > AV_LOG_ERROR || !log_sink) return;
    av_log_format_line2(ctx, level & 0xff, fmt, args, line, sizeof(line), &prefix);
    log_sink(level & 0xff, line);
}

void vv_init(void (*sink)(int, const char *)) {
    log_sink = sink;
    av_log_set_level(AV_LOG_ERROR);
    av_log_set_callback(on_log);
}

void vv_error_text(int code, char *out, int size) { av_strerror(code, out, (size_t)size); }

int vv_error_code(int which) {
    switch (which) {
    case 0: return AVERROR_EOF;
    case 1: return AVERROR_INVALIDDATA;
    case 2: return AVERROR_DECODER_NOT_FOUND;
    case 3: return AVERROR_STREAM_NOT_FOUND;
    case 4: return AVERROR_EXIT;
    case 5: return AVERROR(ENOMEM);
    case 6: return AVERROR(ENOSPC);
    case 7: return AVERROR(EINVAL);
    case 8: return AVERROR_ENCODER_NOT_FOUND;
    default: return AVERROR_UNKNOWN;
    }
}

// A build from a source checkout only knows its commit, so the release comes from the library number.
const char *vv_version(void) {
    static char text[64];
    const char *v = av_version_info();
    if (strchr(v, '.')) return v;
    if (!text[0]) snprintf(text, sizeof(text), "%s (%s)", LIBAVCODEC_VERSION_INT == AV_VERSION_INT(62, 11, 100) ? "8.0" : "libavcodec " AV_STRINGIFY(LIBAVCODEC_VERSION), v);
    return text;
}
const char *vv_license(void) { return avcodec_license(); }

// ---- Reading

typedef struct VVInfo {
    double duration;
    double video_duration;
    double audio_duration;
    int64_t bit_rate;
    int32_t width, height;
    int32_t rate_num, rate_den;
    int32_t rotation;
    int32_t has_video, has_audio, has_alpha, has_cover;
    int32_t channels, sample_rate;
    int32_t full_range;
    int32_t still;
    int32_t duration_guess;
    char video_codec[32], audio_codec[32], pixel_format[32];
    char primaries[32], transfer[32], space[32];
    char container[64];
} VVInfo;

typedef struct VVPic {
    int64_t pts, duration;
    int32_t w, h;
    int32_t layout; // 0 planar YUV, 1 YUV with interleaved chroma, 2 grey, 3 planar GBR, 9 anything else
    int32_t rgb, flt, alpha;
    int32_t depth, shift, bytes, log2_cw, log2_ch;
    int32_t full, matrix, transfer, primaries, siting;
    int32_t sar_num, sar_den;
    int32_t transpose, flip_x, flip_y;
    int32_t key, bytes_total;
    const uint8_t *icc;
    int64_t icc_size;
    const uint8_t *data[4];
    int64_t stride[4];
} VVPic;

typedef struct VVSound {
    int64_t pts;
    int32_t samples, rate, channels, tb_num, tb_den;
} VVSound;

#define MAX_ALPHA 32

typedef struct VVIn {
    AVFormatContext *fmt;
    AVStream *st;
    AVCodecContext *dec;
    AVPacket *pkt;
    AVFrame *frame;
    int draining;
    int failures;
    int decoded;
    int rewind_only;
    int64_t last_pts;
    int64_t zero;
    int64_t skip_before;
    // For files without showing times: decoding time of the keyframe that reading began with.
    int64_t key_dts, lag;
    // VP9 transparency travels in a second stream inside each packet.
    AVCodecContext *adec;
    AVPacket *apkt;
    AVFrame *alphas[MAX_ALPHA];
    int alpha_count;
    // Deinterlacer, made when the first interlaced picture arrives.
    AVFilterGraph *graph;
    AVFilterContext *src, *sink;
    int graph_done, graph_off;
    int gw, gh, gfmt;
    // Tiled stills such as HEIC photographs.
    AVFrame *still;
    int still_sent;
    volatile int stop;
} VVIn;

static int interrupted(void *p) { return ((VVIn *)p)->stop; }

static void in_free_graph(VVIn *in) {
    avfilter_graph_free(&in->graph);
    in->src = in->sink = NULL;
    in->graph_done = 0;
}

static void drop_alphas(VVIn *in) {
    for (int i = 0; i < in->alpha_count; i++) av_frame_free(&in->alphas[i]);
    in->alpha_count = 0;
}

void vv_in_free(VVIn *in) {
    if (!in) return;
    in_free_graph(in);
    drop_alphas(in);
    av_frame_free(&in->still);
    avcodec_free_context(&in->dec);
    avcodec_free_context(&in->adec);
    av_packet_free(&in->pkt);
    av_packet_free(&in->apkt);
    av_frame_free(&in->frame);
    avformat_close_input(&in->fmt);
    free(in);
}

static int is_cover(const AVStream *st) { return (st->disposition & (AV_DISPOSITION_ATTACHED_PIC | AV_DISPOSITION_TIMED_THUMBNAILS)) != 0; }

static AVStream *best(AVFormatContext *fmt, enum AVMediaType type) {
    int i = av_find_best_stream(fmt, type, -1, -1, NULL, 0);
    if (i < 0) return NULL;
    if (type == AVMEDIA_TYPE_VIDEO && is_cover(fmt->streams[i])) {
        for (unsigned k = 0; k < fmt->nb_streams; k++)
            if (fmt->streams[k]->codecpar->codec_type == type && !is_cover(fmt->streams[k])) return fmt->streams[k];
        return NULL;
    }
    return fmt->streams[i];
}

static double stream_start(const AVStream *st) { return st->start_time == AV_NOPTS_VALUE ? 0 : st->start_time * av_q2d(st->time_base); }

// Time zero is the first picture, so that picture n sits exactly at n / rate. Sound that starts
// clearly earlier than the picture moves zero to the sound instead of being cut off.
static int64_t zero_for(AVFormatContext *fmt, const AVStream *want) {
    const AVStream *v = best(fmt, AVMEDIA_TYPE_VIDEO), *a = best(fmt, AVMEDIA_TYPE_AUDIO);
    const AVStream *z = v ? v : a;
    if (!z) return 0;
    if (v && a && stream_start(a) < stream_start(v) - 0.25) z = a;
    // Sound before zero is the encoder's lead-in.
    if (z->start_time == AV_NOPTS_VALUE || (z == a && z->start_time < 0 && z->codecpar->initial_padding > 0)) return 0;
    return av_rescale_q(z->start_time, z->time_base, want->time_base);
}

static double tag_seconds(const AVStream *st) {
    const AVDictionaryEntry *e = av_dict_get(st->metadata, "DURATION", NULL, 0);
    int h, m;
    double s;
    if (e && sscanf(e->value, "%d:%d:%lf", &h, &m, &s) == 3) return h * 3600.0 + m * 60.0 + s;
    return 0;
}

// Where a stream ends on the file's own clock.
static double stream_end(const AVFormatContext *fmt, const AVStream *st, int *guess) {
    double tagged;
    if (st->duration != AV_NOPTS_VALUE && st->duration > 0) {
        if (fmt->duration_estimation_method == AVFMT_DURATION_FROM_BITRATE) *guess = 1;
        return stream_start(st) + st->duration * av_q2d(st->time_base);
    }
    tagged = tag_seconds(st);
    if (tagged > 0) return tagged;
    *guess = 1;
    if (fmt->duration != AV_NOPTS_VALUE && fmt->duration > 0)
        return (fmt->start_time == AV_NOPTS_VALUE ? 0 : fmt->start_time / (double)AV_TIME_BASE) + fmt->duration / (double)AV_TIME_BASE;
    return 0;
}

static AVRational pick_rate(const AVStream *st) {
    AVRational r = st->r_frame_rate, a = st->avg_frame_rate;
    double rf = r.num > 0 && r.den > 0 ? av_q2d(r) : 0, af = a.num > 0 && a.den > 0 ? av_q2d(a) : 0;
    if (af <= 0) return rf > 0 && rf <= 1000 ? r : (AVRational){ 0, 1 };
    if (rf > 0 && fabs(rf - af) < rf * 0.02) return r;
    return a;
}

static void copy_name(char *to, size_t size, const char *from) { av_strlcpy(to, from ? from : "", size); }

static const int32_t *display_matrix(const AVFrame *f, const AVStream *st) {
    const AVPacketSideData *sd;
    const AVFrameSideData *fs = f ? av_frame_get_side_data(f, AV_FRAME_DATA_DISPLAYMATRIX) : NULL;
    if (fs && fs->size >= 36) return (const int32_t *)fs->data;
    if (!st) return NULL;
    sd = av_packet_side_data_get(st->codecpar->coded_side_data, st->codecpar->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
    return sd && sd->size >= 36 ? (const int32_t *)sd->data : NULL;
}

static void orientation(const int32_t *m, int32_t *transpose, int32_t *flip_x, int32_t *flip_y) {
    *transpose = *flip_x = *flip_y = 0;
    if (!m) return;
    if (llabs(m[0]) >= llabs(m[1])) {
        *flip_x = m[0] < 0;
        *flip_y = m[4] < 0;
    } else {
        *transpose = 1;
        *flip_x = m[3] < 0;
        *flip_y = m[1] < 0;
    }
}

static int degrees(int transpose, int flip_x, int flip_y) {
    if (transpose) return flip_x ? 90 : 270;
    return flip_y ? 180 : 0;
}

static int has_side_alpha(const AVStream *st) {
    const AVDictionaryEntry *e = av_dict_get(st->metadata, "alpha_mode", NULL, 0);
    return (st->codecpar->codec_id == AV_CODEC_ID_VP9 || st->codecpar->codec_id == AV_CODEC_ID_VP8) && e && !strcmp(e->value, "1");
}

static int is_still_format(const char *n) {
    return av_strstart(n, "image2", NULL) || strstr(n, "_pipe") || !strcmp(n, "apng") || !strcmp(n, "gif");
}

static int open_file(VVIn *in, const char *path) {
    AVDictionary *o = NULL;
    int r;
    if (!(in->fmt = avformat_alloc_context())) return AVERROR(ENOMEM);
    in->fmt->interrupt_callback.callback = interrupted;
    in->fmt->interrupt_callback.opaque = in;
    av_dict_set(&o, "protocol_whitelist", "file", 0);
    r = avformat_open_input(&in->fmt, path, NULL, &o);
    av_dict_free(&o);
    if (r < 0) return r;
    return avformat_find_stream_info(in->fmt, NULL);
}

static int open_decoder(AVStream *st, int threads, AVCodecContext **out) {
    const AVCodec *c = st->codecpar->codec_id == AV_CODEC_ID_AV1 ? avcodec_find_decoder_by_name("libdav1d") : avcodec_find_decoder(st->codecpar->codec_id);
    AVCodecContext *d;
    int r;
    if (!c) return AVERROR_DECODER_NOT_FOUND;
    if (!(d = avcodec_alloc_context3(c))) return AVERROR(ENOMEM);
    if ((r = avcodec_parameters_to_context(d, st->codecpar)) >= 0) {
        d->pkt_timebase = st->time_base;
        d->thread_count = threads;
        d->thread_type = FF_THREAD_FRAME | FF_THREAD_SLICE;
        d->err_recognition = 0;
        r = avcodec_open2(d, c, NULL);
    }
    if (r < 0) avcodec_free_context(&d);
    *out = d;
    return r;
}

static AVFrame *blank_canvas(const AVFrame *like, int w, int h) {
    AVFrame *f = av_frame_alloc();
    ptrdiff_t lines[4];
    if (!f) return NULL;
    f->format = like->format;
    f->width = w;
    f->height = h;
    av_frame_copy_props(f, like);
    if (av_frame_get_buffer(f, 0) < 0) {
        av_frame_free(&f);
        return NULL;
    }
    for (int i = 0; i < 4; i++) lines[i] = f->linesize[i];
    av_image_fill_black(f->data, lines, f->format, f->color_range, w, h);
    return f;
}

// Puts the tiles of a HEIC photograph together.
static int decode_grid(VVIn *in, const AVStreamGroup *g) {
    const AVStreamGroupTileGrid *t = g->params.tile_grid;
    AVPacket *p = av_packet_alloc();
    AVFrame *f = av_frame_alloc(), *canvas = NULL;
    int r = 0, placed = 0;
    if (!p || !f) r = AVERROR(ENOMEM);
    if (t->coded_width <= 0 || t->coded_height <= 0 || (int64_t)t->coded_width * t->coded_height > (1 << 28)) r = AVERROR_INVALIDDATA;
    while (r >= 0 && av_read_frame(in->fmt, p) >= 0) {
        int idx = -1;
        for (unsigned i = 0; i < g->nb_streams; i++)
            if (g->streams[i]->index == p->stream_index) idx = (int)i;
        if (idx >= 0) {
            AVCodecContext *d = NULL;
            r = open_decoder(g->streams[idx], 1, &d);
            if (r >= 0 && avcodec_send_packet(d, p) >= 0) {
                avcodec_send_packet(d, NULL);
                if (avcodec_receive_frame(d, f) >= 0) {
                    const AVPixFmtDescriptor *desc = av_pix_fmt_desc_get(f->format);
                    if (!canvas && !(canvas = blank_canvas(f, t->coded_width, t->coded_height))) r = AVERROR(ENOMEM);
                    for (unsigned k = 0; canvas && k < t->nb_tiles; k++) {
                        int x = t->offsets[k].horizontal, y = t->offsets[k].vertical, w, h;
                        uint8_t *to[4] = { 0 };
                        if ((int)t->offsets[k].idx != idx || f->format != canvas->format || x < 0 || y < 0) continue;
                        w = FFMIN(f->width, canvas->width - x);
                        h = FFMIN(f->height, canvas->height - y);
                        if (w <= 0 || h <= 0 || (desc->flags & AV_PIX_FMT_FLAG_PAL)) continue;
                        for (int c = 0; c < desc->nb_components; c++) {
                            int pl = desc->comp[c].plane, chroma = (pl == 1 || pl == 2) && !(desc->flags & AV_PIX_FMT_FLAG_RGB);
                            to[pl] = canvas->data[pl] + (ptrdiff_t)(chroma ? y >> desc->log2_chroma_h : y) * canvas->linesize[pl] +
                                     (ptrdiff_t)(chroma ? x >> desc->log2_chroma_w : x) * desc->comp[c].step;
                        }
                        av_image_copy2(to, canvas->linesize, f->data, f->linesize, f->format, w, h);
                        placed++;
                    }
                    av_frame_unref(f);
                }
            }
            avcodec_free_context(&d);
        }
        av_packet_unref(p);
    }
    if (r >= 0 && !placed) r = AVERROR_INVALIDDATA;
    if (r >= 0) {
        const AVPacketSideData *sd = av_packet_side_data_get(t->coded_side_data, t->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
        canvas->crop_left = t->horizontal_offset;
        canvas->crop_top = t->vertical_offset;
        canvas->crop_right = FFMAX(0, t->coded_width - t->horizontal_offset - t->width);
        canvas->crop_bottom = FFMAX(0, t->coded_height - t->vertical_offset - t->height);
        av_frame_apply_cropping(canvas, AV_FRAME_CROP_UNALIGNED);
        av_frame_remove_side_data(canvas, AV_FRAME_DATA_DISPLAYMATRIX);
        if (sd && sd->size >= 36) {
            AVFrameSideData *fs = av_frame_new_side_data(canvas, AV_FRAME_DATA_DISPLAYMATRIX, 36);
            if (fs) memcpy(fs->data, sd->data, 36);
        }
        canvas->pts = 0;
        in->still = canvas;
        canvas = NULL;
    }
    av_frame_free(&canvas);
    av_frame_free(&f);
    av_packet_free(&p);
    return r;
}

static const AVStreamGroup *find_grid(const AVFormatContext *fmt) {
    const AVStreamGroup *found = NULL;
    for (unsigned i = 0; i < fmt->nb_stream_groups; i++) {
        const AVStreamGroup *g = fmt->stream_groups[i];
        if (g->type != AV_STREAM_GROUP_PARAMS_TILE_GRID || !g->params.tile_grid) continue;
        if (!found || (g->disposition & AV_DISPOSITION_DEFAULT)) found = g;
    }
    return found;
}

// kind: 0 video, 1 audio, 2 only look
int vv_in_open(const char *path, int kind, int threads, VVIn **out) {
    VVIn *in = calloc(1, sizeof(*in));
    int r;
    *out = NULL;
    if (!in) return AVERROR(ENOMEM);
    in->last_pts = in->skip_before = in->key_dts = AV_NOPTS_VALUE;
    if (!(in->pkt = av_packet_alloc()) || !(in->frame = av_frame_alloc())) {
        r = AVERROR(ENOMEM);
        goto fail;
    }
    if ((r = open_file(in, path)) < 0) goto fail;
    if (kind == 2) {
        *out = in;
        return 0;
    }
    if (kind == 0) {
        const AVStreamGroup *g = find_grid(in->fmt);
        if (g) {
            if ((r = decode_grid(in, g)) < 0) goto fail;
            in->st = g->streams[0];
            *out = in;
            return 0;
        }
    }
    in->st = best(in->fmt, kind ? AVMEDIA_TYPE_AUDIO : AVMEDIA_TYPE_VIDEO);
    if (!in->st) {
        r = AVERROR_STREAM_NOT_FOUND;
        goto fail;
    }
    for (unsigned i = 0; i < in->fmt->nb_streams; i++)
        if (in->fmt->streams[i] != in->st) in->fmt->streams[i]->discard = AVDISCARD_ALL;
    if ((r = open_decoder(in->st, threads, &in->dec)) < 0) goto fail;
    if (kind == 0 && has_side_alpha(in->st)) {
        if (!(in->apkt = av_packet_alloc()) || open_decoder(in->st, 1, &in->adec) < 0) avcodec_free_context(&in->adec);
    }
    in->zero = zero_for(in->fmt, in->st);
    in->rewind_only = !strcmp(in->fmt->iformat->name, "gif") || !strcmp(in->fmt->iformat->name, "apng");
    *out = in;
    return 0;
fail:
    vv_in_free(in);
    return r;
}

void vv_in_stop(VVIn *in) { in->stop = 1; }

static void read_info(VVIn *in, const AVFrame *f, VVInfo *o) {
    AVFormatContext *fmt = in->fmt;
    const AVStream *v = best(fmt, AVMEDIA_TYPE_VIDEO), *a = best(fmt, AVMEDIA_TYPE_AUDIO);
    const AVStreamGroup *grid = find_grid(fmt);
    double zero = 0, vend = 0, aend = 0;
    int guess = 0;
    memset(o, 0, sizeof(*o));
    o->rate_den = 1;
    copy_name(o->container, sizeof(o->container), fmt->iformat->name);
    o->bit_rate = fmt->bit_rate;
    if (grid) v = grid->streams[0];
    if (v || a) {
        const AVStream *z = v ? v : a;
        zero = zero_for(fmt, z) * av_q2d(z->time_base);
    }
    if (v) {
        const AVCodecParameters *p = v->codecpar;
        const AVPixFmtDescriptor *d = av_pix_fmt_desc_get(f ? f->format : p->format);
        AVRational rate = pick_rate(v), sar = av_guess_sample_aspect_ratio(fmt, (AVStream *)v, NULL);
        int32_t tr, fx, fy;
        int w = f ? f->width : p->width, h = f ? f->height : p->height;
        int range = f && f->color_range ? f->color_range : p->color_range;
        const AVPacketSideData *crop = av_packet_side_data_get(p->coded_side_data, p->nb_coded_side_data, AV_PKT_DATA_FRAME_CROPPING);
        if (!f && crop && crop->size >= 16) {
            w -= (int)(AV_RL32(crop->data + 8) + AV_RL32(crop->data + 12));
            h -= (int)(AV_RL32(crop->data) + AV_RL32(crop->data + 4));
        }
        o->has_video = 1;
        orientation(display_matrix(f, v), &tr, &fx, &fy);
        o->rotation = degrees(tr, fx, fy);
        if (sar.num > 0 && sar.den > 0 && sar.num != sar.den) w = (int)lrint(w * av_q2d(sar));
        o->width = FFMAX(1, tr ? h : w);
        o->height = FFMAX(1, tr ? w : h);
        o->rate_num = rate.num;
        o->rate_den = rate.den;
        o->has_alpha = (d && (d->flags & AV_PIX_FMT_FLAG_ALPHA)) || has_side_alpha(v);
        o->full_range = range == AVCOL_RANGE_JPEG || (d && ((d->flags & AV_PIX_FMT_FLAG_RGB) || !strncmp(d->name, "yuvj", 4)));
        copy_name(o->video_codec, sizeof(o->video_codec), avcodec_get_name(p->codec_id));
        copy_name(o->pixel_format, sizeof(o->pixel_format), d ? d->name : "");
#define COLOR(field, name_fn, value, unset) \
    if ((value) != (unset)) copy_name(o->field, sizeof(o->field), name_fn(value))
        COLOR(primaries, av_color_primaries_name, f && f->color_primaries != AVCOL_PRI_UNSPECIFIED ? f->color_primaries : p->color_primaries, AVCOL_PRI_UNSPECIFIED);
        COLOR(transfer, av_color_transfer_name, f && f->color_trc != AVCOL_TRC_UNSPECIFIED ? f->color_trc : p->color_trc, AVCOL_TRC_UNSPECIFIED);
        COLOR(space, av_color_space_name, f && f->colorspace != AVCOL_SPC_UNSPECIFIED ? f->colorspace : p->color_space, AVCOL_SPC_UNSPECIFIED);
        vend = stream_end(fmt, v, &guess) - zero;
        o->still = grid != NULL;
    }
    if (a) {
        o->has_audio = 1;
        o->channels = a->codecpar->ch_layout.nb_channels;
        o->sample_rate = a->codecpar->sample_rate;
        copy_name(o->audio_codec, sizeof(o->audio_codec), avcodec_get_name(a->codecpar->codec_id));
        aend = stream_end(fmt, a, &guess) - zero;
    }
    for (unsigned i = 0; i < fmt->nb_streams; i++) o->has_cover |= is_cover(fmt->streams[i]);
    o->video_duration = FFMAX(vend, 0);
    o->audio_duration = FFMAX(aend, 0);
    // A few milliseconds of extra sound must not add a picture.
    o->duration = v && (!a || fabs(vend - aend) < 0.12) ? vend : FFMAX(vend, aend);
    if (o->duration < 0) o->duration = 0;
    o->duration_guess = guess;
}

void vv_in_info(VVIn *in, const AVFrame *f, VVInfo *o) { read_info(in, f, o); }

// Counts packets of the picture stream up to a limit, to tell a still from a short film.
int vv_in_count(VVIn *in, int limit) {
    const AVStream *v = best(in->fmt, AVMEDIA_TYPE_VIDEO);
    int n = 0;
    while (v && n < limit && av_read_frame(in->fmt, in->pkt) >= 0) {
        if (in->pkt->stream_index == v->index) n++;
        av_packet_unref(in->pkt);
    }
    return n;
}

int vv_in_is_still_format(VVIn *in) { return is_still_format(in->fmt->iformat->name); }

// Exact number of source samples by walking all packets, for files that do not store it.
int64_t vv_in_scan_samples(const char *path) {
    VVIn *in = NULL;
    AVStream *a;
    AVRational sample;
    int64_t total = 0, count = 0, end = 0, trim = 0;
    if (vv_in_open(path, 2, 1, &in) < 0) return -1;
    a = best(in->fmt, AVMEDIA_TYPE_AUDIO);
    if (!a || a->codecpar->sample_rate <= 0) {
        vv_in_free(in);
        return -1;
    }
    sample = (AVRational){ 1, a->codecpar->sample_rate };
    while (av_read_frame(in->fmt, in->pkt) >= 0) {
        if (in->pkt->stream_index == a->index) {
            size_t size = 0;
            const uint8_t *skip = av_packet_get_side_data(in->pkt, AV_PKT_DATA_SKIP_SAMPLES, &size);
            total += av_rescale_q(in->pkt->duration, a->time_base, sample);
            if (skip && size >= 8) total -= AV_RL32(skip) + AV_RL32(skip + 4);
            trim = skip && size >= 8 ? AV_RL32(skip + 4) : 0;
            if (in->pkt->pts != AV_NOPTS_VALUE) end = av_rescale_q(in->pkt->pts + in->pkt->duration, a->time_base, sample);
            count++;
        }
        av_packet_unref(in->pkt);
    }
    if (!strcmp(in->fmt->iformat->name, "ogg")) trim = 0;
    if (end > 0 && (av_cmp_q(a->time_base, sample) > 0 || !strcmp(in->fmt->iformat->name, "ogg"))) {
        // Packets here have rounded or missing lengths. Use the last time stamp, or whole packets when they agree with it.
        int64_t whole = count * a->codecpar->frame_size - a->codecpar->initial_padding, near = 2 * av_rescale_q(1, a->time_base, sample);
        if (a->start_time != AV_NOPTS_VALUE && a->start_time > 0) end -= av_rescale_q(a->start_time, a->time_base, sample);
        total = (a->codecpar->frame_size > 0 && llabs(whole - end) <= near ? whole : end) - trim;
    }
    vv_in_free(in);
    return total;
}

static int make_graph(VVIn *in, const AVFrame *f) {
    char args[256];
    AVFilterInOut *a = NULL, *b = NULL;
    int r;
    in_free_graph(in);
    if (!(in->graph = avfilter_graph_alloc())) return AVERROR(ENOMEM);
    in->graph->nb_threads = in->dec->thread_count;
    snprintf(args, sizeof(args), "video_size=%dx%d:pix_fmt=%d:time_base=%d/%d:pixel_aspect=%d/%d:colorspace=%d:range=%d", f->width, f->height, f->format,
             in->st->time_base.num, in->st->time_base.den, f->sample_aspect_ratio.num, FFMAX(1, f->sample_aspect_ratio.den), f->colorspace, f->color_range);
    if ((r = avfilter_graph_create_filter(&in->src, avfilter_get_by_name("buffer"), "in", args, NULL, in->graph)) < 0) return r;
    if ((r = avfilter_graph_create_filter(&in->sink, avfilter_get_by_name("buffersink"), "out", NULL, NULL, in->graph)) < 0) return r;
    a = avfilter_inout_alloc();
    b = avfilter_inout_alloc();
    if (!a || !b) return AVERROR(ENOMEM);
    a->name = av_strdup("in");
    a->filter_ctx = in->src;
    b->name = av_strdup("out");
    b->filter_ctx = in->sink;
    r = avfilter_graph_parse_ptr(in->graph, "bwdif=mode=send_frame:deint=interlaced", &b, &a, NULL);
    avfilter_inout_free(&a);
    avfilter_inout_free(&b);
    if (r >= 0) r = avfilter_graph_config(in->graph, NULL);
    in->gw = f->width;
    in->gh = f->height;
    in->gfmt = f->format;
    return r;
}

static void add_alpha(VVIn *in, AVFrame *f) {
    int hit = -1;
    AVFrame *a;
    if (f->format != AV_PIX_FMT_YUV420P) return;
    for (int i = 0; i < in->alpha_count; i++)
        if (in->alphas[i]->pts == f->pts) hit = i;
    if (hit < 0) return;
    a = in->alphas[hit];
    if (a->width == f->width && a->height == f->height && a->buf[0] && !f->buf[3]) {
        int slot = 0;
        while (slot < 3 && f->buf[slot]) slot++;
        if ((f->buf[slot] = av_buffer_ref(a->buf[0]))) {
            f->data[3] = a->data[0];
            f->linesize[3] = a->linesize[0];
            f->format = AV_PIX_FMT_YUVA420P;
        }
    }
    for (int i = 0; i <= hit; i++) av_frame_free(&in->alphas[i]);
    in->alpha_count -= hit + 1;
    memmove(in->alphas, in->alphas + hit + 1, sizeof(in->alphas[0]) * in->alpha_count);
}

static void send_alpha(VVIn *in, const AVPacket *p) {
    size_t size = 0;
    const uint8_t *d = av_packet_get_side_data(p, AV_PKT_DATA_MATROSKA_BLOCKADDITIONAL, &size);
    if (!d || size <= 8 || AV_RB64(d) != 1) return;
    if (av_new_packet(in->apkt, (int)size - 8) < 0) return;
    memcpy(in->apkt->data, d + 8, size - 8);
    in->apkt->pts = p->pts;
    in->apkt->dts = p->dts;
    in->apkt->flags = p->flags;
    if (avcodec_send_packet(in->adec, in->apkt) >= 0) {
        for (;;) {
            AVFrame *a = av_frame_alloc();
            if (!a || avcodec_receive_frame(in->adec, a) < 0) {
                av_frame_free(&a);
                break;
            }
            if (in->alpha_count == MAX_ALPHA) {
                av_frame_free(&in->alphas[0]);
                memmove(in->alphas, in->alphas + 1, sizeof(in->alphas[0]) * (MAX_ALPHA - 1));
                in->alpha_count--;
            }
            in->alphas[in->alpha_count++] = a;
        }
    }
    av_packet_unref(in->apkt);
}

static void stamp(VVIn *in, AVFrame *f) {
    int64_t t = f->best_effort_timestamp, step = f->duration;
    if (step <= 0 && in->st->avg_frame_rate.num > 0) step = av_rescale_q(1, av_inv_q(in->st->avg_frame_rate), in->st->time_base);
    if (step <= 0) step = 1;
    if (f->pts == AV_NOPTS_VALUE && f->pkt_dts != AV_NOPTS_VALUE && in->key_dts != AV_NOPTS_VALUE &&
        (in->dec->codec_id == AV_CODEC_ID_H264 || in->dec->codec_id == AV_CODEC_ID_HEVC)) {
        // AVI knows only the decoding order, and FFmpeg works out the rest for older formats alone. The first picture out is the keyframe, which tells how late the rest are.
        if (in->last_pts == AV_NOPTS_VALUE) in->lag = FFMAX(0, f->pkt_dts - in->key_dts);
        t = f->pkt_dts - in->lag;
        if (in->last_pts != AV_NOPTS_VALUE && t <= in->last_pts) t = in->last_pts + step;
    }
    if (t == AV_NOPTS_VALUE) {
        t = in->last_pts == AV_NOPTS_VALUE ? in->zero : in->last_pts + step;
        in->rewind_only = 1;
    }
    f->pts = t;
    if (f->duration <= 0) f->duration = step;
    in->last_pts = t;
}

static void container_crop(const VVIn *in, AVFrame *f) {
    const AVCodecParameters *p = in->st->codecpar;
    const AVPacketSideData *sd = av_packet_side_data_get(p->coded_side_data, p->nb_coded_side_data, AV_PKT_DATA_FRAME_CROPPING);
    if (!sd || sd->size < 16) return;
    f->crop_top = AV_RL32(sd->data);
    f->crop_bottom = AV_RL32(sd->data + 4);
    f->crop_left = AV_RL32(sd->data + 8);
    f->crop_right = AV_RL32(sd->data + 12);
    if (av_frame_apply_cropping(f, AV_FRAME_CROP_UNALIGNED) < 0) f->crop_top = f->crop_bottom = f->crop_left = f->crop_right = 0;
}

// Next decoded frame: 1 and a frame the caller must free, 0 at the end, negative on failure.
int vv_in_next(VVIn *in, AVFrame **out) {
    const int video = in->st->codecpar->codec_type == AVMEDIA_TYPE_VIDEO;
    AVFrame *f = in->frame;
    *out = NULL;
    if (in->still) {
        if (in->still_sent) return 0;
        in->still_sent = 1;
        return (*out = av_frame_clone(in->still)) ? 1 : AVERROR(ENOMEM);
    }
    for (;;) {
        int r;
        if (in->stop) return AVERROR_EXIT;
        if (in->graph) {
            r = av_buffersink_get_frame(in->sink, f);
            if (r >= 0) {
                AVRational tb = av_buffersink_get_time_base(in->sink);
                f->pts = av_rescale_q(f->pts, tb, in->st->time_base);
                f->duration = av_rescale_q(f->duration, tb, in->st->time_base);
                goto deliver;
            }
            if (r == AVERROR_EOF) return 0;
            if (r != AVERROR(EAGAIN)) return r;
        }
        r = avcodec_receive_frame(in->dec, f);
        if (r >= 0) {
            in->decoded++;
            in->failures = 0;
            if (!video) goto deliver;
            if (in->adec) add_alpha(in, f);
            stamp(in, f);
            container_crop(in, f);
            if (in->graph && (f->width != in->gw || f->height != in->gh || f->format != in->gfmt)) in_free_graph(in);
            if (!in->graph && !in->graph_off && (f->flags & AV_FRAME_FLAG_INTERLACED) && in->st->codecpar->codec_id != AV_CODEC_ID_MJPEG) {
                if (make_graph(in, f) < 0) {
                    in_free_graph(in);
                    in->graph_off = 1;
                }
            }
            if (!in->graph) goto deliver;
            if (av_buffersrc_add_frame_flags(in->src, f, AV_BUFFERSRC_FLAG_KEEP_REF) < 0) {
                in_free_graph(in);
                in->graph_off = 1;
                goto deliver;
            }
            av_frame_unref(f);
            continue;
        }
        if (r == AVERROR_EOF) {
            if (in->graph && !in->graph_done) {
                in->graph_done = 1;
                if (av_buffersrc_add_frame_flags(in->src, NULL, 0) >= 0) continue;
            }
            return in->decoded || in->failures == 0 ? 0 : AVERROR_INVALIDDATA;
        }
        if (r != AVERROR(EAGAIN)) {
            if (++in->failures > 500) return r;
            if (in->draining) return in->decoded ? 0 : r;
        }
        r = av_read_frame(in->fmt, in->pkt);
        if (r < 0) {
            if (in->draining) return in->decoded ? 0 : (r == AVERROR_EOF ? AVERROR_INVALIDDATA : r);
            in->draining = 1;
            avcodec_send_packet(in->dec, NULL);
            continue;
        }
        if (in->pkt->stream_index == in->st->index) {
            if (in->key_dts == AV_NOPTS_VALUE && in->pkt->flags & AV_PKT_FLAG_KEY) in->key_dts = in->pkt->dts;
            if (video) {
                int early = in->skip_before != AV_NOPTS_VALUE && in->pkt->pts != AV_NOPTS_VALUE && in->pkt->pts < in->skip_before;
                in->dec->skip_frame = early ? AVDISCARD_NONREF : AVDISCARD_DEFAULT;
                if (in->adec) send_alpha(in, in->pkt);
            }
            r = avcodec_send_packet(in->dec, in->pkt);
            if (r < 0 && r != AVERROR(EAGAIN) && ++in->failures > 500) {
                av_packet_unref(in->pkt);
                return in->decoded ? 0 : r;
            }
        }
        av_packet_unref(in->pkt);
    }
deliver:
    if (!(*out = av_frame_alloc())) return AVERROR(ENOMEM);
    av_frame_move_ref(*out, f);
    return 1;
}

int64_t vv_in_zero(const VVIn *in) { return in->still ? 0 : in->zero; }
void vv_in_time_base(const VVIn *in, int32_t *num, int32_t *den) {
    *num = in->st->time_base.num;
    *den = in->st->time_base.den;
}
int vv_in_frame_size(const VVIn *in) { return in->st->codecpar->frame_size; }
int vv_in_rewind_only(const VVIn *in) { return in->rewind_only; }
// Whether pictures have lengths of their own, so that the frame rate is only an average.
int vv_in_uneven(const VVIn *in) {
    AVRational r = in->st->r_frame_rate, a = in->st->avg_frame_rate;
    if (in->rewind_only) return 1;
    return r.num > 0 && r.den > 0 && a.num > 0 && a.den > 0 && fabs(av_q2d(r) - av_q2d(a)) > av_q2d(r) * 0.02;
}
void vv_in_skip_before(VVIn *in, int64_t pts) { in->skip_before = pts; }

// Keyframe at or before `pts` when the file's index reaches that far, otherwise INT64_MIN.
int64_t vv_in_keyframe(VVIn *in, int64_t pts) {
    int n = avformat_index_get_entries_count(in->st);
    const AVIndexEntry *last = n > 0 ? avformat_index_get_entry(in->st, n - 1) : NULL, *e;
    if (!last || last->timestamp < pts) return AV_NOPTS_VALUE;
    e = avformat_index_get_entry_from_timestamp(in->st, pts, AVSEEK_FLAG_BACKWARD);
    return e ? e->timestamp : AV_NOPTS_VALUE;
}

int vv_in_seek(VVIn *in, int64_t pts) {
    int r = -1;
    in_free_graph(in);
    drop_alphas(in);
    in->draining = 0;
    in->failures = 0;
    in->still_sent = 0;
    in->last_pts = in->key_dts = AV_NOPTS_VALUE;
    if (in->still) return 0;
    if (!in->rewind_only) r = av_seek_frame(in->fmt, in->st->index, pts, AVSEEK_FLAG_BACKWARD);
    if (r < 0) {
        int64_t start = in->st->start_time == AV_NOPTS_VALUE ? 0 : in->st->start_time;
        r = av_seek_frame(in->fmt, in->st->index, FFMIN(start, pts), AVSEEK_FLAG_BACKWARD);
        if (r < 0) r = avformat_seek_file(in->fmt, in->st->index, INT64_MIN, start, INT64_MAX, 0);
        if (r < 0) r = av_seek_frame(in->fmt, -1, 0, AVSEEK_FLAG_BYTE);
        if (r < 0) r = av_seek_frame(in->fmt, in->st->index, 0, AVSEEK_FLAG_ANY);
    }
    avcodec_flush_buffers(in->dec);
    if (in->adec) avcodec_flush_buffers(in->adec);
    return r;
}

// ---- Frames

void vv_frame_free(AVFrame *f) { av_frame_free(&f); }

void vv_frame_pic(const VVIn *in, const AVFrame *f, VVPic *o) {
    const AVPixFmtDescriptor *d = av_pix_fmt_desc_get(f->format);
    const AVFrameSideData *icc = av_frame_get_side_data(f, AV_FRAME_DATA_ICC_PROFILE);
    AVRational sar = f->sample_aspect_ratio;
    int planar, le = 1;
    memset(o, 0, sizeof(*o));
    if (in && !in->still && in->st->sample_aspect_ratio.num > 0) sar = in->st->sample_aspect_ratio;
    o->pts = f->pts;
    o->duration = f->duration;
    o->w = f->width;
    o->h = f->height;
    o->rgb = (d->flags & (AV_PIX_FMT_FLAG_RGB | AV_PIX_FMT_FLAG_PAL | AV_PIX_FMT_FLAG_XYZ | AV_PIX_FMT_FLAG_BAYER)) != 0;
    o->flt = d->flags & AV_PIX_FMT_FLAG_FLOAT ? d->comp[0].depth : 0;
    o->alpha = (d->flags & AV_PIX_FMT_FLAG_ALPHA) != 0 || (d->flags & AV_PIX_FMT_FLAG_PAL) != 0;
    o->depth = d->comp[0].depth;
    o->shift = d->comp[0].shift;
    o->bytes = (d->comp[0].depth + d->comp[0].shift + 7) / 8;
    o->log2_cw = d->log2_chroma_w;
    o->log2_ch = d->log2_chroma_h;
    planar = (d->flags & AV_PIX_FMT_FLAG_PLANAR) != 0;
    if (o->bytes > 1 && (d->flags & AV_PIX_FMT_FLAG_BE)) le = 0;
    if (d->flags & (AV_PIX_FMT_FLAG_HWACCEL | AV_PIX_FMT_FLAG_BITSTREAM | AV_PIX_FMT_FLAG_PAL | AV_PIX_FMT_FLAG_XYZ | AV_PIX_FMT_FLAG_BAYER)) o->layout = 9;
    else if (d->nb_components == 1 && le && d->comp[0].step == o->bytes) o->layout = 2;
    else if (!planar || !le || d->nb_components < 3) o->layout = 9;
    else if (d->flags & AV_PIX_FMT_FLAG_RGB) o->layout = d->comp[0].plane == 2 && d->comp[1].plane == 0 && d->comp[2].plane == 1 ? 3 : 9;
    else if (d->comp[1].plane == 1 && d->comp[2].plane == 1) o->layout = d->comp[1].offset == 0 && d->comp[2].offset == o->bytes && !(d->flags & AV_PIX_FMT_FLAG_ALPHA) ? 1 : 9;
    else o->layout = d->comp[1].plane == 1 && d->comp[2].plane == 2 && (d->nb_components == 3 || d->comp[3].plane == 3) ? 0 : 9;
    o->full = f->color_range == AVCOL_RANGE_JPEG || !strncmp(d->name, "yuvj", 4) || o->rgb;
    if (f->color_range == AVCOL_RANGE_UNSPECIFIED && d->nb_components <= 2 && in) {
        // Grey scans from picture formats use every value. Grey film does not.
        const AVCodecDescriptor *cd = avcodec_descriptor_get(in->st->codecpar->codec_id);
        if (cd && (cd->props & AV_CODEC_PROP_INTRA_ONLY) && (cd->props & AV_CODEC_PROP_LOSSLESS)) o->full = 1;
    }
    o->matrix = f->colorspace;
    o->transfer = f->color_trc;
    o->primaries = f->color_primaries;
    o->siting = f->chroma_location;
    o->sar_num = sar.num;
    o->sar_den = sar.den;
    orientation(display_matrix(f, in ? in->st : NULL), &o->transpose, &o->flip_x, &o->flip_y);
    o->key = (f->flags & AV_FRAME_FLAG_KEY) != 0;
    if (icc) {
        o->icc = icc->data;
        o->icc_size = (int64_t)icc->size;
    }
    for (int i = 0; i < 4; i++) {
        o->data[i] = f->data[i];
        o->stride[i] = f->linesize[i];
    }
    for (int i = 0; i < AV_NUM_DATA_POINTERS && f->buf[i]; i++) o->bytes_total += (int32_t)FFMIN(f->buf[i]->size, 1 << 28);
}

// Resizes and changes layout. YUV stays YUV with the same matrix and range, so no colour is touched.
// kind: 0 yuv444p10, 1 yuv444p16, 2 rgba, 3 rgba64, 4 yuva444p16, 5 gbrapf32, 6 yuv420p, 7 yuv420p10
int vv_scale(struct SwsContext **ctx, const AVFrame *src, int w, int h, int kind, int threads, AVFrame **out) {
    static const enum AVPixelFormat formats[] = { AV_PIX_FMT_YUV444P10LE, AV_PIX_FMT_YUV444P16LE, AV_PIX_FMT_RGBA, AV_PIX_FMT_RGBA64LE,
                                                  AV_PIX_FMT_YUVA444P16LE, AV_PIX_FMT_GBRAPF32LE, AV_PIX_FMT_YUV420P, AV_PIX_FMT_YUV420P10LE };
    const AVPixFmtDescriptor *to = av_pix_fmt_desc_get(formats[kind]);
    AVFrame *d = av_frame_alloc(), *s = av_frame_clone(src);
    int r;
    *out = NULL;
    if (!d || !s) {
        r = AVERROR(ENOMEM);
        goto done;
    }
    if (!*ctx && !(*ctx = sws_alloc_context())) {
        r = AVERROR(ENOMEM);
        goto done;
    }
    (*ctx)->flags = SWS_BICUBIC | SWS_FULL_CHR_H_INT | SWS_FULL_CHR_H_INP | (w == src->width && h == src->height ? SWS_ACCURATE_RND : 0);
    // Shared among threads, a picture that keeps its size loses its colour in some rows when the parts have odd heights.
    (*ctx)->threads = w == src->width && h == src->height ? 1 : threads;
    d->format = formats[kind];
    d->width = w;
    d->height = h;
    if (to->flags & AV_PIX_FMT_FLAG_RGB) {
        // Curves and gamuts are handled in Rust, so both sides carry the same tags here.
        d->color_range = AVCOL_RANGE_JPEG;
        d->colorspace = AVCOL_SPC_RGB;
        s->color_primaries = d->color_primaries = AVCOL_PRI_BT709;
        s->color_trc = d->color_trc = AVCOL_TRC_BT709;
    } else {
        const AVPixFmtDescriptor *from = av_pix_fmt_desc_get(s->format);
        if (s->colorspace == AVCOL_SPC_UNSPECIFIED || s->colorspace == AVCOL_SPC_RGB || s->colorspace == AVCOL_SPC_RESERVED) s->colorspace = AVCOL_SPC_BT709;
        if (s->color_range == AVCOL_RANGE_UNSPECIFIED) s->color_range = !strncmp(from->name, "yuvj", 4) ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;
        s->color_primaries = d->color_primaries = AVCOL_PRI_BT709;
        s->color_trc = d->color_trc = AVCOL_TRC_BT709;
        d->color_range = s->color_range;
        d->colorspace = s->colorspace;
        if (s->chroma_location == AVCHROMA_LOC_UNSPECIFIED) s->chroma_location = AVCHROMA_LOC_LEFT;
        d->chroma_location = AVCHROMA_LOC_LEFT;
    }
    r = av_frame_get_buffer(d, 0);
    if (r >= 0) r = sws_scale_frame(*ctx, d, s);
    if (r >= 0) {
        d->pts = src->pts;
        d->duration = src->duration;
        *out = d;
        d = NULL;
        r = 0;
    }
done:
    av_frame_free(&d);
    av_frame_free(&s);
    return r;
}

void vv_scale_free(struct SwsContext **ctx) { sws_free_context(ctx); }

// ---- Sound

typedef struct VVRes {
    SwrContext *swr;
    AVChannelLayout layout;
    int format, in_rate, out_rate;
} VVRes;

void vv_frame_sound(const VVIn *in, const AVFrame *f, VVSound *o) {
    o->pts = f->best_effort_timestamp != AV_NOPTS_VALUE ? f->best_effort_timestamp : f->pts;
    o->samples = f->nb_samples;
    o->rate = f->sample_rate;
    o->channels = f->ch_layout.nb_channels;
    o->tb_num = in->st->time_base.num;
    o->tb_den = in->st->time_base.den;
}

void vv_res_free(VVRes *r) {
    if (!r) return;
    swr_free(&r->swr);
    av_channel_layout_uninit(&r->layout);
    free(r);
}

VVRes *vv_res_new(int out_rate) {
    VVRes *r = calloc(1, sizeof(*r));
    if (r) r->out_rate = out_rate;
    return r;
}

// Starts again without any history.
void vv_res_reset(VVRes *r) { swr_free(&r->swr); }

int vv_res_matches(const VVRes *r, const AVFrame *f) {
    return r->swr && r->format == f->format && r->in_rate == f->sample_rate && !av_channel_layout_compare(&r->layout, &f->ch_layout);
}

static int res_setup(VVRes *r, const AVFrame *f) {
    AVChannelLayout stereo = AV_CHANNEL_LAYOUT_STEREO, in = { 0 };
    int e;
    swr_free(&r->swr);
    av_channel_layout_uninit(&r->layout);
    if ((e = av_channel_layout_copy(&r->layout, &f->ch_layout)) < 0) return e;
    r->format = f->format;
    r->in_rate = f->sample_rate;
    if (f->ch_layout.order == AV_CHANNEL_ORDER_UNSPEC) av_channel_layout_default(&in, f->ch_layout.nb_channels);
    else if ((e = av_channel_layout_copy(&in, &f->ch_layout)) < 0) return e;
    e = swr_alloc_set_opts2(&r->swr, &stereo, AV_SAMPLE_FMT_FLT, r->out_rate, &in, f->format, f->sample_rate, 0, NULL);
    if (e >= 0) {
        av_opt_set_sample_fmt(r->swr, "internal_sample_fmt", AV_SAMPLE_FMT_FLTP, 0);
        av_opt_set_int(r->swr, "filter_size", 64, 0);
        av_opt_set_double(r->swr, "cutoff", 0.97, 0);
        if (in.nb_channels == 1) {
            // A mono voice keeps its level on both sides.
            static const double same[2] = { 1.0, 1.0 };
            e = swr_set_matrix(r->swr, same, 1);
        } else if (in.nb_channels > 2 && in.order == AV_CHANNEL_ORDER_UNSPEC) {
            double m[2 * 64] = { 0 };
            int n = FFMIN(in.nb_channels, 64);
            for (int c = 0; c < n; c++) m[(c & 1) * n + c] = 1.0;
            e = swr_set_matrix(r->swr, m, n);
        }
    }
    if (e >= 0) e = swr_init(r->swr);
    av_channel_layout_uninit(&in);
    return e;
}

// Room the next push may need, per channel.
int vv_res_room(VVRes *r, const AVFrame *f) {
    int64_t n = f ? f->nb_samples : 0, rate = f ? f->sample_rate : r->in_rate;
    int64_t held = r->swr ? swr_get_delay(r->swr, r->out_rate) : 0;
    return (int)(av_rescale_rnd(n, r->out_rate, FFMAX(rate, 1), AV_ROUND_UP) + held + 64);
}

// Converts a frame without its first `skip` samples to interleaved stereo. A null frame drains.
int vv_res_push(VVRes *r, const AVFrame *f, int skip, float *out, int room) {
    const uint8_t *in[AV_NUM_DATA_POINTERS * 2] = { 0 };
    uint8_t *to[1];
    int e;
    to[0] = (uint8_t *)out;
    if (!f) return r->swr ? swr_convert(r->swr, to, room, NULL, 0) : 0;
    if (!vv_res_matches(r, f) && (e = res_setup(r, f)) < 0) return e;
    if (skip < 0 || skip >= f->nb_samples) return 0;
    {
        int planar = av_sample_fmt_is_planar(f->format), size = av_get_bytes_per_sample(f->format);
        int planes = planar ? f->ch_layout.nb_channels : 1, step = planar ? size : size * f->ch_layout.nb_channels;
        const uint8_t **ptrs = in, **big = NULL;
        if (planes > (int)FF_ARRAY_ELEMS(in)) {
            if (!(big = av_calloc((size_t)planes, sizeof(*big)))) return AVERROR(ENOMEM);
            ptrs = big;
        }
        for (int i = 0; i < planes; i++) ptrs[i] = f->extended_data[i] + (ptrdiff_t)skip * step;
        e = swr_convert(r->swr, to, room, ptrs, f->nb_samples - skip);
        av_free(big);
    }
    return e;
}

// Pushes silence in the format of `like`, for gaps in the file.
int vv_res_silence(VVRes *r, const AVFrame *like, int samples, float *out, int room) {
    uint8_t *to[1];
    AVFrame *f;
    int e;
    if (!vv_res_matches(r, like) && (e = res_setup(r, like)) < 0) return e;
    if (!(f = av_frame_alloc())) return AVERROR(ENOMEM);
    f->format = r->format;
    f->sample_rate = r->in_rate;
    f->nb_samples = samples;
    av_channel_layout_copy(&f->ch_layout, &r->layout);
    if ((e = av_frame_get_buffer(f, 0)) >= 0) {
        av_samples_set_silence(f->extended_data, 0, samples, f->ch_layout.nb_channels, f->format);
        to[0] = (uint8_t *)out;
        e = swr_convert(r->swr, to, room, (const uint8_t *const *)f->extended_data, samples);
    }
    av_frame_free(&f);
    return e;
}

// ---- Writing

typedef struct VVVideoOut {
    const char *encoder, *pix_fmt;
    const char *const *options; // name, value, ..., NULL
    int32_t width, height;
    int32_t rate_num, rate_den;
    int32_t tb_num, tb_den;
    int32_t gop, b_frames; // negative leaves the encoder's own choice
    int32_t threads;
    int64_t bit_rate;
    int32_t qscale; // 0 for none
    int32_t full, matrix, transfer, primaries;
    int32_t hdr10;
    int32_t sar_num, sar_den;
    const int32_t *matrix3x3; // display matrix or NULL
} VVVideoOut;

typedef struct VVAudioOut {
    const char *encoder;
    int32_t in_rate, out_rate, bits;
    int64_t bit_rate;
} VVAudioOut;

// Takes a finished picture. Times count in pictures.
typedef void (*VVTake)(void *user, const uint8_t *data, int size, const uint8_t *side, int side_size, int64_t pts, int key);

typedef struct VVOut {
    AVFormatContext *fmt;
    AVStream *vst, *ast;
    AVCodecContext *venc, *aenc;
    AVPacket *pkt;
    AVFrame *pic;
    AVFrame *snd;
    SwrContext *swr;
    AVAudioFifo *fifo;
    AVDictionary *mux;
    int64_t vcount, samples_in, samples_out;
    int header, trailer;
    int64_t last_pts;
    VVTake take; // gets the pictures instead of the file
    void *user;
    int fed; // the pictures came finished, so the encoder has none
} VVOut;

void vv_out_free(VVOut *o) {
    if (!o) return;
    avcodec_free_context(&o->venc);
    avcodec_free_context(&o->aenc);
    av_packet_free(&o->pkt);
    av_frame_free(&o->pic);
    av_frame_free(&o->snd);
    swr_free(&o->swr);
    if (o->fifo) av_audio_fifo_free(o->fifo);
    av_dict_free(&o->mux);
    if (o->fmt) {
        if (o->fmt->pb && !(o->fmt->oformat->flags & AVFMT_NOFILE)) avio_closep(&o->fmt->pb);
        avformat_free_context(o->fmt);
    }
    free(o);
}

static void set_all(AVDictionary **d, const char *const *kv) {
    for (int i = 0; kv && kv[i]; i += 2) av_dict_set(d, kv[i], kv[i + 1], 0);
}

int vv_out_new(const char *path, const char *muxer, const char *const *options, const char *const *metadata, VVOut **out) {
    VVOut *o = calloc(1, sizeof(*o));
    int r;
    *out = NULL;
    if (!o) return AVERROR(ENOMEM);
    if (!(o->pkt = av_packet_alloc())) {
        vv_out_free(o);
        return AVERROR(ENOMEM);
    }
    if ((r = avformat_alloc_output_context2(&o->fmt, NULL, muxer, path)) < 0) {
        vv_out_free(o);
        return r;
    }
    set_all(&o->mux, options);
    set_all(&o->fmt->metadata, metadata);
    o->last_pts = AV_NOPTS_VALUE;
    *out = o;
    return 0;
}

static AVMasteringDisplayMetadata *mastering(size_t *size) {
    // P3 colours with a D65 white on a 1000 nit screen, the usual grading monitor.
    AVMasteringDisplayMetadata *m = av_mastering_display_metadata_alloc_size(size);
    if (!m) return NULL;
    m->display_primaries[0][0] = av_make_q(34000, 50000);
    m->display_primaries[0][1] = av_make_q(16000, 50000);
    m->display_primaries[1][0] = av_make_q(13250, 50000);
    m->display_primaries[1][1] = av_make_q(34500, 50000);
    m->display_primaries[2][0] = av_make_q(7500, 50000);
    m->display_primaries[2][1] = av_make_q(3000, 50000);
    m->white_point[0] = av_make_q(15635, 50000);
    m->white_point[1] = av_make_q(16450, 50000);
    m->max_luminance = av_make_q(10000000, 10000);
    m->min_luminance = av_make_q(50, 10000);
    m->has_primaries = m->has_luminance = 1;
    return m;
}

static int unused_option(AVDictionary *d) {
    const AVDictionaryEntry *e = av_dict_get(d, "", NULL, AV_DICT_IGNORE_SUFFIX);
    if (!e) return 0;
    av_log(NULL, AV_LOG_ERROR, "Unknown option %s=%s\n", e->key, e->value);
    return AVERROR_OPTION_NOT_FOUND;
}

int vv_out_add_video(VVOut *o, const VVVideoOut *v) {
    const AVCodec *c = avcodec_find_encoder_by_name(v->encoder);
    AVCodecContext *e;
    AVDictionary *d = NULL;
    AVStream *st;
    int r;
    if (!c) return AVERROR_ENCODER_NOT_FOUND;
    if (!(e = avcodec_alloc_context3(c))) return AVERROR(ENOMEM);
    e->width = v->width;
    e->height = v->height;
    e->pix_fmt = av_get_pix_fmt(v->pix_fmt);
    e->time_base = av_make_q(v->tb_num, v->tb_den);
    e->framerate = av_make_q(v->rate_num, v->rate_den);
    e->sample_aspect_ratio = av_make_q(v->sar_num > 0 ? v->sar_num : 1, v->sar_den > 0 ? v->sar_den : 1);
    e->thread_count = v->threads;
    if (v->gop > 0) e->gop_size = v->gop;
    if (v->b_frames >= 0) e->max_b_frames = v->b_frames;
    if (v->bit_rate > 0) e->bit_rate = v->bit_rate;
    if (v->qscale > 0) {
        e->flags |= AV_CODEC_FLAG_QSCALE;
        e->global_quality = v->qscale * FF_QP2LAMBDA;
    }
    e->color_range = v->full ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;
    e->colorspace = v->matrix;
    e->color_trc = v->transfer;
    e->color_primaries = v->primaries;
    if (av_pix_fmt_desc_get(e->pix_fmt)->log2_chroma_w) e->chroma_sample_location = AVCHROMA_LOC_LEFT;
    if (o->fmt->oformat->flags & AVFMT_GLOBALHEADER) e->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
    if (v->hdr10) {
        size_t size = 0;
        AVMasteringDisplayMetadata *m = mastering(&size);
        AVFrameSideData *sd = av_frame_side_data_new(&e->decoded_side_data, &e->nb_decoded_side_data, AV_FRAME_DATA_MASTERING_DISPLAY_METADATA, size, 0);
        if (m && sd) memcpy(sd->data, m, size);
        av_free(m);
    }
    set_all(&d, v->options);
    r = avcodec_open2(e, c, &d);
    if (r >= 0) r = unused_option(d);
    av_dict_free(&d);
    if (r < 0) goto fail;
    if (!(st = avformat_new_stream(o->fmt, NULL))) {
        r = AVERROR(ENOMEM);
        goto fail;
    }
    st->time_base = e->time_base;
    st->avg_frame_rate = e->framerate;
    st->sample_aspect_ratio = e->sample_aspect_ratio;
    if ((r = avcodec_parameters_from_context(st->codecpar, e)) < 0) goto fail;
    if (v->hdr10) {
        size_t size = 0;
        AVMasteringDisplayMetadata *m = mastering(&size);
        if (m && !av_packet_side_data_add(&st->codecpar->coded_side_data, &st->codecpar->nb_coded_side_data, AV_PKT_DATA_MASTERING_DISPLAY_METADATA, m, size, 0)) av_free(m);
    }
    if (v->matrix3x3) {
        int32_t *m = av_memdup(v->matrix3x3, 36);
        if (m && !av_packet_side_data_add(&st->codecpar->coded_side_data, &st->codecpar->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX, m, 36, 0)) av_free(m);
    }
    if (av_pix_fmt_desc_get(e->pix_fmt)->flags & AV_PIX_FMT_FLAG_ALPHA && e->codec_id == AV_CODEC_ID_VP9) av_dict_set(&st->metadata, "alpha_mode", "1", 0);
    o->venc = e;
    o->vst = st;
    return 0;
fail:
    avcodec_free_context(&e);
    return r;
}

int vv_out_add_audio(VVOut *o, const VVAudioOut *a) {
    const AVCodec *c = avcodec_find_encoder_by_name(a->encoder);
    const enum AVSampleFormat *formats = NULL;
    AVChannelLayout stereo = AV_CHANNEL_LAYOUT_STEREO;
    AVCodecContext *e;
    AVStream *st;
    int r;
    if (!c) return AVERROR_ENCODER_NOT_FOUND;
    if (!(e = avcodec_alloc_context3(c))) return AVERROR(ENOMEM);
    e->sample_rate = a->out_rate;
    e->time_base = av_make_q(1, a->out_rate);
    av_channel_layout_copy(&e->ch_layout, &stereo);
    if (a->bit_rate > 0) e->bit_rate = a->bit_rate;
    avcodec_get_supported_config(e, c, AV_CODEC_CONFIG_SAMPLE_FORMAT, 0, (const void **)&formats, NULL);
    e->sample_fmt = formats ? formats[0] : AV_SAMPLE_FMT_FLTP;
    for (int i = 0; formats && formats[i] != AV_SAMPLE_FMT_NONE; i++) {
        if (a->bits == 24 && formats[i] == AV_SAMPLE_FMT_S32) e->sample_fmt = formats[i];
        if (!a->bits && (formats[i] == AV_SAMPLE_FMT_FLTP || formats[i] == AV_SAMPLE_FMT_FLT)) e->sample_fmt = formats[i];
    }
    if (a->bits == 24 && e->sample_fmt == AV_SAMPLE_FMT_S32) e->bits_per_raw_sample = 24;
    if (o->fmt->oformat->flags & AVFMT_GLOBALHEADER) e->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
    if ((r = avcodec_open2(e, c, NULL)) < 0) goto fail;
    if (!(st = avformat_new_stream(o->fmt, NULL))) {
        r = AVERROR(ENOMEM);
        goto fail;
    }
    st->time_base = e->time_base;
    if ((r = avcodec_parameters_from_context(st->codecpar, e)) < 0) goto fail;
    r = swr_alloc_set_opts2(&o->swr, &stereo, e->sample_fmt, e->sample_rate, &stereo, AV_SAMPLE_FMT_FLT, a->in_rate, 0, NULL);
    if (r >= 0) av_opt_set_int(o->swr, "filter_size", 64, 0);
    if (r >= 0) r = swr_init(o->swr);
    if (r < 0) goto fail;
    if (!(o->fifo = av_audio_fifo_alloc(e->sample_fmt, 2, 8192)) || !(o->snd = av_frame_alloc())) {
        r = AVERROR(ENOMEM);
        goto fail;
    }
    o->aenc = e;
    o->ast = st;
    return 0;
fail:
    avcodec_free_context(&e);
    return r;
}

int vv_out_start(VVOut *o) {
    int r;
    if (!(o->fmt->oformat->flags & AVFMT_NOFILE) && (r = avio_open(&o->fmt->pb, o->fmt->url, AVIO_FLAG_WRITE)) < 0) return r;
    if ((r = avformat_write_header(o->fmt, &o->mux)) < 0) return r;
    o->header = 1;
    return unused_option(o->mux);
}

static int drain(VVOut *o, AVCodecContext *e, AVStream *st) {
    for (;;) {
        int r = avcodec_receive_packet(e, o->pkt);
        if (r == AVERROR(EAGAIN) || r == AVERROR_EOF) return 0;
        if (r < 0) return r;
        if (st == o->vst && o->pkt->duration <= 0) o->pkt->duration = av_rescale_q(1, av_inv_q(e->framerate), e->time_base);
        if (e->codec_id == AV_CODEC_ID_DNXHD && e->colorspace == AVCOL_SPC_BT2020_NCL && o->pkt->size > 0x2c && av_packet_make_writable(o->pkt) >= 0) {
            // DNxHR names its matrix in each picture, but this encoder always leaves it at Rec.709.
            o->pkt->data[0x2c] = (uint8_t)((o->pkt->data[0x2c] & ~6) | 2);
        }
        if (st == o->vst && o->take) {
            // The transparency of VP9 travels beside the picture.
            size_t beside = 0;
            const uint8_t *side = av_packet_get_side_data(o->pkt, AV_PKT_DATA_MATROSKA_BLOCKADDITIONAL, &beside);
            o->take(o->user, o->pkt->data, o->pkt->size, side, side ? (int)beside : 0, o->pkt->pts, (o->pkt->flags & AV_PKT_FLAG_KEY) != 0);
            av_packet_unref(o->pkt);
            continue;
        }
        av_packet_rescale_ts(o->pkt, e->time_base, st->time_base);
        o->pkt->stream_index = st->index;
        if ((r = av_interleaved_write_frame(o->fmt, o->pkt)) < 0) return r;
        if (o->fmt->pb && o->fmt->pb->error < 0) return o->fmt->pb->error;
    }
}

// From here on finished pictures go to `take`. The file is never opened.
void vv_out_take(VVOut *o, VVTake take, void *user) {
    o->take = take;
    o->user = user;
}

// Gives the last pictures out of the encoder.
int vv_out_flush(VVOut *o) {
    int r = avcodec_send_frame(o->venc, NULL);
    return r < 0 && r != AVERROR_EOF ? r : drain(o, o->venc, o->vst);
}

// What a player must know before the first picture. Returns its size.
int vv_out_head(const VVOut *o, const uint8_t **data) {
    *data = o->venc ? o->venc->extradata : NULL;
    return *data ? o->venc->extradata_size : 0;
}

// Writes a finished picture that an encoder with the same settings gave out. `place` is its number in the order of decoding.
int vv_out_packet(VVOut *o, const uint8_t *data, int size, const uint8_t *side, int side_size, int64_t pts, int64_t place, int key) {
    int r = av_new_packet(o->pkt, size);
    if (r < 0) return r;
    memcpy(o->pkt->data, data, (size_t)size);
    if (side_size > 0) {
        uint8_t *to = av_packet_new_side_data(o->pkt, AV_PKT_DATA_MATROSKA_BLOCKADDITIONAL, (size_t)side_size);
        if (!to) {
            av_packet_unref(o->pkt);
            return AVERROR(ENOMEM);
        }
        memcpy(to, side, (size_t)side_size);
    }
    o->fed = 1;
    o->pkt->pts = pts;
    // As one encoder would count over the whole film. A very short part counts from another start by itself.
    o->pkt->dts = place - o->venc->has_b_frames;
    o->pkt->duration = av_rescale_q(1, av_inv_q(o->venc->framerate), o->venc->time_base);
    if (key) o->pkt->flags |= AV_PKT_FLAG_KEY;
    av_packet_rescale_ts(o->pkt, o->venc->time_base, o->vst->time_base);
    o->pkt->stream_index = o->vst->index;
    if ((r = av_interleaved_write_frame(o->fmt, o->pkt)) < 0) return r;
    return o->fmt->pb && o->fmt->pb->error < 0 ? o->fmt->pb->error : 0;
}

// Gives the picture to fill next.
int vv_out_picture(VVOut *o, VVPic *p) {
    int r;
    if (!o->pic && !(o->pic = av_frame_alloc())) return AVERROR(ENOMEM);
    if (!o->pic->buf[0] || !av_frame_is_writable(o->pic)) {
        av_frame_unref(o->pic);
        o->pic->format = o->venc->pix_fmt;
        o->pic->width = o->venc->width;
        o->pic->height = o->venc->height;
        if ((r = av_frame_get_buffer(o->pic, 0)) < 0) return r;
    }
    o->pic->color_range = o->venc->color_range;
    o->pic->colorspace = o->venc->colorspace;
    o->pic->color_trc = o->venc->color_trc;
    o->pic->color_primaries = o->venc->color_primaries;
    o->pic->chroma_location = o->venc->chroma_sample_location;
    o->pic->sample_aspect_ratio = o->venc->sample_aspect_ratio;
    vv_frame_pic(NULL, o->pic, p);
    return 0;
}

static int send_picture(VVOut *o, AVFrame *f, int64_t pts) {
    int r;
    if (o->last_pts != AV_NOPTS_VALUE && pts <= o->last_pts) pts = o->last_pts + 1;
    f->pts = o->last_pts = pts;
    f->pict_type = AV_PICTURE_TYPE_NONE;
    if ((r = avcodec_send_frame(o->venc, f)) < 0) return r;
    return drain(o, o->venc, o->vst);
}

int vv_out_send(VVOut *o, int64_t pts) { return send_picture(o, o->pic, pts); }

// Sends a decoded or scaled picture straight to the encoder.
int vv_out_send_frame(VVOut *o, const AVFrame *f, int64_t pts) {
    AVFrame *c = av_frame_clone(f);
    int r;
    if (!c) return AVERROR(ENOMEM);
    c->color_range = o->venc->color_range;
    c->colorspace = o->venc->colorspace;
    c->color_trc = o->venc->color_trc;
    c->color_primaries = o->venc->color_primaries;
    c->sample_aspect_ratio = o->venc->sample_aspect_ratio;
    c->format = o->venc->pix_fmt;
    r = send_picture(o, c, pts);
    av_frame_free(&c);
    return r;
}

static int encode_sound(VVOut *o, int flush) {
    AVCodecContext *e = o->aenc;
    const int whole = e->frame_size > 0 ? e->frame_size : 1024;
    int have;
    while ((have = av_audio_fifo_size(o->fifo)) >= whole || (flush && have > 0)) {
        AVFrame *f = o->snd;
        int r, n = FFMIN(have, whole);
        av_frame_unref(f);
        f->format = e->sample_fmt;
        f->sample_rate = e->sample_rate;
        f->nb_samples = n;
        av_channel_layout_copy(&f->ch_layout, &e->ch_layout);
        if ((r = av_frame_get_buffer(f, 0)) < 0) return r;
        if (av_audio_fifo_read(o->fifo, (void **)f->extended_data, n) < n) return AVERROR_UNKNOWN;
        f->pts = o->samples_out;
        o->samples_out += n;
        if ((r = avcodec_send_frame(e, f)) < 0) return r;
        if ((r = drain(o, e, o->ast)) < 0) return r;
    }
    return 0;
}

static int queue_sound(VVOut *o, const float *samples, int n, int64_t limit) {
    uint8_t **buf = NULL;
    int line = 0, r, room = swr_get_out_samples(o->swr, n) + 64;
    const uint8_t *in[1];
    in[0] = (const uint8_t *)samples;
    if ((r = av_samples_alloc_array_and_samples(&buf, &line, 2, room, o->aenc->sample_fmt, 0)) < 0) return r;
    r = swr_convert(o->swr, buf, room, samples ? in : NULL, n);
    if (r > 0 && limit >= 0) {
        int64_t left = limit - o->samples_out - av_audio_fifo_size(o->fifo);
        r = (int)FFMAX(0, FFMIN(r, left));
    }
    if (r > 0) r = av_audio_fifo_write(o->fifo, (void **)buf, r);
    av_freep(&buf[0]);
    av_freep(&buf);
    return r;
}

int vv_out_audio(VVOut *o, const float *samples, int n) {
    int r;
    o->samples_in += n;
    if ((r = queue_sound(o, samples, n, -1)) < 0) return r;
    return encode_sound(o, 0);
}

int64_t vv_out_bytes(const VVOut *o) { return o->fmt && o->fmt->pb ? avio_tell(o->fmt->pb) : 0; }

static int add_chapters(VVOut *o, const double *times, const char *const *titles, int count, double end) {
    if (count <= 0) return 0;
    if (!(o->fmt->chapters = av_calloc((size_t)count, sizeof(*o->fmt->chapters)))) return AVERROR(ENOMEM);
    for (int i = 0; i < count; i++) {
        AVChapter *c = av_mallocz(sizeof(*c));
        double stop = i + 1 < count ? times[i + 1] : FFMAX(end, times[i] + 0.001);
        if (!c) return AVERROR(ENOMEM);
        c->id = i + 1;
        c->time_base = av_make_q(1, 1000);
        c->start = llrint(times[i] * 1000);
        c->end = FFMAX(llrint(stop * 1000), c->start + 1);
        av_dict_set(&c->metadata, "title", titles[i], 0);
        o->fmt->chapters[o->fmt->nb_chapters++] = c;
    }
    return 0;
}

// Chapters go in before the header for formats that store them there. The others take them at the end, when the length is known.
int vv_out_chapters(VVOut *o, const double *times, const char *const *titles, int count, double end) { return add_chapters(o, times, titles, count, end); }

// Brightest pixel and brightest average picture, in nits, for players that adapt HDR10.
void vv_out_light(VVOut *o, int max_cll, int max_fall) {
    size_t size = 0;
    AVContentLightMetadata *l = av_content_light_metadata_alloc(&size);
    AVCodecParameters *p = o->vst->codecpar;
    if (!l) return;
    l->MaxCLL = (unsigned)max_cll;
    l->MaxFALL = (unsigned)max_fall;
    if (!av_packet_side_data_add(&p->coded_side_data, &p->nb_coded_side_data, AV_PKT_DATA_CONTENT_LIGHT_LEVEL, l, size, 0)) av_free(l);
}

int vv_out_finish(VVOut *o, int in_rate) {
    int r;
    if (o->venc && !o->fed && (r = vv_out_flush(o)) < 0) return r;
    if (o->aenc) {
        int64_t total = av_rescale_rnd(o->samples_in, o->aenc->sample_rate, in_rate, AV_ROUND_NEAR_INF);
        if ((r = queue_sound(o, NULL, 0, total)) < 0) return r;
        if ((r = encode_sound(o, 1)) < 0) return r;
        if ((r = avcodec_send_frame(o->aenc, NULL)) < 0 && r != AVERROR_EOF) return r;
        if ((r = drain(o, o->aenc, o->ast)) < 0) return r;
    }
    o->trailer = 1;
    if ((r = av_write_trailer(o->fmt)) < 0) return r;
    if (o->fmt->pb && !(o->fmt->oformat->flags & AVFMT_NOFILE)) {
        avio_flush(o->fmt->pb);
        if (o->fmt->pb->error < 0) return o->fmt->pb->error;
        return avio_closep(&o->fmt->pb);
    }
    return 0;
}

// Opens an encoder at a small size to see whether the machine can run it.
int vv_try_encoder(const char *name, const char *pix_fmt) {
    const AVCodec *c = avcodec_find_encoder_by_name(name);
    AVCodecContext *e;
    int r;
    if (!c) return AVERROR_ENCODER_NOT_FOUND;
    if (!(e = avcodec_alloc_context3(c))) return AVERROR(ENOMEM);
    e->width = 640;
    e->height = 360;
    e->pix_fmt = av_get_pix_fmt(pix_fmt);
    e->time_base = av_make_q(1, 30);
    e->framerate = av_make_q(30, 1);
    e->bit_rate = 2000000;
    r = avcodec_open2(e, c, NULL);
    avcodec_free_context(&e);
    return r;
}

// ---- One picture in memory

int vv_image_new(const char *encoder, const char *pix_fmt, int w, int h, int qscale, int full, int matrix, int transfer, int primaries,
                 AVCodecContext **out, AVFrame **frame, VVPic *p) {
    const AVCodec *c = avcodec_find_encoder_by_name(encoder);
    AVCodecContext *e;
    AVFrame *f = NULL;
    int r;
    *out = NULL;
    *frame = NULL;
    if (!c) return AVERROR_ENCODER_NOT_FOUND;
    if (!(e = avcodec_alloc_context3(c))) return AVERROR(ENOMEM);
    e->width = w;
    e->height = h;
    e->pix_fmt = av_get_pix_fmt(pix_fmt);
    e->time_base = av_make_q(1, 25);
    e->color_range = full ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;
    e->colorspace = matrix;
    e->color_trc = transfer;
    e->color_primaries = primaries;
    if (qscale > 0) {
        e->flags |= AV_CODEC_FLAG_QSCALE;
        e->global_quality = qscale * FF_QP2LAMBDA;
    }
    if ((r = avcodec_open2(e, c, NULL)) < 0) goto fail;
    if (!(f = av_frame_alloc())) {
        r = AVERROR(ENOMEM);
        goto fail;
    }
    f->format = e->pix_fmt;
    f->width = w;
    f->height = h;
    f->color_range = e->color_range;
    f->colorspace = e->colorspace;
    f->color_trc = e->color_trc;
    f->color_primaries = e->color_primaries;
    f->quality = e->global_quality;
    if ((r = av_frame_get_buffer(f, 0)) < 0) goto fail;
    vv_frame_pic(NULL, f, p);
    *out = e;
    *frame = f;
    return 0;
fail:
    av_frame_free(&f);
    avcodec_free_context(&e);
    return r;
}

int vv_image_encode(AVCodecContext *e, AVFrame *f, void (*take)(void *, const uint8_t *, int64_t), void *user) {
    AVPacket *p = av_packet_alloc();
    int r = p ? avcodec_send_frame(e, f) : AVERROR(ENOMEM);
    if (r >= 0) avcodec_send_frame(e, NULL);
    if (r >= 0 && (r = avcodec_receive_packet(e, p)) >= 0) take(user, p->data, p->size);
    av_packet_free(&p);
    return r < 0 ? r : 0;
}

void vv_image_free(AVCodecContext *e, AVFrame *f) {
    av_frame_free(&f);
    avcodec_free_context(&e);
}
