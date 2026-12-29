//! End marks, side widths, smoothed corners and placed pictures: the exported
//! SVG drawn by resvg looks like the layer drawn by `vds_render`.

use std::sync::Arc;

use vds_doc::*;
use vds_export::{export_svg, SvgOptions};

const BLACK: Color = Color::BLACK;

/// A frame of 100 by 100 with one layer in it.
fn framed(kind: NodeKind, f: impl FnOnce(&mut Node)) -> (Document, NodeId) {
    let mut d = Document::new("t");
    let page = d.add_page("p");
    let id = d.alloc_id();
    let mut frame = Node::frame(id, Rect::new(0.0, 0.0, 100.0, 100.0));
    frame.fills = vec![Paint::solid(Color::WHITE)];
    let frame = d.insert(page, frame).unwrap();
    let mut n = Node::new(d.alloc_id(), kind);
    n.transform = Affine::translate(20.0, 30.0);
    n.size = Vec2::new(60.0, 40.0);
    f(&mut n);
    d.insert(frame, n).unwrap();
    (d, frame)
}

fn off(d: &Document, root: NodeId, change: impl Fn(String) -> String) -> usize {
    let svg = change(export_svg(d, root, &SvgOptions { outline_text: false }));
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).unwrap();
    let mut theirs = tiny_skia::Pixmap::new(100, 100).unwrap();
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut theirs.as_mut());
    let ours = vds_render::render_node(d, root, 1.0).unwrap();
    assert_eq!((ours.width(), ours.height()), (100, 100));
    ours.data().chunks(4).zip(theirs.data().chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 48)).count()
}

fn stroke(n: &mut Node, weight: f32, align: StrokeAlign) {
    n.fills.clear();
    n.stroke = Stroke { paints: vec![Paint::solid(BLACK)], weight, align, miter_limit: 4.0, ..Default::default() };
}

#[test]
fn end_marks() {
    for end in StrokeEnd::ALL {
        for opacity in [1.0, 0.5] {
            let (d, root) = framed(NodeKind::Line, |n| {
                n.size.y = 0.0;
                stroke(n, 4.0, StrokeAlign::Center);
                n.stroke.paints[0].opacity = opacity;
                (n.stroke.start, n.stroke.end) = (StrokeEnd::Circle, end);
            });
            let off = off(&d, root, |s| s);
            assert!(off <= 6, "{end:?} {off}");
        }
    }
}

#[test]
fn side_widths_and_smooth_corners() {
    for align in [StrokeAlign::Inside, StrokeAlign::Center, StrokeAlign::Outside] {
        let (d, root) = framed(NodeKind::Rectangle, |n| {
            stroke(n, 1.0, align);
            n.stroke.side_weights = Some([2.0, 0.0, 8.0, 4.0]);
        });
        let off = off(&d, root, |s| s);
        assert!(off <= 6, "{align:?} {off}");
    }
    for kind in [NodeKind::Rectangle, NodeKind::Star { count: 5, inner_ratio: 0.5 }, NodeKind::Polygon { count: 6 }] {
        let (d, root) = framed(kind.clone(), |n| {
            stroke(n, 3.0, StrokeAlign::Inside);
            n.fills = vec![Paint::solid(Color::rgb(0, 120, 250))];
            n.corner_radii = [14.0; 4];
            n.corner_smoothing = 0.8;
        });
        let off = off(&d, root, |s| s);
        assert!(off <= 6, "{kind:?} {off}");
    }
}

/// resvg here has no picture decoder, so the picture is swapped for the four rectangles it shows.
#[test]
fn placed_pictures() {
    let colors = [[255, 0, 0], [0, 160, 0], [0, 0, 255], [240, 200, 0]];
    let quarter = |x: u32, y: u32| colors[(x / 20 + 2 * (y / 10)) as usize];
    let mut pm = tiny_skia::Pixmap::new(40, 20).unwrap();
    for (i, p) in pm.pixels_mut().iter_mut().enumerate() {
        let [r, g, b] = quarter(i as u32 % 40, i as u32 / 40);
        *p = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
    }
    let rects: String = (0..4)
        .map(|i| {
            let [r, g, b] = colors[i];
            format!("<rect x=\"{}\" y=\"{}\" width=\"20\" height=\"10\" fill=\"rgb({r},{g},{b})\"/>", 20 * (i % 2), 10 * (i / 2))
        })
        .collect();
    let swap = |svg: String| {
        let (from, to) = (svg.find("<image").unwrap(), svg.find("<image").unwrap());
        let to = to + svg[to..].find("/>").unwrap() + 2;
        let tag = &svg[from..to];
        let id = tag.split(" id=\"").nth(1).unwrap().split('"').next().unwrap();
        format!("{}<g id=\"{id}\">{rects}</g>{}", &svg[..from], &svg[to..])
    };
    let bytes = Arc::new(pm.encode_png().unwrap());
    for turns in 0..4 {
        for (mode, props) in [
            (ImageScaleMode::Fill, ImageProps::default()),
            (ImageScaleMode::Fit, ImageProps::default()),
            (ImageScaleMode::Tile, ImageProps { tile_scale: 0.8, ..Default::default() }),
            (ImageScaleMode::Crop, ImageProps { crop: Some(Rect::new(0.25, -0.2, 0.5, 0.9)), ..Default::default() }),
        ] {
            let (mut d, root) = framed(NodeKind::Rectangle, |n| {
                let kind = PaintKind::Image { image_ref: "p".into(), scale_mode: mode, props: ImageProps { turns, ..props } };
                n.fills = vec![Paint { kind, ..Paint::solid(BLACK) }];
            });
            d.images.insert("p".into(), bytes.clone());
            let off = off(&d, root, swap);
            // the renderer blends neighbouring pixels, which shows at the seams of large ones
            assert!(off < 300, "{mode:?} {turns} {off}");
        }
    }
}

#[test]
fn gradients_fill_the_whole_shape() {
    let stops = |a: f32| vec![GradientStop { pos: 0.0, color: Color::WHITE.with_alpha(a) }, GradientStop { pos: 1.0, color: Color::rgb(0, 0, 255).with_alpha(a) }];
    let short = [Vec2::new(0.5, 0.5), Vec2::new(0.6, 0.5), Vec2::new(0.5, 0.6)];
    let wide = [Vec2::new(0.5, 0.5), Vec2::new(1.0, 0.5), Vec2::new(0.5, 1.0)];
    for handles in [wide, short] {
        for a in [1.0, 0.5] {
            for diamond in [true, false] {
                let kind = if diamond { PaintKind::DiamondGradient { handles, stops: stops(a) } } else { PaintKind::AngularGradient { handles, stops: stops(a) } };
                let (d, root) = framed(NodeKind::Rectangle, |n| n.fills = vec![Paint { kind: kind.clone(), ..Paint::solid(Color::WHITE) }]);
                let count = off(&d, root, |s| s);
                assert!(count < 400, "diamond {diamond}, alpha {a}: {count} pixels differ");
            }
        }
    }
}
