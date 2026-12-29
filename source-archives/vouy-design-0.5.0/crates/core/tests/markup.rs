//! Markup in and out of a document.

use std::collections::BTreeMap;

use vds_doc::{LayoutDirection, NodeId, NodeKind, Sizing};
use vouy_design_core::Editor;
use vouy_design_core::file;
use vouy_design_core::markup::print::{Options, print};
use vouy_design_core::ops::{Write, Written};

fn blank() -> Editor {
    Editor::blank("Test")
}

fn try_write(e: &mut Editor, source: &str, how: Write) -> Result<Written, String> {
    e.write_markup(source, how, &BTreeMap::new()).map_err(|e| e.to_string())
}

fn add(e: &mut Editor, source: &str) -> NodeId {
    let how = Write::Into { parent: e.page(), index: None };
    try_write(e, source, how).unwrap_or_else(|m| panic!("{m}\n{source}")).roots[0]
}

fn shown(e: &Editor, id: NodeId) -> String {
    print(&e.doc, id, Options::default())
}

fn copied(e: &Editor, id: NodeId) -> String {
    print(&e.doc, id, Options { ids: false, ..Default::default() })
}

fn named(e: &Editor, name: &str) -> NodeId {
    e.doc.nodes.values().find(|n| n.name == name).unwrap_or_else(|| panic!("no layer {name}")).id
}

fn json(e: &Editor) -> serde_json::Value {
    let mut v = serde_json::to_value(&e.doc).unwrap();
    // Ids are not given twice, so the counter stays after an undo.
    v.as_object_mut().unwrap().retain(|k, _| !k.contains("next"));
    v
}

const SCREEN: &str = r##"
<vars collection="Theme"><var name="bg" light="#FFFFFF" dark="#101012"/><var name="ink" light="#111111" dark="#F4F4F5"/><var name="gap" value=16/></vars>
<col name="Home" w=390 h=844 fill=$bg p="24 20" gap=$gap>
  <row justify=between align=center>
    <text size=28 weight=700 color=$ink>Today</text>
    <icon name=bell color=$ink/>
  </row>
  <col name="Card" w=fill p=16 gap=8 radius=16 border="1 #EEEEEE" shadow=sm>
    <text weight=600>Morning <b>walk</b></text>
    <text name="Long" size=14>A text that is much longer than the card is wide, so it has to go to a second line.</text>
  </col>
  <button>Start</button>
  <input placeholder="Search" icon=search/>
  <grid cols=2 gap=8><rect h=40/><rect h=40/><rect h=40/></grid>
</col>"##;

#[test]
fn a_screen_has_real_layout_and_variables() {
    let mut e = blank();
    let start = json(&e);
    let home = add(&mut e, SCREEN);
    let n = e.node(home).unwrap();
    let al = n.kind.frame_props().unwrap().auto_layout.unwrap();
    assert_eq!((n.size.x, n.size.y, al.direction, al.padding), (390., 844., LayoutDirection::Vertical, [24., 20., 24., 20.]));
    assert_eq!(al.item_spacing, 16., "the variable is written into the layer");
    let card = e.node(named(&e, "Card")).unwrap();
    assert_eq!((card.size.x, card.layout_child.horizontal), (350., Sizing::Fill));
    let long = e.node(named(&e, "Long")).unwrap();
    assert_eq!((long.size.x, long.layout_child.horizontal), (318., Sizing::Fill), "it would stick out, so it wraps");
    assert!(long.size.y > 30.);
    let button = e.node(named(&e, "Button Start")).unwrap();
    assert_eq!(button.size.y, 44.);
    assert_eq!(e.node(named(&e, "Input")).unwrap().size.x, 350.);
    assert_eq!(e.variable_collections()[0].modes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["light", "dark"]);
    assert!(e.undo().unwrap() && !e.undo().unwrap(), "one step");
    assert_eq!(json(&e), start);
}

#[test]
fn what_is_shown_can_be_written_back_without_a_change() {
    let mut e = blank();
    let home = add(&mut e, SCREEN);
    let text = shown(&e, home);
    let before = json(&e);
    let done = try_write(&mut e, &text, Write::Replace(home)).unwrap();
    assert_eq!((done.created, done.changed, done.removed), (0, 0, 0), "{text}");
    assert_eq!(json(&e), before, "{text}");
    let done = try_write(&mut e, &text, Write::Patch).unwrap();
    assert_eq!((done.created, done.changed), (0, 0));
    assert_eq!(json(&e), before);
    // A copy looks the same.
    let copy = copied(&e, home);
    let second = add(&mut e, &copy);
    assert_eq!(copied(&e, second).replacen(" x=490", " x=0", 1), copy);
}

#[test]
fn a_replacement_keeps_ids_and_is_one_step() {
    let mut e = blank();
    let home = add(&mut e, SCREEN);
    let (card, long) = (named(&e, "Card"), named(&e, "Long"));
    let before = json(&e);
    let text = shown(&e, home).replace("radius=16", "radius=8").replace("A text that is", "This is");
    let done = try_write(&mut e, &text, Write::Replace(home)).unwrap();
    assert_eq!((done.created, done.removed), (0, 0));
    assert_eq!(e.node(card).unwrap().corner_radii, [8.; 4]);
    assert!(matches!(&e.node(long).unwrap().kind, NodeKind::Text(t) if t.content.starts_with("This is")));
    e.undo().unwrap();
    assert_eq!(json(&e), before);

    // The card moves into a new row, and the rest of the screen goes away.
    let text = format!("<col id={0} w=390 h=200><row p=4><col id={1}><text id={2}>Kept</text></col><rect w=10 h=10/></row></col>", home.0, card.0, long.0);
    let done = try_write(&mut e, &text, Write::Replace(home)).unwrap();
    assert_eq!(done.created, 2);
    assert!(done.removed > 5);
    let row = e.node(card).unwrap().parent.unwrap();
    assert_eq!(e.node(row).unwrap().parent, Some(home));
    assert_eq!(e.node(row).unwrap().children[0], card);
    assert_eq!((e.node(card).unwrap().corner_radii, e.node(card).unwrap().effects.len()), ([0.; 4], 0), "what is left out has its default");
    e.undo().unwrap();
    assert_eq!(json(&e), before);
}

#[test]
fn a_patch_changes_only_what_it_says() {
    let mut e = blank();
    let home = add(&mut e, SCREEN);
    let (card, long) = (named(&e, "Card"), named(&e, "Long"));
    let count = e.node(card).unwrap().children.len();
    let text = format!("<text id={} color=#FF0000/><col id={} gap=20><text id={}/><divider/></col>", long.0, card.0, long.0);
    assert!(try_write(&mut e, &text, Write::Patch).unwrap_err().contains("twice"));
    let first = e.node(card).unwrap().children[0];
    let text = format!("<col id={} gap=20><text id={}/><divider id=line/></col><text id={} color=#FF0000 size=13/>", card.0, first.0, long.0);
    let done = try_write(&mut e, &text, Write::Patch).unwrap();
    assert_eq!((done.created, done.handles.len()), (1, 1));
    let n = e.node(card).unwrap();
    assert_eq!((n.children.len(), n.children[1], n.corner_radii), (count + 1, done.handles[0].1, [16.; 4]));
    assert_eq!(e.node(done.handles[0].1).unwrap().size.x, 318.);
    let NodeKind::Text(t) = &e.node(long).unwrap().kind else { panic!() };
    assert_eq!((t.style.font_size, t.content.starts_with("A text")), (13., true));
    try_write(&mut e, &format!("<text id={} remove/>", long.0), Write::Patch).unwrap();
    assert!(e.node(long).is_err());
    assert!(e.node(home).is_ok());
}

#[test]
fn components_are_made_and_used_in_one_go() {
    let mut e = blank();
    let page = e.page();
    let source = r##"
<component name="Tag" p="4 10" radius=99 fill=#EEEEEE><text size=12 prop="Label">New</text></component>
<component name="Row" dir=col p=8 gap=8><text name="Title">Title</text><instance of="Tag"/></component>
<col name="List" w=300 gap=8 p=8>
  <instance of="Tag"><prop name="Label" value="One"/></instance>
  <instance of="Tag">Two</instance>
  <instance of="Row" w=fill><text name="Title" color=#FF0000>Changed</text></instance>
</col>"##;
    let done = try_write(&mut e, source, Write::Into { parent: page, index: None }).unwrap();
    assert_eq!(done.roots.len(), 3);
    let list = done.roots[2];
    let text = shown(&e, list);
    for part in ["of=Tag", "name=\"Label\" value=\"One\"", "value=\"Two\"", "Changed</text>", "color=#FF0000"] {
        assert!(text.contains(part), "{part} in\n{text}");
    }
    let before = json(&e);
    try_write(&mut e, &text, Write::Replace(list)).unwrap();
    assert_eq!(json(&e), before, "{text}");
    let copy = copied(&e, list);
    let second = add(&mut e, &copy);
    assert_eq!(copied(&e, second).split_once('\n').unwrap().1, copy.split_once('\n').unwrap().1);
}

#[test]
fn links_and_modes() {
    let mut e = blank();
    let page = e.page();
    let source = r##"<vars><var name="bg" light=#FFFFFF dark=#000000/></vars>
<col name="One" w=390 h=844 fill=$bg><button to="Two">Next</button><text to="https://example.org">Web</text></col>
<col name="Two" w=390 h=844 fill=$bg mode=dark><button to=back>Back</button></col>"##;
    let done = try_write(&mut e, source, Write::Into { parent: page, index: None }).unwrap();
    let color = |id| e.node(id).unwrap().fills[0].clone();
    assert_ne!(color(done.roots[0]), color(done.roots[1]), "the mode counts");
    let text: String = done.roots.iter().map(|r| shown(&e, *r)).collect();
    for part in ["to=Two", "to=back", "to=\"https://example.org\"", "mode=dark"] {
        assert!(text.contains(part), "{part} in\n{text}");
    }
    let near = try_write(&mut e, "<text to=Tow>x</text>", Write::Into { parent: page, index: None }).unwrap_err();
    assert!(near.contains("Did you mean \"Two\"?"), "{near}");
}

#[test]
fn drawings_and_shapes() {
    let mut e = blank();
    let page = e.page();
    let source = r##"<frame name="All" w=400 h=300>
<ellipse x=10 y=10 size=80 arc="0 270 0.8" fill=#2F6BFF/><line x=10 y=100 w=200 color=#CCCCCC/>
<star x=100 y=10 size=60 points=6 inner=0.5/><polygon x=200 y=10 size=60/>
<path x=300 y=10 d="M0 0L40 20L0 40Z" fill=#000000/><icon name=home x=300 y=100 size=32 stroke=2/>
<svg x=10 y=150 w=100 h=50 viewBox="0 0 20 10"><rect width="20" height="10" fill="#FF0000"/></svg>
<image x=200 y=150 w=100 h=60 radius=8/><col x=0 y=250 w=fill h=hug p=8><text>Wide</text></col>
<rect x=300 y=200 w=40 h=20 rotate=30 glass/>
</frame>"##;
    let done = try_write(&mut e, source, Write::Into { parent: page, index: None }).unwrap();
    let all = done.roots[0];
    let text = shown(&e, all);
    assert!(text.contains("<icon") && text.contains("arc=\"0 270 0.8\"") && text.contains("rotate=30"), "{text}");
    let before = json(&e);
    try_write(&mut e, &text, Write::Replace(all)).unwrap();
    assert_eq!(json(&e), before, "{text}");
    let copy = copied(&e, all);
    let second = add(&mut e, &copy);
    assert_eq!(copied(&e, second).split_once('\n').unwrap().1, copy.split_once('\n').unwrap().1);
}

#[test]
fn mistakes_name_the_line_and_change_nothing() {
    let mut e = blank();
    let home = add(&mut e, SCREEN);
    let before = json(&e);
    let page = Write::Into { parent: e.page(), index: None };
    for (source, how, part) in [
        ("<col>\n  <rect x=4/>\n</col>", page, "Line 2: X and y do not count in a row or col"),
        ("<col raduis=4/>", page, "Did you mean \"radius\"?"),
        ("<col fill=$bgg/>", page, "Did you mean \"bg\"?"),
        ("<col w=12px h=big/>", page, "\"big\" is not a size"),
        ("<col fill/>", page, "needs a layer around it"),
        ("<rect id=4/>", page, "Leave the id out"),
        ("<instance of=Nope/>", page, "there is no component"),
        ("<text id=999999>a</text>", Write::Patch, "999999"),
        ("<text>a</text>", Write::Patch, "names layers by id"),
        ("<col/><col/>", Write::Replace(home), "one tag"),
        ("<text>a</text>", Write::Replace(home), "is a <col>"),
        ("<icon name=serch/>", page, "Did you mean \"search\"?"),
        ("<col opacity=50/>", page, "0.5 is half"),
        ("<rect w=hug/>", page, "hug"),
    ] {
        let m = try_write(&mut e, source, how).unwrap_err();
        assert!(m.to_lowercase().contains(&part.to_lowercase()), "{source}: {m}");
        assert_eq!(json(&e), before, "{source}");
    }
}

struct Dice(u64);

impl Dice {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }

    fn of<'a>(&mut self, options: &[&'a str]) -> &'a str {
        options[self.next(options.len())]
    }
}

/// Some markup that is right, with every kind of layer and most attributes.
fn random(d: &mut Dice, depth: usize, around: &str, out: &mut String) {
    let leaf = depth == 0 || d.next(3) == 0;
    let tag = if leaf { d.of(&["text", "rect", "ellipse", "icon", "button", "star", "divider"]) } else { d.of(&["row", "col", "col", "frame"]) };
    out.push_str(&format!("<{tag}"));
    let flows = matches!(around, "row" | "col");
    if around == "frame" {
        out.push_str(&format!(" x={} y={}.5", d.next(200), d.next(200)));
    }
    if tag == "icon" {
        out.push_str(d.of(&[" name=home", " name=search size=32", " name=bell color=#FF0000 stroke=2"]));
    }
    let side = |d: &mut Dice| if flows { d.of(&["", "fill", "120", "33.5"]) } else { d.of(&["", "120", "48"]) };
    if !matches!(tag, "icon" | "divider") {
        for name in ["w", "h"] {
            let v = side(d);
            let v = if tag == "frame" && v.is_empty() { "150" } else { v };
            if !v.is_empty() {
                out.push_str(&format!(" {name}={v}"));
            }
        }
    }
    let any: &[&str] = &[
        "",
        " opacity=0.5",
        " hidden",
        " locked",
        " shadow=md",
        " blur=4",
        " name=\"A &quot;b&quot; <c>\"",
        " min-w=20",
        " rotate=30",
        " blend=multiply",
        " pin=\"right bottom\"",
    ];
    let more = d.of(any);
    out.push_str(if tag == "icon" && more.contains("name=") { "" } else { more });
    match tag {
        "text" => {
            out.push_str(d.of(&[
                "",
                " size=20",
                " weight=700 italic",
                " color=$ink",
                " color=\"linear(90, #FF0000, #0000FF)\"",
                " leading=1.4 tracking=0.5",
                " lines=2",
                " align=center",
            ]));
            out.push_str(&format!(
                ">{}</text>",
                d.of(&[
                    "Hello",
                    "Two<br/>lines",
                    "Some <b>bold</b> and <span color=#00FF00>green</span> words",
                    "&lt;tag&gt; &amp; more",
                    "A longer text that may have to wrap when there is no room for it"
                ])
            ));
        }
        "row" | "col" | "frame" => {
            out.push_str(d.of(&[
                "",
                " fill=#FFEEDD",
                " fill=$bg/50",
                " radius=\"8 8 0 0\"",
                " border=\"1 $ink\"",
                " border=\"0 0 1 0 #DDDDDD\"",
                " clip",
                " glass",
            ]));
            if tag != "frame" {
                out.push_str(d.of(&[
                    "",
                    " gap=8",
                    " gap=$space",
                    " p=16",
                    " p=\"8 12\"",
                    " px=8 pb=20",
                    " align=center",
                    " justify=between",
                    " wrap gap=4 row-gap=6",
                    " align=stretch",
                ]));
            }
            out.push('>');
            for _ in 0..d.next(4) {
                random(d, depth - 1, tag, out);
            }
            out.push_str(&format!("</{tag}>"));
        }
        "button" => out.push_str(&format!("{}>Go</button>", d.of(&["", " variant=secondary", " size=sm icon=plus"]))),
        _ => out.push_str("/>"),
    }
}

#[test]
fn random_trees_survive_the_way_out_and_back() {
    let count = std::env::var("MARKUP_TREES").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    for seed in 0..count {
        let mut d = Dice(seed * 7919 + 1);
        let mut e = blank();
        let page = e.page();
        try_write(
            &mut e,
            "<vars><var name=bg light=#FFF dark=#000/><var name=ink light=#111 dark=#EEE/><var name=space value=10/></vars><frame w=10 h=10/>",
            Write::Into { parent: page, index: None },
        )
        .unwrap();
        let mut source = String::new();
        random(&mut d, 4, "page", &mut source);
        let start = json(&e);
        let id = add(&mut e, &source);
        let text = shown(&e, id);
        let before = json(&e);
        let done = try_write(&mut e, &text, Write::Replace(id)).unwrap_or_else(|m| panic!("{seed}: {m}\n{source}\n{text}"));
        assert_eq!(json(&e), before, "{seed}: {source}\n{text}\n{}", shown(&e, id));
        assert_eq!((done.created, done.changed, done.removed), (0, 0, 0), "{seed}: {source}\n{text}");
        let copy = copied(&e, id);
        let second = add(&mut e, &copy);
        let again = copied(&e, second);
        assert_eq!(again.split_once(" y=").map(|s| s.1), copy.split_once(" y=").map(|s| s.1), "{seed}: {source}");
        let bytes = file::encode(&e.doc).unwrap();
        file::decode(&bytes).unwrap_or_else(|m| panic!("{seed}: {m}"));
        assert!(e.undo().unwrap() && e.undo().unwrap());
        assert_eq!(json(&e), start, "{seed}");
    }
}

#[test]
fn odd_words_survive() {
    let mut e = blank();
    let id = add(&mut e, "<col name=\"Two&#10;lines\" w=200><text>a &#32;<br/>b<b> </b><br/> &#32;</text></col>");
    assert_eq!(e.node(id).unwrap().name, "Two\nlines");
    let before = serde_json::to_value(&e.doc.nodes).unwrap();
    let text = shown(&e, id);
    e.write_markup(&text, Write::Replace(id), &BTreeMap::new()).unwrap();
    assert_eq!(serde_json::to_value(&e.doc.nodes).unwrap(), before, "{text}");
}

#[test]
fn texts_with_a_number_of_lines_are_as_high_as_those() {
    let mut e = blank();
    let source = r#"<col w=300 h=400 p=20 gap=10><input label="Name" placeholder="First and last name"/><text w=fill size=16 lines=2>A long text that goes on for more than two lines, so that the rest of it is cut away at the end of the second</text></col>"#;
    let id = add(&mut e, source);
    let [field, text] = e.node(id).unwrap().children[..] else { panic!() };
    let row = e.node(field).unwrap().children[1];
    let words = e.bounds(e.node(row).unwrap().children[0]).unwrap();
    let row = e.bounds(row).unwrap();
    assert_eq!(row.h, 48.);
    assert!(((words.y + words.h / 2.) - (row.y + row.h / 2.)).abs() < 0.6 && words.h < 24., "{words:?} in {row:?}");
    assert!((36. ..46.).contains(&e.bounds(text).unwrap().h));
}
