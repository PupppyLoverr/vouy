//! The numbers of the table in section 3.3 of `docs/design.md`, held against [`regions`].

use gpui::px;

use crate::frame::{FrameState, Rect, Regions, regions};
use crate::theme::{SizeChoice, Sizes};

/// The film of the pictures: 1920 x 804, which the design calls 2.39 to 1.
const CINEMA: f32 = 1920. / 804.;
const WIDE: f32 = 16. / 9.;
const SQUARE: f32 = 1.;
const TALL: f32 = 9. / 16.;

const WINDOWS: [(f32, f32); 4] = [(1680., 1050.), (1366., 768.), (1280., 800.), (1024., 640.)];

fn rest() -> FrameState {
    FrameState::default()
}

fn at(w: (f32, f32), shape: f32, state: FrameState) -> Regions {
    regions(w.0, w.1, shape, &state)
}

fn large(w: (f32, f32)) -> FrameState {
    let z = Sizes::fit(SizeChoice::ByWindow, px(w.0), px(w.1));
    FrameState { timeline: Some(z.h_timeline_min.into()), left: false, right: false, ..rest() }
}

fn tall(w: (f32, f32)) -> FrameState {
    let z = Sizes::fit(SizeChoice::ByWindow, px(w.0), px(w.1));
    FrameState { timeline: Some(z.h_timeline_tall.into()), ..rest() }
}

/// Width, height, left and upper edge, as the table of 3.3 writes a picture.
fn whxy(r: Rect) -> [f32; 4] {
    [r.w, r.h, r.x, r.y]
}

#[test]
fn the_set_of_sizes_and_the_fixed_heights() {
    let want = [(false, [44., 40., 58., 48.]), (true, [40., 36., 52., 44.]), (true, [40., 36., 52., 44.]), (true, [40., 36., 52., 44.])];
    for (w, (small, heights)) in WINDOWS.into_iter().zip(want) {
        let r = at(w, CINEMA, rest());
        assert_eq!(r.small, small, "{w:?}");
        assert_eq!([r.top.h, r.time_row.h, r.strip.h, r.bottom.h], heights, "{w:?}");
        assert_eq!((r.top.w, r.strip.w, r.timeline.w, r.bottom.w), (w.0, w.0, w.0, w.0), "{w:?}");
    }
}

#[test]
fn the_setting_size_fixes_the_set() {
    let roomy = regions(1280., 800., CINEMA, &FrameState { size: SizeChoice::Roomy, ..rest() });
    let compact = regions(1680., 1050., CINEMA, &FrameState { size: SizeChoice::Compact, ..rest() });
    assert!(!roomy.small && roomy.top.h == 44.);
    assert!(compact.small && compact.top.h == 40.);
}

#[test]
fn the_timeline_at_rest_and_where_the_rows_begin() {
    let want = [(372., 528., [532., 572., 630., 1002.]), (292., 340., [344., 380., 432., 724.]), (292., 372., [376., 412., 464., 756.]), (262., 242., [246., 282., 334., 596.])];
    for (w, (lane, stage, ys)) in WINDOWS.into_iter().zip(want) {
        let r = at(w, CINEMA, rest());
        assert_eq!((r.timeline_rest, r.timeline.h), (lane, lane), "{w:?}");
        assert_eq!(r.strip.y - r.top.h, stage, "{w:?}");
        assert_eq!([r.time_row.y, r.strip.y, r.timeline.y, r.bottom.y], ys, "{w:?}");
        assert_eq!(r.timeline.bottom(), r.bottom.y, "{w:?}");
    }
}

#[test]
fn a_cinema_film_at_rest() {
    let want = [(224., [1144., 479., 268., 53.]), (291., [712., 298., 327., 46.]), (210., [788., 330., 246., 46.]), (237., [478., 200., 273., 46.])];
    for (w, (side, picture)) in WINDOWS.into_iter().zip(want) {
        let r = at(w, CINEMA, rest());
        assert_eq!(r.side, side, "{w:?}");
        assert_eq!(whxy(r.picture), picture, "{w:?}");
        assert_eq!((r.left.unwrap().w, r.right.unwrap().w), (side, side), "{w:?}");
    }
}

#[test]
fn a_wide_film_at_rest() {
    let want = [(320., [853., 480., 414., 52.]), (320., [530., 298., 418., 46.]), (310., [587., 330., 346., 46.]), (298., [356., 200., 334., 46.])];
    for (w, (side, picture)) in WINDOWS.into_iter().zip(want) {
        let r = at(w, WIDE, rest());
        assert_eq!((r.side, whxy(r.picture)), (side, picture), "{w:?}");
    }
}

#[test]
fn a_square_film_at_rest() {
    let want = [[480., 480., 600., 52.], [298., 298., 534., 46.], [330., 330., 475., 46.], [200., 200., 412., 46.]];
    for (w, picture) in WINDOWS.into_iter().zip(want) {
        let r = at(w, SQUARE, rest());
        assert_eq!((r.side, whxy(r.picture)), (320., picture), "{w:?}");
    }
}

#[test]
fn the_two_frames_of_a_trim() {
    let want = [[568., 238., 268., 294.], [353., 148., 327., 196.], [391., 164., 246., 212.], [236., 99., 273., 147.]];
    for (w, left) in WINDOWS.into_iter().zip(want) {
        let r = at(w, CINEMA, FrameState { two: true, ..rest() });
        let [a, b] = r.two.unwrap();
        assert_eq!(whxy(a.frame), left, "{w:?}");
        assert_eq!((b.frame.w, b.frame.h, b.frame.y), (a.frame.w, a.frame.h, a.frame.y), "{w:?}");
        let gap = if r.small { 6. } else { 8. };
        assert_eq!(b.frame.x, a.frame.right() + gap, "{w:?}");
        // Name line, source line, frame, time row: nothing between them.
        assert_eq!((a.name.bottom(), a.source.bottom(), a.frame.bottom()), (a.source.y, a.frame.y, r.time_row.y), "{w:?}");
        assert_eq!((a.name.h, a.source.h), if r.small { (24., 22.) } else { (30., 28.) }, "{w:?}");
        assert!(a.name.y >= r.picture_box.y, "{w:?}");
    }
}

#[test]
fn the_timeline_at_its_tall_height() {
    let want = [(420., 224., [1032., 432., 324., 52.]), (356., 291., [559., 234., 403., 46.]), (356., 210., [635., 266., 322., 46.])];
    for (w, (lane, side, picture)) in WINDOWS.into_iter().zip(want) {
        let r = at(w, CINEMA, tall(w));
        assert_eq!(r.timeline.h, lane, "{w:?}");
        assert_eq!((r.side, r.left.unwrap().w, r.right.unwrap().w), (side, side, side), "{w:?}: the sides stay");
        assert_eq!(whxy(r.picture), picture, "{w:?}");
        assert_eq!(r.time_row.w, at(w, CINEMA, rest()).time_row.w, "{w:?}: the time row keeps its width");
    }
}

#[test]
fn the_least_window_keeps_the_picture_200_high() {
    let w = WINDOWS[3];
    let r = at(w, CINEMA, tall(w));
    assert_eq!((r.timeline_most, r.timeline.h), (262., 262.));
    assert_eq!(whxy(r.picture), [478., 200., 273., 46.]);
    let low = at(w, CINEMA, FrameState { timeline: Some(10.), ..rest() });
    assert_eq!(low.timeline.h, 228.);
}

#[test]
fn the_large_picture() {
    let want = [
        (260., [1414., 592., 133., 52.], [1052., 592., 314., 52.], [780., 327., 56., 317.]),
        (228., [864., 362., 251., 46.], [644., 362., 361., 46.], [628., 263., 52., 145.]),
        (228., [941., 394., 170., 46.], [700., 394., 290., 46.], [585., 245., 52., 195.]),
        (228., [559., 234., 232., 46.], [416., 234., 304., 46.], [449., 188., 60., 92.]),
    ];
    for (w, (lane, cinema, wide, trim)) in WINDOWS.into_iter().zip(want) {
        let r = at(w, CINEMA, large(w));
        assert_eq!(r.timeline.h, lane, "{w:?}");
        assert_eq!(whxy(r.picture), cinema, "{w:?}");
        assert_eq!((r.left, r.right), (None, None), "{w:?}");
        let margin = if r.small { 16. } else { 20. };
        assert_eq!((r.picture_box.x, r.picture_box.right()), (margin + 36., w.0 - margin - 36.), "{w:?}");
        assert_eq!(whxy(r.open_left.unwrap()), [28., 28., margin, r.top.h + if r.small { 6. } else { 8. }], "{w:?}");
        assert_eq!(r.open_right.unwrap().right(), w.0 - margin, "{w:?}");
        assert_eq!(whxy(at(w, WIDE, large(w)).picture), wide, "{w:?}");
        let two = at(w, CINEMA, FrameState { two: true, ..large(w) }).two.unwrap();
        assert_eq!(whxy(two[0].frame), trim, "{w:?}");
    }
}

#[test]
fn a_pinned_side_stays_in_the_large_picture() {
    let w = WINDOWS[0];
    let r = at(w, CINEMA, FrameState { right: true, ..large(w) });
    assert_eq!(r.right.unwrap().w, 224.);
    assert_eq!((r.picture_box.x, r.picture_box.right()), (56., 1680. - 268.));
    assert!(r.open_right.is_none() && r.open_left.is_some());
}

#[test]
fn a_film_that_is_taller_than_wide() {
    let want = [([512., 910., 900., 52.], 856., 224., 338.), ([361., 642., 769., 46.], 733., 200., 262.), ([379., 674., 665., 46.], 629., 200., 262.), ([289., 514., 499., 46.], 463., 200., 262.)];
    for (w, (picture, block, side, lane)) in WINDOWS.into_iter().zip(want) {
        let r = at(w, TALL, rest());
        assert!(r.tall, "{w:?}");
        assert_eq!(whxy(r.picture), picture, "{w:?}");
        let (left, right) = (r.left.unwrap(), r.right.unwrap());
        assert_eq!((left.w, r.strip.w, r.timeline.w), (block, block, block), "{w:?}");
        assert_eq!((right.w, right.right()), (side, w.0 - if r.small { 16. } else { 20. }), "{w:?}");
        assert_eq!(r.picture.right() + if r.small { 20. } else { 24. }, right.x, "{w:?}");
        // The time row is under the picture, as wide as it, directly above the bottom line.
        assert_eq!((r.time_row.x, r.time_row.w, r.time_row.y, r.time_row.bottom()), (r.picture.x, r.picture.w, r.picture.bottom(), r.bottom.y), "{w:?}");
        // The left block from top to bottom: the side, the strip, the timeline.
        assert_eq!((r.timeline.h, r.timeline.bottom(), r.strip.bottom()), (lane, r.bottom.y, r.timeline.y), "{w:?}");
        assert_eq!(left.bottom() + if r.small { 6. } else { 10. }, r.strip.y, "{w:?}");
    }
}

#[test]
fn a_tool_in_a_tall_film_gets_the_width_it_needs() {
    for (w, beside) in WINDOWS.into_iter().zip([true, false, false, false]) {
        let r = at(w, TALL, FrameState { tool: true, ..rest() });
        assert_eq!(r.tall, beside, "{w:?}");
        assert!(r.timeline.w >= 800., "{w:?}: {}", r.timeline.w);
        assert!(r.picture.h >= 160. && r.picture.w < r.picture.h, "{w:?}");
        assert!(at(w, TALL, rest()).tall, "with the timeline the picture is large again");
    }
}

#[test]
fn a_tall_film_with_its_sides_closed() {
    let r = at(WINDOWS[0], TALL, FrameState { left: false, right: false, ..rest() });
    assert_eq!(r.picture.right(), 1680. - 20. - 36.);
    assert_eq!((r.left, r.right), (None, None));
    // The room of the left side goes to the timeline.
    assert_eq!((r.strip.y, r.timeline.y, r.timeline.bottom()), (52., 110., 1002.));
    assert_eq!((r.strip.x, r.open_left.unwrap().x), (56., 20.));
}

#[test]
fn the_sides_begin_and_end_as_the_sums_say() {
    for w in WINDOWS {
        let r = at(w, CINEMA, rest());
        let (pad, end, margin, gap) = if r.small { (6., 6., 16., 20.) } else { (8., 10., 20., 24.) };
        let (left, right) = (r.left.unwrap(), r.right.unwrap());
        assert_eq!((left.x, left.y, left.bottom()), (margin, r.top.h + pad, r.strip.y - end), "{w:?}");
        assert_eq!((right.right(), right.y, right.h), (w.0 - margin, left.y, left.h), "{w:?}");
        assert_eq!((r.picture_box.x, r.picture_box.right()), (left.right() + gap, right.x - gap), "{w:?}");
        assert_eq!((r.time_row.x, r.time_row.w), (r.picture_box.x, r.picture_box.w), "{w:?}");
        assert_eq!(r.picture.bottom(), r.time_row.y, "{w:?}: the picture stands on the time row");
        assert_eq!(r.between(), Rect::new(0., r.top.h, w.0, w.1 - r.top.h - r.bottom.h), "{w:?}");
    }
}

#[test]
fn a_closed_side_gives_its_room_to_the_picture() {
    let w = WINDOWS[0];
    let r = at(w, CINEMA, FrameState { left: false, ..rest() });
    assert_eq!((r.picture_box.x, r.picture_box.right()), (56., 1680. - 268.));
    assert_eq!(whxy(r.picture), [1146., 480., 161., 52.]);
    assert_eq!(r.side, 224.);
}

#[test]
fn every_shape_and_window_gives_whole_pixels_inside_the_window() {
    for w in WINDOWS {
        for shape in [CINEMA, WIDE, SQUARE, TALL, 4. / 5., 0.3, 4.] {
            for (left, right, two) in [(true, true, false), (false, true, true), (true, false, false), (false, false, true)] {
                let r = at(w, shape, FrameState { left, right, two, ..rest() });
                let mut all = vec![r.top, r.picture_box, r.picture, r.time_row, r.strip, r.timeline, r.bottom];
                all.extend([r.left, r.right, r.open_left, r.open_right].into_iter().flatten());
                all.extend(r.two.into_iter().flatten().flat_map(|t| [t.name, t.source, t.frame]));
                for q in all {
                    assert!([q.x, q.y, q.w, q.h].iter().all(|v| v.fract() == 0.), "{w:?} {shape}: {q:?}");
                    assert!(q.x >= 0. && q.y >= 0. && q.w > 0. && q.h > 0. && q.right() <= w.0 && q.bottom() <= w.1, "{w:?} {shape}: {q:?}");
                }
            }
        }
    }
}
