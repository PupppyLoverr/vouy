use std::time::Instant;

use vouy_mobile::ui::layout::base_font;
use vouy_mobile::ui::text::Shaper;
use vouy_mobile::ui::{Canvas, Kind, Node, Patch, div, hex, one, scroll, stack, text};

struct Chat {
    canvas: Canvas,
    shaper: Shaper,
    first: i64,
    last: i64,
    tail: String,
}

impl Chat {
    fn new(rows: i64) -> Self {
        Self { canvas: Canvas::default(), shaper: Shaper::default(), first: 0, last: rows, tail: String::new() }
    }

    fn tree(&self) -> Node {
        let rows = (self.first..self.last).map(|i| {
            let tail = if i + 1 == self.last { self.tail.clone() } else { String::new() };
            one(i, tail.len() as u64, move || {
                div().py(6.).child(text(format!("Row {i} says something that is long enough to need a second line on a phone. {tail}")))
            })
        });
        div().child(scroll().inset(0.).key("list").starts_at_end().child(div().px(20.).child(stack(0., rows))))
    }

    fn draw(&mut self) -> Patch {
        let tree = self.tree();
        self.canvas.draw(&tree, 390., 844., &base_font(hex(0xffffff)), 0, &mut self.shaper)
    }

    fn list(&self) -> (u64, f32, f32) {
        self.canvas
            .list()
            .iter()
            .find_map(|i| if let Kind::Scroll { ch, .. } = i.kind { Some((i.id, i.h, ch)) } else { None })
            .expect("a list")
    }

    fn shows(&self, words: &str) -> bool {
        self.canvas.words().contains(words)
    }
}

#[test]
fn a_long_chat_starts_at_its_end_and_sends_only_what_is_near() {
    let mut chat = Chat::new(2000);
    let patch = chat.draw();
    let (id, h, ch) = chat.list();
    assert!((chat.canvas.offset(id) - (ch - h)).abs() < 1.);
    assert!(chat.shows("Row 1999 ") && !chat.shows("Row 1000 "));
    assert!(patch.put.len() < 150, "{} items", patch.put.len());
}

#[test]
fn new_text_moves_only_the_last_row() {
    let mut chat = Chat::new(2000);
    chat.draw();
    let began = Instant::now();
    for _ in 0..40 {
        chat.tail.push_str("and more words ");
        let patch = chat.draw();
        assert!(patch.put.len() < 40, "{} items", patch.put.len());
    }
    println!("{:.2} ms an update", began.elapsed().as_secs_f32() * 1000. / 40.);
    let (id, h, ch) = chat.list();
    assert!((chat.canvas.offset(id) - (ch - h)).abs() < 1.);
}

#[test]
fn reading_further_up_is_left_alone() {
    let mut chat = Chat::new(300);
    chat.draw();
    let (id, ..) = chat.list();
    chat.canvas.rolled(id, 4000., true);
    chat.draw();
    let before = chat.canvas.words();
    chat.tail.push_str("and more words and more words and more words and more words and more words");
    let patch = chat.draw();
    assert_eq!(chat.canvas.offset(id), 4000.);
    assert!(patch.nudges.is_empty());
    assert_eq!(before, chat.canvas.words());
}

#[test]
fn older_rows_on_top_do_not_move_the_page() {
    let mut chat = Chat::new(300);
    chat.draw();
    let (id, ..) = chat.list();
    chat.canvas.rolled(id, 2000., true);
    chat.draw();
    chat.first = -50;
    let patch = chat.draw();
    let by = patch.nudges.first().expect("a nudge").by;
    assert!(by > 1000.);
    assert!((chat.canvas.offset(id) - 2000. - by).abs() < 1.);
}

#[test]
fn rows_keep_their_places_and_gaps() {
    let mut canvas = Canvas::default();
    let mut shaper = Shaper::default();
    let rows = (0..4).map(|i| one(i, 0, move || div().h(30. + i as f32)));
    let tree = div().child(scroll().inset(0.).child(div().px(20.).pt(10.).child(stack(8., rows))));
    canvas.draw(&tree, 390., 844., &base_font(hex(0xffffff)), 0, &mut shaper);
    let places: Vec<(f32, f32, f32)> = canvas.list().iter().filter(|i| i.w == 350.).map(|i| (i.x, i.y, i.h)).collect();
    assert_eq!(places, [(20., 10., 30.), (20., 48., 31.), (20., 87., 32.), (20., 127., 33.)]);
}

#[test]
fn opening_a_long_list_makes_only_the_rows_near_the_screen() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let made = Arc::new(AtomicUsize::new(0));
    let tree = |made: &Arc<AtomicUsize>| {
        let rows = (0..2000).map(|i| {
            let made = made.clone();
            one(i, 0, move || {
                made.fetch_add(1, Ordering::Relaxed);
                div().h(40. + (i % 7) as f32 * 10.)
            })
        });
        div().child(scroll().inset(0.).key("list").starts_at_end().child(div().px(20.).child(stack(8., rows))))
    };
    let mut canvas = Canvas::default();
    let mut shaper = Shaper::default();
    canvas.draw(&tree(&made), 390., 844., &base_font(hex(0xffffff)), 0, &mut shaper);
    let first = made.load(Ordering::Relaxed);
    assert!(first < 200, "{first} rows made to open");
    let rows: Vec<(f32, f32)> = canvas.list().iter().filter(|i| i.w == 350.).map(|i| (i.y, i.h)).collect();
    assert!(rows.windows(2).all(|p| (p[0].0 + p[0].1 + 8. - p[1].0).abs() < 0.01), "{rows:?}");
    let (id, h, ch) = canvas.list().iter().find_map(|i| if let Kind::Scroll { ch, .. } = i.kind { Some((i.id, i.h, ch)) } else { None }).expect("a list");
    assert!((canvas.offset(id) - (ch - h)).abs() < 1.);
    canvas.draw(&tree(&made), 390., 844., &base_font(hex(0xffffff)), 0, &mut shaper);
    assert_eq!(made.load(Ordering::Relaxed), first, "rows already made are made again");
}

#[test]
fn scrolling_up_through_rows_not_made_yet_does_not_jump() {
    let tree = || {
        let rows = (0..2000).map(|i| one(i, 0, move || div().h(40. + (i % 7) as f32 * 30.)));
        div().child(scroll().inset(0.).key("list").starts_at_end().child(div().px(20.).child(stack(8., rows))))
    };
    let mut canvas = Canvas::default();
    let mut shaper = Shaper::default();
    let font = base_font(hex(0xffffff));
    canvas.draw(&tree(), 390., 844., &font, 0, &mut shaper);
    let list = |c: &Canvas| c.list().iter().find_map(|i| if let Kind::Scroll { .. } = i.kind { Some(i.id) } else { None }).expect("a list");
    let id = list(&canvas);
    for _ in 0..60 {
        let at = canvas.offset(id) - 300.;
        let rows: Vec<(u64, f32, f32)> = canvas.list().iter().filter(|i| i.w == 350.).map(|i| (i.id, i.y, i.h)).collect();
        let &(top, y, _) = rows.iter().find(|r| r.1 <= at && at < r.1 + r.2 + 8.).expect("a row at the top");
        canvas.rolled(id, at, true);
        canvas.draw(&tree(), 390., 844., &font, 0, &mut shaper);
        let now = canvas.list().iter().find(|i| i.id == top).map(|i| i.y).expect("the same row");
        assert!(((now - canvas.offset(id)) - (y - at)).abs() < 0.5, "the row at the top moved by {}", (now - canvas.offset(id)) - (y - at));
    }
}

#[test]
fn a_list_inside_a_card_stays_where_it_is() {
    let tree = |extra: usize| {
        let rows = (0..40).map(|i| one(i, 0, move || div().h(50.)));
        let new = (0..extra).map(|n| one(1000 + n as i64, 0, move || div().h(70.)));
        let card = div().mx(16.).py(4.).round(16.).clip().bg(hex(0x222222)).child(stack(0., new.chain(rows)));
        div().child(scroll().inset(0.).key("list").child(div().child(div().h(160.)).child(card)))
    };
    let mut canvas = Canvas::default();
    let mut shaper = Shaper::default();
    let mut draw = |canvas: &mut Canvas, extra| canvas.draw(&tree(extra), 390., 844., &base_font(hex(0xffffff)), 0, &mut shaper);
    draw(&mut canvas, 0);
    let id = canvas.list().iter().find_map(|i| matches!(i.kind, Kind::Scroll { .. }).then_some(i.id)).expect("a list");
    for _ in 0..3 {
        assert!(draw(&mut canvas, 0).nudges.is_empty());
        assert_eq!(canvas.offset(id), 0.);
    }
    canvas.rolled(id, 600., true);
    draw(&mut canvas, 0);
    assert_eq!(canvas.offset(id), 600.);
    draw(&mut canvas, 2);
    assert_eq!(canvas.offset(id), 740.);
}

struct Rows;

impl vouy_mobile::app::Screen for Rows {
    fn view(&mut self, _: &mut vouy_mobile::app::Cx) -> Node {
        div()
    }
}

#[test]
fn a_switch_in_a_row_finds_the_row_action() {
    use vouy_mobile::ui::{On, row, toggle};
    let tree = div().child(row().child(text("Less motion")).child(toggle(false, hex(0x34c759), hex(0x333333))).switched(|_: &mut Rows, _, _| {})).child(toggle(true, hex(0x34c759), hex(0x333333)));
    let mut canvas = Canvas::default();
    canvas.draw(&tree, 390., 844., &base_font(hex(0xffffff)), 0, &mut Shaper::default());
    let toggles: Vec<u64> = canvas.list().iter().filter(|i| matches!(i.kind, Kind::Toggle { .. })).map(|i| i.id).collect();
    assert_eq!(toggles.len(), 2);
    assert!(canvas.act(toggles[0], On::Toggle).is_none());
    assert!(canvas.act_up(toggles[0], On::Toggle).is_some());
    assert!(canvas.act_up(toggles[1], On::Toggle).is_none());
}

#[test]
fn a_button_made_of_words_is_named_without_stray_spaces() {
    use vouy_mobile::ui::row;
    let tree = div().child(row().child(text("one.txt ")).child(text(" Asking")).child(text(" ")).tap(|_: &mut Rows, _| {}));
    let mut canvas = Canvas::default();
    canvas.draw(&tree, 390., 844., &base_font(hex(0xffffff)), 0, &mut Shaper::default());
    let names: Vec<String> = canvas.list().iter().filter(|i| i.acts != 0).map(|i| i.label.clone()).collect();
    assert_eq!(names, vec!["one.txt, Asking".to_string()]);
}
