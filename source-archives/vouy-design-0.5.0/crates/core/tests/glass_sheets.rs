//! Pictures of the glass presets to look at:
//! `VOUY_DESIGN_SHOTS=<dir> cargo test -p vouy-design-core --test glass_sheets -- --ignored`

use std::path::Path;
use std::sync::Arc;

use vds_doc::*;
use vds_render::{Viewport, render_page, tiny_skia::Pixmap};
use vouy_design_core::ops::GLASS_PRESETS;

const CELL: f32 = 260.;

struct Sheet {
    doc: Document,
    page: NodeId,
}

fn stop(pos: f32, r: u8, g: u8, b: u8) -> GradientStop {
    GradientStop { pos, color: Color::rgb(r, g, b) }
}

fn paint(kind: PaintKind) -> Paint {
    Paint { kind, opacity: 1., visible: true, blend: BlendMode::Normal }
}

/// A hilly evening with a sun, windows and grain: many sizes of detail, like a photo.
fn photo() -> Vec<u8> {
    let (w, h) = (640u32, 640u32);
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0., 1.));
        let mut c = mix([36., 52., 110.], [250., 160., 110.], v * 1.7);
        let sun = ((u - 0.68).powi(2) + (v - 0.38).powi(2)).sqrt();
        c = mix(c, [255., 236., 190.], (0.13 - sun) * 30.);
        c = mix(c, [255., 190., 130.], (0.4 - sun) * 0.9);
        for (i, (base, tone)) in [(0.52, [122., 84., 120.]), (0.64, [70., 60., 100.]), (0.77, [28., 38., 60.])].into_iter().enumerate() {
            let k = i as f32;
            let ridge = base + 0.05 * (u * (7. + 3. * k) + k * 2.).sin() + 0.02 * (u * (23. + 9. * k) + k).sin() + 0.006 * (u * 90.).sin();
            c = mix(c, tone, (v - ridge) * 300.);
        }
        if v > 0.82 && (x / 9 + y / 11 * 7) % 5 == 0 && x % 9 > 2 && y % 11 > 3 {
            c = [255., 205., 120.];
        }
        let grain = ((x * 7919 + y * 104_729) % 17) as f32 - 8.;
        image::Rgba([c[0] + grain, c[1] + grain, c[2] + grain, 255.].map(|v| v.clamp(0., 255.) as u8))
    });
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

impl Sheet {
    fn new() -> Self {
        let mut doc = Document::new("glass");
        let page = doc.add_page("p");
        doc.get_mut(page).unwrap().kind = NodeKind::Page { background: Color::WHITE };
        doc.images.insert("photo".into(), Arc::new(photo()));
        Self { doc, page }
    }

    fn add(&mut self, parent: NodeId, f: impl FnOnce(NodeId) -> Node) -> NodeId {
        let id = self.doc.alloc_id();
        self.doc.insert(parent, f(id)).unwrap()
    }

    fn text(&mut self, parent: NodeId, r: Rect, s: &str, size: f32, c: Color) -> NodeId {
        let style = TextStyle { font_size: size, font_weight: 700, fills: vec![Paint::solid(c)], ..Default::default() };
        self.add(parent, |id| Node::text(id, r, s, style))
    }

    fn cell(&mut self, x: f32, y: f32, backdrop: usize) -> NodeId {
        let (page, r) = (self.page, Rect::new(x, y, CELL, CELL));
        let square = [Vec2::new(0., 0.), Vec2::new(1., 1.), Vec2::new(-1., 1.)];
        let f = self.add(page, |id| {
            let mut n = Node::frame(id, r);
            n.kind.frame_props_mut().unwrap().clips_content = true;
            n.fills = vec![match backdrop {
                0 | 4 => Paint::solid(Color::WHITE),
                1 => Paint::solid(Color::rgb(12, 12, 14)),
                2 => paint(PaintKind::Image { image_ref: "photo".into(), scale_mode: ImageScaleMode::Fill, props: Default::default() }),
                _ => paint(PaintKind::LinearGradient {
                    handles: square,
                    stops: vec![stop(0., 255, 90, 120), stop(0.35, 255, 180, 60), stop(0.65, 60, 190, 220), stop(1., 110, 70, 240)],
                }),
            }];
            n
        });
        let ink = if backdrop == 1 { Color::rgb(90, 90, 96) } else { Color::rgb(30, 30, 34) };
        if backdrop < 2 {
            for i in 0..9 {
                self.text(f, Rect::new(14., 8. + i as f32 * 28., 260., 24.), "The quick brown fox jumps", 17., ink);
            }
        }
        if backdrop == 4 {
            for i in 0..13 {
                for (r, c) in [(Rect::new(i as f32 * 20., 0., 1.5, CELL), ink), (Rect::new(0., i as f32 * 20., CELL, 1.5), Color::rgb(230, 60, 60))] {
                    self.add(f, |id| {
                        let mut n = Node::rectangle(id, r);
                        n.fills = vec![Paint::solid(c)];
                        n
                    });
                }
            }
        }
        f
    }

    fn glass(&mut self, parent: NodeId, shape: usize, g: &GlassEffect) {
        let c = CELL / 2.;
        let id = match shape {
            0 => self.add(parent, |id| {
                let mut n = Node::rectangle(id, Rect::new(30., 50., 200., 160.));
                n.corner_radii = [36.; 4];
                n
            }),
            1 => self.add(parent, |id| {
                let mut n = Node::rectangle(id, Rect::new(20., c - 36., 220., 72.));
                n.corner_radii = [36.; 4];
                n
            }),
            2 => self.add(parent, |id| Node::ellipse(id, Rect::new(50., 50., 160., 160.))),
            3 => self.add(parent, |id| {
                let mut n = Node::new(id, NodeKind::Star { count: 5, inner_ratio: 0.55 });
                (n.size, n.transform) = (Vec2::new(210., 210.), Affine::translate(25., 25.));
                n.corner_radii = [12.; 4];
                n
            }),
            _ => self.text(parent, Rect::new(14., 60., 240., 140.), "Ag", 150., Color::TRANSPARENT),
        };
        let n = self.doc.get_mut(id).unwrap();
        if shape < 4 {
            n.fills = vec![Paint::solid(Color::WHITE.with_alpha(0.06))];
        }
        n.effects = vec![
            Effect::DropShadow { color: Color::BLACK.with_alpha(0.16), offset: Vec2::new(0., 8.), radius: 24., spread: 0., visible: true, show_behind: false },
            Effect::Glass(g.clone()),
        ];
    }

    fn save(&self, w: f32, h: f32, scale: f32, name: &str) {
        let dir = std::env::var("VOUY_DESIGN_SHOTS").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
        let mut pm = Pixmap::new((w * scale) as u32, (h * scale) as u32).unwrap();
        render_page(&self.doc, self.page, &Viewport { offset: Vec2::ZERO, zoom: scale, dpr: 1. }, &mut pm);
        std::fs::create_dir_all(&dir).unwrap();
        pm.save_png(Path::new(&dir).join(format!("{name}.png"))).unwrap();
    }
}

/// Two shapes apart and touching, merged, over the photo and over text.
fn merged() {
    let mut s = Sheet::new();
    for (col, (backdrop, gap)) in [(2, 0.), (2, 40.), (0, 0.), (3, 0.)].into_iter().enumerate() {
        let f = s.cell(col as f32 * (CELL + 10.), 0., backdrop);
        let union = s.add(f, |id| {
            let mut n = Node::new(id, NodeKind::BooleanOp(BooleanOp::Union));
            (n.size, n.transform) = (Vec2::new(220., 180. + gap), Affine::translate(20., 20.));
            n.fills = vec![Paint::solid(Color::WHITE.with_alpha(0.06))];
            n.effects = vec![Effect::Glass(GLASS_PRESETS[0].glass.clone())];
            n
        });
        s.add(union, |id| Node::ellipse(id, Rect::new(0., 0., 120., 120.)));
        s.add(union, |id| {
            let mut n = Node::rectangle(id, Rect::new(70., 80. + gap, 150., 100.));
            n.corner_radii = [30.; 4];
            n
        });
    }
    s.save((CELL + 10.) * 4., CELL, 1., "merged");
}

#[test]
#[ignore]
fn sheets() {
    let step = CELL + 10.;
    for p in &GLASS_PRESETS {
        let mut s = Sheet::new();
        for backdrop in 0..5 {
            for shape in 0..5 {
                let f = s.cell(shape as f32 * step, backdrop as f32 * step, backdrop);
                s.glass(f, shape, &p.glass);
            }
        }
        s.save(step * 5., step * 5., 1., &p.name.to_lowercase());
    }
    let mut s = Sheet::new();
    for (col, p) in GLASS_PRESETS.iter().enumerate() {
        for (row, (backdrop, shape)) in [(2, 0), (3, 2), (4, 1), (1, 1), (0, 0)].into_iter().enumerate() {
            let f = s.cell(col as f32 * step, row as f32 * step, backdrop);
            s.glass(f, shape, &p.glass);
        }
    }
    s.save(step * GLASS_PRESETS.len() as f32, step * 5., 1., "presets");
    merged();
    let mut s = Sheet::new();
    for (i, (preset, backdrop, shape)) in [(0, 2, 1), (2, 2, 0), (4, 0, 1), (0, 3, 2)].into_iter().enumerate() {
        let f = s.cell((i % 2) as f32 * step, (i / 2) as f32 * step, backdrop);
        s.glass(f, shape, &GLASS_PRESETS[preset].glass);
    }
    s.save(step * 2., step * 2., 3., "detail");

    // Stacked, turned, small, in a translucent group, and blurs that grow.
    let mut s = Sheet::new();
    let look = |i: usize| vec![Effect::Glass(GLASS_PRESETS[i].glass.clone())];
    let f = s.cell(0., 0., 2);
    for (r, turn, preset) in [(Rect::new(30., 40., 150., 110.), 0., 0), (Rect::new(90., 100., 140., 110.), 0., 2), (Rect::new(170., 10., 70., 70.), 0.5, 4)] {
        let id = s.add(f, |id| {
            let mut n = Node::rectangle(id, r);
            n.transform = Affine::translate(r.x, r.y) * Affine::rotate(turn);
            (n.corner_radii, n.effects, n.fills) = ([24.; 4], look(preset), vec![]);
            n
        });
        assert!(s.doc.get(id).is_some());
    }
    let f = s.cell(step, 0., 3);
    let group = s.add(f, |id| {
        let mut n = Node::frame(id, Rect::new(20., 20., 220., 100.));
        (n.opacity, n.fills, n.corner_radii) = (0.6, vec![Paint::solid(Color::rgb(20, 20, 60).with_alpha(0.5))], [20.; 4]);
        n.kind.frame_props_mut().unwrap().clips_content = true;
        n
    });
    for (parent, r, preset) in [
        (group, Rect::new(120., 30., 140., 100.), 2),
        (f, Rect::new(30., 150., 24., 24.), 0),
        (f, Rect::new(70., 150., 48., 24.), 3),
        (f, Rect::new(30., 190., 200., 40.), 1),
    ] {
        s.add(parent, |id| {
            let mut n = Node::rectangle(id, r);
            (n.corner_radii, n.effects, n.fills) = ([12.; 4], look(preset), vec![]);
            n
        });
    }
    let f = s.cell(0., step, 0);
    s.add(f, |id| {
        let mut n = Node::rectangle(id, Rect::new(0., 0., CELL, CELL));
        n.fills.clear();
        n.effects = vec![Effect::BackgroundBlur { radius: 24., visible: true, progressive: Some(ProgressiveBlur::DOWN) }];
        n
    });
    let f = s.cell(step, step, 2);
    let diagonal = ProgressiveBlur { start: Vec2::new(0.3, 0.3), end: Vec2::new(1., 1.), start_radius: 0. };
    s.doc.get_mut(f).unwrap().effects = vec![Effect::LayerBlur { radius: 40., visible: true, progressive: Some(diagonal) }];
    s.save(step * 2., step * 2., 2., "scenes");
    let dir = std::env::var("VOUY_DESIGN_SHOTS").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
    for (i, id) in s.doc.get(s.page).unwrap().children.clone().into_iter().enumerate() {
        std::fs::write(Path::new(&dir).join(format!("scene{i}.svg")), vds_export::export_svg(&s.doc, id, &Default::default())).unwrap();
    }
}
