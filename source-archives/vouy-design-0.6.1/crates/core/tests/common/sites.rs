//! Two websites drawn with the methods of the editor: a page for a product, and a portfolio.
//! The product page follows variables and auto layout. The portfolio has frames without it, and a page for phones.

use vouy_design_core::Editor;
use vouy_design_core::doc::{
    AutoLayout, Color, Effect, GradientStop, ImageProps, ImageScaleMode, LayoutAlign, LayoutDirection, LineHeight, Node, NodeId, NodeKind, Paint, PaintKind,
    Rect, SiteHover, SiteNarrow, SitePage, SiteReveal, SiteSettings, Sizing, TextAlignH, TextAutoResize, VariableKind, VariableValue, Vec2,
};
use vouy_design_core::ops::prototype::ScrollPosition;
use vouy_design_core::site::{SiteChange, SiteLink};

fn color(hex: &str) -> Color {
    Color::from_hex(hex).unwrap()
}

/// Down or across, the space between, the padding, and how things stand across and along.
type Row = (bool, f32, [f32; 4], LayoutAlign, LayoutAlign);
const DOWN: bool = false;
const ACROSS: bool = true;
use LayoutAlign::{Center, End, SpaceBetween, Start};

struct Pen<'a> {
    e: &'a mut Editor,
}

impl Pen<'_> {
    /// A frame with auto layout. A width of 0 hugs what is in it, a negative one fills the row.
    fn stack(&mut self, parent: NodeId, name: &str, w: f32, row: Row, fill: &str) -> NodeId {
        let mut n = Node::frame(NodeId(0), Rect::new(0., 0., w.abs().max(100.), 100.));
        n.name = name.into();
        n.fills = (!fill.is_empty()).then(|| Paint::solid(color(fill))).into_iter().collect();
        let id = self.e.insert(n, parent, None).unwrap();
        let width = if w > 0. { Sizing::Fixed } else { Sizing::Hug };
        let auto = AutoLayout {
            direction: if row.0 { LayoutDirection::Horizontal } else { LayoutDirection::Vertical },
            item_spacing: row.1,
            padding: row.2,
            counter_align: row.3,
            primary_align: row.4,
            primary_sizing: if row.0 { width } else { Sizing::Hug },
            counter_sizing: if row.0 { Sizing::Hug } else { width },
            ..Default::default()
        };
        self.e.set_auto_layout(id, Some(auto)).unwrap();
        if w < 0. {
            self.e.set_sizing(&[id], Some(Sizing::Fill), None).unwrap();
        }
        id
    }

    fn round(&mut self, id: NodeId, r: f32) -> NodeId {
        self.e.edit_nodes(&[id], |n| n.corner_radii = [r; 4]).unwrap();
        id
    }

    /// Text that is as wide as it is long, or fills its row when `wide`.
    fn text(&mut self, parent: NodeId, name: &str, s: &str, (size, weight, line): (f32, u16, f32), hex: &str, wide: bool) -> NodeId {
        let id = self.e.insert(Node::text(NodeId(0), Rect::new(0., 0., 10., 10.), s, Default::default()), parent, None).unwrap();
        self.e.rename(id, name).unwrap();
        self.e
            .edit_nodes(&[id], |n| {
                if let NodeKind::Text(t) = &mut n.kind {
                    (t.style.font_size, t.style.font_weight, t.style.line_height) = (size, weight, LineHeight::Pixels(line));
                    t.style.letter_spacing = if size > 30. { size * -0.022 } else { 0. };
                    t.style.fills = vec![Paint::solid(color(hex))];
                    t.auto_resize = if wide { TextAutoResize::Height } else { TextAutoResize::WidthAndHeight };
                }
            })
            .unwrap();
        let in_row = self.e.node(parent).unwrap().kind.frame_props().is_some_and(|f| f.auto_layout.is_some());
        if wide && in_row {
            self.e.set_sizing(&[id], Some(Sizing::Fill), None).unwrap();
        }
        id
    }

    fn centered(&mut self, id: NodeId) {
        self.e
            .edit_nodes(&[id], |n| {
                if let NodeKind::Text(t) = &mut n.kind {
                    t.style.align_h = TextAlignH::Center;
                }
            })
            .unwrap();
    }

    fn button(&mut self, parent: NodeId, label: &str, fill: &str, ink: &str) -> NodeId {
        let b = self.stack(parent, "Button", 0., (ACROSS, 8., [14., 24., 14., 24.], Center, Center), fill);
        self.round(b, 24.);
        self.text(b, "Label", label, (16., 500, 20.), ink, false);
        self.e.change_site(&[b], &SiteChange { hover: Some(SiteHover::Dim), press: Some(true), ..Default::default() }).unwrap();
        b
    }

    fn photo(&mut self, parent: NodeId, name: &str, bytes: Vec<u8>, w: f32, h: f32, r: f32) -> NodeId {
        let hash = self.e.add_image(bytes).unwrap().hash;
        let mut n = Node::rectangle(NodeId(0), Rect::new(0., 0., w.abs(), h));
        let kind = PaintKind::Image { image_ref: hash, scale_mode: ImageScaleMode::Fill, props: ImageProps::default() };
        (n.name, n.corner_radii, n.fills) = (name.into(), [r; 4], vec![Paint { kind, ..Paint::solid(Color::WHITE) }]);
        let id = self.e.insert(n, parent, None).unwrap();
        if w < 0. {
            self.e.set_sizing(&[id], Some(Sizing::Fill), None).unwrap();
        }
        id
    }

    fn icon(&mut self, parent: NodeId, path: &str, stroke: &str) -> NodeId {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"32\" height=\"32\" viewBox=\"0 0 32 32\" fill=\"none\" stroke=\"#{stroke}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{path}</svg>"
        );
        self.e.import_svg(&svg, "Icon", parent, Vec2::ZERO).unwrap()
    }

    fn alt(&mut self, id: NodeId, alt: &str) {
        self.e.change_site(&[id], &SiteChange { alt: Some(Some(alt.into())), ..Default::default() }).unwrap();
    }

    fn link(&mut self, id: NodeId, to: SiteLink) {
        self.e.set_site_link(id, Some(to)).unwrap();
    }

    fn change(&mut self, id: NodeId, change: SiteChange) {
        self.e.change_site(&[id], &change).unwrap();
    }
}

/// Hills in front of a sky, as a picture.
fn hills(sky: [&str; 2], hill: [&str; 3]) -> Vec<u8> {
    let mut e = Editor::blank("photo");
    let page = e.page();
    let id = e.insert(Node::frame(NodeId(0), Rect::new(0., 0., 1200., 800.)), page, None).unwrap();
    let stops = vec![GradientStop { pos: 0., color: color(sky[0]) }, GradientStop { pos: 1., color: color(sky[1]) }];
    let handles = [Vec2::new(0.5, 0.), Vec2::new(0.5, 1.), Vec2::new(1., 0.)];
    e.edit_nodes(&[id], |n| n.fills = vec![Paint { kind: PaintKind::LinearGradient { handles, stops: stops.clone() }, ..Paint::solid(Color::WHITE) }]).unwrap();
    let mut paths = String::from("<circle cx=\"860\" cy=\"250\" r=\"84\" fill=\"#fff\" fill-opacity=\"0.85\"/>");
    for (d, fill) in [
        ("M0 520C180 380 330 400 470 470C640 555 760 330 930 350C1060 365 1120 440 1200 470V800H0Z", hill[0]),
        ("M0 640C160 560 300 500 460 560C640 628 780 520 940 520C1070 520 1140 570 1200 590V800H0Z", hill[1]),
        ("M0 740C240 640 420 700 600 690C820 678 980 640 1200 700V800H0Z", hill[2]),
    ] {
        paths.push_str(&format!("<path d=\"{d}\" fill=\"#{fill}\"/>"));
    }
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1200\" height=\"800\" viewBox=\"0 0 1200 800\">{paths}</svg>");
    e.import_svg(&svg, "Hills", id, Vec2::ZERO).unwrap();
    vouy_design_core::tools::render(e.doc, &vouy_design_core::tools::What::Layers(vec![id]), vouy_design_core::tools::Format::Png, 1.).unwrap()
}

const INK: &str = "16201B";
const SOFT: &str = "56635B";
const PAPER: &str = "FBFAF6";
const TINT: &str = "ECEFE6";
const GREEN: &str = "1F6B4A";

/// The page of a bicycle for hills.
pub fn product() -> (Editor, NodeId) {
    let mut e = Editor::blank("Halden");
    let page = e.page();
    let mut p = Pen { e: &mut e };
    let home = p.stack(page, "Halden", 1440., (DOWN, 0., [0.; 4], Start, Start), PAPER);

    let header = p.stack(home, "Header", -1., (ACROSS, 32., [20., 80., 20., 80.], Center, SpaceBetween), PAPER);
    let logo = p.stack(header, "Logo", 0., (ACROSS, 10., [0.; 4], Center, Start), "");
    p.icon(logo, "<path d=\"M4 24L12 10L18 20L22 14L28 24Z\"/>", GREEN);
    p.text(logo, "Name", "Halden", (20., 600, 28.), INK, false);
    let nav = p.stack(header, "Nav", 0., (ACROSS, 32., [0.; 4], Center, Start), "");
    let items: Vec<NodeId> = ["The bike", "Range", "Prices", "Questions"].iter().map(|s| p.text(nav, s, s, (16., 400, 24.), INK, false)).collect();
    p.button(header, "Book a ride", INK, "FFFFFF");

    let hero = p.stack(home, "Hero", -1., (DOWN, 64., [96., 80., 96., 80.], Center, Start), "");
    let words = p.stack(hero, "Words", 860., (DOWN, 28., [0.; 4], Center, Start), "");
    let h = p.text(words, "Title", "The light bike for steep streets", (88., 600, 92.), INK, true);
    p.centered(h);
    let h = p.text(
        words,
        "Lead",
        "Halden weighs 13 kilos and climbs like it weighs nothing. Ride to work without arriving out of breath.",
        (22., 400, 34.),
        SOFT,
        true,
    );
    p.centered(h);
    let actions = p.stack(words, "Actions", 0., (ACROSS, 16., [8., 0., 0., 0.], Center, Start), "");
    p.button(actions, "Book a ride", GREEN, "FFFFFF");
    let more = p.button(actions, "See the bike", TINT, INK);
    let picture = p.stack(hero, "Picture", -1., (DOWN, 0., [320., 40., 40., 40.], Start, Start), "");
    let photo = hills(["BFD9E6", "F6E7CF"], ["8FB3A0", "4E8468", "1F4D3A"]);
    let hash = p.e.add_image(photo.clone()).unwrap().hash;
    let kind = PaintKind::Image { image_ref: hash, scale_mode: ImageScaleMode::Fill, props: ImageProps::default() };
    p.e.edit_nodes(&[picture], |n| n.fills = vec![Paint { kind: kind.clone(), ..Paint::solid(Color::WHITE) }]).unwrap();
    p.round(picture, 32.);
    let glass = p.stack(picture, "Glass", 0., (ACROSS, 40., [24., 32., 24., 32.], Center, Start), "FFFFFF");
    p.round(glass, 24.);
    p.e.edit_nodes(&[glass], |n| {
        n.fills = vec![Paint::solid(Color::WHITE.with_alpha(0.55))];
        n.effects = vec![Effect::BackgroundBlur { radius: 24., visible: true, progressive: None }];
    })
    .unwrap();
    for (a, b) in [("13 kg", "with the battery"), ("120 km", "on one charge"), ("38 min", "to charge half")] {
        let one = p.stack(glass, "Fact", 0., (DOWN, 2., [0.; 4], Start, Start), "");
        p.text(one, "Number", a, (28., 600, 34.), INK, false);
        p.text(one, "Label", b, (15., 400, 22.), INK, false);
    }

    let band = p.stack(home, "Cities", -1., (ACROSS, 72., [28., 0., 28., 0.], Center, Start), TINT);
    for city in ["Oslo", "Porto", "Lausanne", "Bristol", "Trieste", "Bergen", "Lisbon", "Stuttgart", "Edinburgh"] {
        p.text(band, city, city, (24., 500, 32.), SOFT, false);
    }
    p.e.edit_nodes(&[band], |n| n.kind.frame_props_mut().unwrap().clips_content = true).unwrap();
    p.change(band, SiteChange { marquee: Some(40.), ..Default::default() });

    let bike = p.stack(home, "The bike", -1., (DOWN, 56., [128., 80., 128., 80.], Start, Start), "");
    p.text(bike, "Title", "Made for the way up", (52., 600, 60.), INK, true);
    let cards = p.stack(bike, "Cards", -1., (ACROSS, 24., [0.; 4], Start, Start), "");
    for (path, name, text) in [
        ("<path d=\"M4 26L13 8L20 20L24 14L28 26\"/>", "Feels the slope", "The motor reads the hill 200 times a second and gives just what is missing."),
        (
            "<rect x=\"6\" y=\"10\" width=\"18\" height=\"12\" rx=\"3\"/><path d=\"M27 14V18\"/>",
            "A battery you forget",
            "It sits in the frame and charges from any plug with the small cable you get.",
        ),
        (
            "<circle cx=\"16\" cy=\"16\" r=\"11\"/><path d=\"M16 9V16L21 19\"/>",
            "Serviced in an hour",
            "Every part can be changed with three tools. Most shops have them all.",
        ),
    ] {
        let card = p.stack(cards, "Card", -1., (DOWN, 12., [32.; 4], Start, Start), "FFFFFF");
        p.round(card, 24.);
        p.icon(card, path, GREEN);
        p.text(card, "Name", name, (22., 600, 30.), INK, true);
        p.text(card, "Text", text, (17., 400, 27.), SOFT, true);
        p.change(card, SiteChange { reveal: Some(SiteReveal::Rise), hover: Some(SiteHover::Lift), ..Default::default() });
    }

    let range = p.stack(home, "Range", -1., (ACROSS, 80., [0., 80., 128., 80.], Center, Start), "");
    let shot = p.photo(range, "Evening", hills(["F2B38B", "F8E2C4"], ["B98B8C", "7B5B72", "3C3350"]), -1., 480., 32.);
    p.alt(shot, "Hills in the evening light");
    let side = p.stack(range, "Words", -1., (DOWN, 20., [0.; 4], Start, Start), "");
    p.text(side, "Title", "Three valleys on one charge", (44., 600, 52.), INK, true);
    p.text(
        side,
        "Text",
        "We measured the range on real roads, with a rider of 80 kilos and 1,400 meters of climbing. On flat ground it goes further.",
        (18., 400, 30.),
        SOFT,
        true,
    );
    let read = p.text(side, "Read more", "How we measured", (18., 500, 28.), GREEN, false);
    p.link(read, SiteLink::Web("https://example.com/range".into()));

    let prices = p.stack(home, "Prices", -1., (DOWN, 56., [128., 80., 128., 80.], Center, Start), TINT);
    let t = p.text(prices, "Title", "One bike, three ways to pay", (52., 600, 60.), INK, true);
    p.centered(t);
    let row = p.stack(prices, "Plans", -1., (ACROSS, 24., [0.; 4], Start, Start), "");
    for (i, (name, price, text)) in [
        ("Buy it", "2,890", "Yours from the first day, with five years of warranty."),
        ("In parts", "79 a month", "For three years, without interest. Then it is yours."),
        ("Try it", "49 a month", "Service is included, and you can give it back any time."),
    ]
    .iter()
    .enumerate()
    {
        let (fill, ink, soft) = if i == 1 { (GREEN, "FFFFFF", "D5E6DC") } else { ("FFFFFF", INK, SOFT) };
        let plan = p.stack(row, "Plan", -1., (DOWN, 16., [32.; 4], Start, Start), fill);
        p.round(plan, 24.);
        p.text(plan, "Name", name, (18., 500, 26.), soft, true);
        p.text(plan, "Price", price, (36., 600, 44.), ink, true);
        p.text(plan, "Text", text, (17., 400, 27.), soft, true);
    }

    let ask = p.stack(home, "Questions", -1., (ACROSS, 80., [128., 80., 128., 80.], Start, Start), "");
    p.text(ask, "Title", "Questions people ask", (44., 600, 52.), INK, true);
    let list = p.stack(ask, "Answers", 760., (DOWN, 0., [0.; 4], Start, Start), "");
    for (q, a) in [
        ("Can I ride it in the rain?", "Yes. The motor and the battery are sealed, and the lights work without them."),
        ("What if it gets stolen?", "The frame can be found with your phone. If we do not get it back in a month, you get a new one."),
        ("Which size do I need?", "There are three, for people from 1.55 to 1.98 meters. We measure you on the first ride."),
    ] {
        let one = p.stack(list, "Answer", -1., (DOWN, 8., [24., 0., 24., 0.], Start, Start), "");
        p.text(one, "Question", q, (20., 600, 28.), INK, true);
        p.text(one, "Text", a, (17., 400, 27.), SOFT, true);
    }

    let foot = p.stack(home, "Footer", -1., (ACROSS, 32., [40., 80., 40., 80.], Center, SpaceBetween), INK);
    p.text(foot, "Rights", "Halden bicycles, Bergen", (16., 400, 24.), "C9D3CC", false);
    let links = p.stack(foot, "Links", 0., (ACROSS, 24., [0.; 4], Center, Start), "");
    let mail = p.text(links, "Mail", "hello@example.com", (16., 400, 24.), "FFFFFF", false);
    p.link(mail, SiteLink::Contact("mailto:hello@example.com".into()));
    let top = p.text(links, "Top", "Back to top", (16., 400, 24.), "FFFFFF", false);
    p.link(top, SiteLink::Layer(header));

    for (item, to) in items.into_iter().zip([bike, range, prices, ask]) {
        p.link(item, SiteLink::Layer(to));
        p.change(item, SiteChange { hover: Some(SiteHover::Dim), ..Default::default() });
    }
    p.link(more, SiteLink::Layer(bike));
    p.e.set_scroll_position(&[header], ScrollPosition::Sticky).unwrap();

    // Colors that change in the dark.
    let c = p.e.add_variable_collection("Theme").unwrap();
    let light = p.e.doc.variable_collections[&c].default_mode.clone();
    p.e.rename_variable_mode(&c, &light, "Light").unwrap();
    let dark = p.e.add_variable_mode(&c, "Dark").unwrap();
    for (name, day, night) in [
        ("ink", INK, "F1F3EE"),
        ("soft", SOFT, "A3B0A7"),
        ("paper", PAPER, "101512"),
        ("tint", TINT, "1B221E"),
        ("card", "FFFFFF", "19201C"),
        ("green", GREEN, "3FA277"),
    ] {
        let v = p.e.add_variable(&c, name, VariableKind::Color, Some(VariableValue::Color(color(day)))).unwrap();
        p.e.set_variable(&v, &dark, VariableValue::Color(color(night))).unwrap();
        let mut use_it = Vec::new();
        p.e.doc.walk(home, |n, _| {
            let fills = n.kind.any_text().map_or(&n.fills, |t| &t.style.fills);
            let on_color = std::iter::successors(Some(n.id), |id| p.e.doc.get(*id)?.parent)
                .filter_map(|id| p.e.doc.get(id))
                .any(|a| ["Button", "Footer", "Glass"].contains(&a.name.as_str()));
            let on_plan = n.kind.any_text().is_some() && name == "card";
            if !on_color && !on_plan && fills.iter().any(|f| f.kind == PaintKind::Solid(color(day)) && f.opacity == 1.) {
                use_it.push(n.id);
            }
        });
        p.e.bind(&use_it, "fills/0", &v).unwrap();
    }

    let icon = p.stack(page, "Icon", 64., (DOWN, 0., [16.; 4], Center, Center), GREEN);
    p.icon(icon, "<path d=\"M2 26L12 8L19 20L23 14L30 26Z\"/>", "FFFFFF");
    let page_of = SitePage {
        title: "Halden, the light bike for steep streets".into(),
        description: "An electric bike of 13 kilos that climbs like it weighs nothing.".into(),
        share: Some(picture),
        ..Default::default()
    };
    p.e.set_site_page(home, Some(page_of)).unwrap();
    p.e.set_site_page(icon, None).unwrap();
    p.e.set_site(SiteSettings { name: "Halden".into(), address: "https://example.com".into(), language: "en".into(), icon: Some(icon), ..p.e.site().clone() })
        .unwrap();
    (e, home)
}

/// Four pages of a photographer, placed by hand, with the first one drawn for phones as well.
pub fn portfolio() -> (Editor, [NodeId; 5]) {
    let mut e = Editor::blank("Mira Holt");
    let page = e.page();
    let mut p = Pen { e: &mut e };
    let shots = [
        hills(["DDE7EE", "F5F1EA"], ["AEBDC6", "7D909B", "3F4F59"]),
        hills(["F4C7A1", "FBE9D3"], ["D99C7C", "A5636A", "4C3047"]),
        hills(["C9DFCF", "F4F3E4"], ["9BBE9F", "5F8D6B", "2C4C3B"]),
        hills(["2B3558", "8C7FA8"], ["4B4673", "2E2C52", "15162D"]),
    ];
    let free = |p: &mut Pen, name: &str, at: [f32; 4]| {
        let mut n = Node::frame(NodeId(0), Rect::new(at[0], at[1], at[2], at[3]));
        (n.name, n.fills) = (name.into(), vec![Paint::solid(color("F7F5F0"))]);
        p.e.insert(n, page, None).unwrap()
    };
    let put = |p: &mut Pen, id: NodeId, x: f32, y: f32, w: f32| {
        p.e.edit_nodes(&[id], |n| {
            (n.transform.tx, n.transform.ty) = (x, y);
            if w > 0. {
                n.size.x = w;
            }
        })
        .unwrap();
    };
    let mut menus: Vec<Vec<NodeId>> = Vec::new();
    let head = |p: &mut Pen, frame: NodeId, w: f32| {
        let side = if w < 500. { 24. } else { 64. };
        let name = p.text(frame, "Name", "Mira Holt", (20., 600, 28.), "1C1A17", false);
        put(p, name, side, 32., 0.);
        let mut at = w - side - 220.;
        let mut all = vec![name];
        for s in ["Work", "About", "Contact"] {
            let id = p.text(frame, s, s, (16., 400, 24.), "1C1A17", false);
            put(p, id, at, 34., 0.);
            at += 80.;
            all.push(id);
        }
        all
    };

    // Home, without auto layout.
    let home = free(&mut p, "Home", [0., 0., 1440., 1640.]);
    menus.push(head(&mut p, home, 1440.));
    let t = p.text(home, "Title", "Quiet places, photographed slowly", (96., 500, 100.), "1C1A17", true);
    put(&mut p, t, 64., 160., 980.);
    let t = p.text(home, "Lead", "I walk with one camera and one lens. These are the hills I keep going back to.", (22., 400, 34.), "6B655B", true);
    put(&mut p, t, 64., 400., 520.);
    let mut work = Vec::new();
    for (i, (name, [x, y, w, h])) in [
        ("Morning fog", [64., 540., 860., 560.]),
        ("Red hour", [956., 540., 420., 560.]),
        ("Moss", [64., 1132., 420., 400.]),
        ("Before dawn", [516., 1132., 860., 400.]),
    ]
    .iter()
    .enumerate()
    {
        let id = p.photo(home, name, shots[i].clone(), *w, *h, 4.);
        put(&mut p, id, *x, *y, 0.);
        p.alt(id, name);
        p.change(id, SiteChange { reveal: Some(SiteReveal::Fade), hover: Some(SiteHover::Grow), ..Default::default() });
        work.push(id);
    }

    // The same page for phones.
    let phone = free(&mut p, "Home / Phone", [0., 1800., 390., 1500.]);
    let name = p.text(phone, "Name", "Mira Holt", (20., 600, 28.), "1C1A17", false);
    put(&mut p, name, 24., 24., 0.);
    let t = p.text(phone, "Title", "Quiet places, photographed slowly", (44., 500, 46.), "1C1A17", true);
    put(&mut p, t, 24., 96., 342.);
    let t = p.text(phone, "Lead", "I walk with one camera and one lens. These are the hills I keep going back to.", (18., 400, 28.), "6B655B", true);
    put(&mut p, t, 24., 256., 342.);
    for (i, name) in ["Morning fog", "Red hour", "Moss", "Before dawn"].iter().enumerate() {
        let id = p.photo(phone, name, shots[i].clone(), 342., 260., 4.);
        put(&mut p, id, 24., 372. + 276. * i as f32, 0.);
        p.alt(id, name);
    }

    // One project, with auto layout.
    let project = p.stack(page, "Morning fog", 1440., (DOWN, 48., [32., 64., 96., 64.], Start, Start), "F7F5F0");
    put(&mut p, project, 1600., 0., 0.);
    let bar = p.stack(project, "Header", -1., (ACROSS, 24., [0.; 4], Center, SpaceBetween), "");
    let mut all = vec![p.text(bar, "Name", "Mira Holt", (20., 600, 28.), "1C1A17", false)];
    let nav = p.stack(bar, "Nav", 0., (ACROSS, 32., [0.; 4], Center, Start), "");
    all.extend(["Work", "About", "Contact"].map(|s| p.text(nav, s, s, (16., 400, 24.), "1C1A17", false)));
    p.change(nav, SiteChange { narrow: Some(SiteNarrow::Keep), ..Default::default() });
    menus.push(all);
    let top = p.stack(project, "Intro", -1., (ACROSS, 64., [48., 0., 0., 0.], End, SpaceBetween), "");
    p.text(top, "Title", "Morning fog", (80., 500, 84.), "1C1A17", true);
    p.text(top, "Text", "Eleven mornings in the same valley. The fog left at seven, and so did I.", (18., 400, 30.), "6B655B", true);
    let id = p.photo(project, "Valley", shots[0].clone(), -1., 720., 4.);
    p.alt(id, "A valley in the fog");
    let pair = p.stack(project, "Pair", -1., (ACROSS, 24., [0.; 4], Start, Start), "");
    for (i, alt) in [(2, "Moss on the hills"), (1, "The sun comes up")] {
        let id = p.photo(pair, alt, shots[i].clone(), -1., 480., 4.);
        p.alt(id, alt);
    }
    let next = p.text(project, "Back", "All work", (20., 500, 28.), "1C1A17", false);

    // About, and a page to get in touch.
    let about = free(&mut p, "About", [3200., 0., 1440., 900.]);
    menus.push(head(&mut p, about, 1440.));
    let id = p.photo(about, "Portrait", shots[3].clone(), 560., 640., 4.);
    put(&mut p, id, 64., 160., 0.);
    p.alt(id, "Hills before dawn");
    let t = p.text(about, "Title", "I am Mira. I take pictures of hills.", (64., 500, 70.), "1C1A17", true);
    put(&mut p, t, 720., 160., 640.);
    let t = p.text(
        about,
        "Text",
        "I grew up between two mountains and learned to wait for light. My work has been in small magazines and on many kitchen walls.\n\nI print every picture myself, on paper made in the next town.",
        (20., 400, 32.),
        "6B655B",
        true,
    );
    put(&mut p, t, 720., 400., 600.);
    let contact = free(&mut p, "Contact", [4800., 0., 1440., 800.]);
    menus.push(head(&mut p, contact, 1440.));
    let mail = p.text(contact, "Mail", "mira@example.com", (88., 500, 96.), "1C1A17", false);
    put(&mut p, mail, 64., 320., 0.);
    p.link(mail, SiteLink::Contact("mailto:mira@example.com".into()));
    let t = p.text(contact, "Text", "Write to me about prints, walks and jobs. I answer on Fridays.", (22., 400, 34.), "6B655B", true);
    put(&mut p, t, 64., 440., 520.);

    for m in &menus {
        for (id, to) in m.iter().zip([home, home, about, contact]) {
            p.link(*id, SiteLink::Page(to));
        }
    }
    p.link(name, SiteLink::Page(home));
    p.link(next, SiteLink::Page(home));
    p.link(work[0], SiteLink::Page(project));
    for (frame, slug, title) in [
        (home, "", "Mira Holt, photographer"),
        (project, "work/morning-fog", "Morning fog"),
        (about, "about", "About Mira Holt"),
        (contact, "contact", "Contact"),
    ] {
        let page = SitePage { slug: slug.into(), title: title.into(), phone: (frame == home).then_some(phone), ..Default::default() };
        p.e.set_site_page(frame, Some(page)).unwrap();
    }
    p.e.set_site_page(phone, None).unwrap();
    p.e.set_site(SiteSettings { name: "Mira Holt".into(), ..p.e.site().clone() }).unwrap();
    (e, [home, phone, project, about, contact])
}
