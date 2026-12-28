//! Fills an empty folder with a small, tidy workspace that looks like a person
//! uses it. For pictures of every view.
//! Usage: cargo run -p core-model --example garden -- <folder>

use core_model::calendar::{Event, When};
use core_model::canvas::{Edge, End, Info, Kind, Node, Route, TreeDirection, TreeLayout};
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::tasks::{Priority, Subtask, Task};
use core_model::{Actor, Id, Ref, RefKind, Workspace, store::Writer, time};
use std::path::Path;

const BEDS: &str = "\
Three beds along the south wall. The long one gets sun from ten until four, the two short ones lose it after lunch.

## What goes where

| Bed | Size | First | Then |
| --- | --- | --- | --- |
| **Long** | 4.8 by 1.2 m | Peas | Beans and sweetcorn |
| **Left** | 2.4 by 1.2 m | Lettuce | Leeks |
| **Right** | 2.4 by 1.2 m | Early potatoes | Kale |

## Before we dig

- [x] Measure the wall twice
- [ ] Move the path
- [ ] Ask if the tap can stay on in October

The path matters more than it looks. If the barrow cannot turn at the end of the long bed, every load of compost is \
carried by hand, *and we did that last year.* So the [[Garden map]] now shows a wider corner by the tap.

## After the frost

Beans go out in the second week of May.
";

/// Folder, title, text and how many hours ago it was changed.
const NOTES: [(&str, &str, &str, i64); 10] = [
    (
        "Studio",
        "Card texts",
        "- [x] Spring, front and back\n- [ ] Thank you, short one\n- [ ] Open studios invitation\n- [ ] Birthday, the one with the hare\n",
        2,
    ),
    (
        "Recipes",
        "Bread that works",
        "500 g flour, 350 g water, 10 g salt.\n\nFold it four times, then leave it cold until morning.\n",
        5,
    ),
    (
        "Studio",
        "Paper and ink samples",
        "- Rough white, 300 g, takes ink well\n- Smooth cream is too yellow\n- Ask for the grey again\n",
        26,
    ),
    (
        "Garden",
        "Things the neighbour said",
        "The hedge can come down to a metre. She has a ladder we can use, and apples in September.\n",
        30,
    ),
    (
        "Garden",
        "Seed list",
        "- [x] Beans, saved from last year\n- [ ] Seed potatoes, 3 kg\n- [ ] Two kinds of tomatoes\n- [x] Parsley and dill\n",
        75,
    ),
    ("Studio", "New room, first look", "North light, dry walls, one stubborn window.\n", 100),
    ("Recipes", "Soup for ten", "Double the leeks. Bring the big pot back.\n", 124),
    ("", "Names for the hare", "- Bramble\n- Thursday\n- Mr. Oats\n", 150),
    ("Garden", "Planting guide", "See the [[Bed layout]] before sowing the beans.\n\nPeas first, then lettuce.\n", 172),
    ("Recipes", "Plum jam", "Two kilos of plums, one of sugar, a lemon.\n", 800),
];

type Branch = (&'static str, Tint, bool, [f64; 3], &'static [(&'static str, f64, f64, f64)]);

const BRANCHES: [Branch; 4] = [
    (
        "Beds",
        Tint::Green,
        false,
        [136.0, -292.0, 76.0],
        &[
            ("Long bed, 4.8 m", 272.0, -343.0, 126.0),
            ("Left bed", 272.0, -293.0, 75.0),
            ("Right bed", 272.0, -243.0, 82.0),
        ],
    ),
    (
        "Water",
        Tint::Blue,
        false,
        [152.0, -50.0, 85.0],
        &[
            ("Drip hoses", 297.0, -101.0, 89.0),
            ("Rain barrel", 297.0, -51.0, 96.0),
            ("Tap by the shed", 297.0, -1.0, 125.0),
        ],
    ),
    (
        "Seeds",
        Tint::Yellow,
        true,
        [-286.0, -298.0, 85.0],
        &[("Order by May", -450.0, -324.0, 104.0), ("Saved from last year", -509.0, -274.0, 163.0)],
    ),
    (
        "Helpers",
        Tint::Pink,
        true,
        [-311.0, -54.0, 103.0],
        &[
            ("Neighbours", -461.0, -105.0, 90.0),
            ("Saturday group", -490.0, -55.0, 119.0),
            ("School class", -476.0, -5.0, 105.0),
        ],
    ),
];

fn topic(text: &str, parent: Option<&Id>, order: f64, left: bool) -> Kind {
    let layout = parent.is_none().then_some(TreeLayout { auto: false, direction: TreeDirection::Both });
    Kind::Topic { text: text.into(), parent: parent.cloned(), order, collapsed: false, left, layout }
}

fn map(ws: &mut Workspace, project: &Id, note: &Id, task: &Id) {
    let canvas = ws.boards.create(Info { project: Some(project.clone()), ..Info::new("Garden map") });
    let mut draft = ws.boards.get_mut(&canvas).expect("it was just made").edit(Actor::Human, "Fill");
    let root = draft.put(Node::new(topic("The garden", None, 0.0, false), -114.0, -162.0).sized(156.0, 64.0));
    for (n, (name, tint, left, [x, y, w], leaves)) in BRANCHES.into_iter().enumerate() {
        let id = draft.put(Node::new(topic(name, Some(&root), n as f64, left), x, y).sized(w, 40.0).tinted(tint));
        for (at, (leaf, x, y, w)) in leaves.iter().enumerate() {
            draft.put(Node::new(topic(leaf, Some(&id), at as f64, left), *x, *y).sized(*w, 37.0).tinted(tint));
        }
    }
    let mut last = None;
    for (x, tint, text) in [
        (-500.0, Tint::Yellow, "Is the old pump still working?"),
        (-304.0, Tint::Green, "Beans climb up the corn, so plant them side by side"),
        (-108.0, Tint::Orange, "South wall: sun from ten until four"),
    ] {
        let sticky = Node::new(Kind::Sticky { text: text.into() }, x, 148.0);
        last = Some(draft.put(sticky.sized(176.0, 164.0).tinted(tint)));
    }
    let item = |kind, id: &Id, title: &str| Kind::Item { target: Ref::new(kind, id.clone()), title: title.into() };
    let note = draft.put(Node::new(item(RefKind::Note, note, "Bed layout"), 188.0, 142.0).sized(252.0, 119.0));
    draft.put(Node::new(item(RefKind::Task, task, "Draw the beds"), 188.0, 274.0).sized(252.0, 42.0));
    draft.put_edge(Edge { route: Route::Curve, ..Edge::new(End::on(last.expect("a note")), End::on(note)) });
    draft.commit().expect("the objects are valid");
}

fn plan(ws: &mut Workspace) {
    let canvas = ws.boards.create(Info::new("Studio wall"));
    let mut draft = ws.boards.get_mut(&canvas).expect("it was just made").edit(Actor::Human, "Fill");
    for (n, (tint, text)) in [
        (Tint::Orange, "Print on Tuesdays"),
        (Tint::Pink, "Hare, but smaller"),
        (Tint::Teal, "Ask about the big table"),
        (Tint::Purple, "Shelves up to the window"),
        (Tint::Yellow, "Open studios: first weekend"),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, y) = ((n % 3) as f64 * 200.0, (n / 3) as f64 * 190.0);
        draft.put(Node::new(Kind::Sticky { text: text.into() }, x, y).sized(176.0, 164.0).tinted(tint));
    }
    draft.commit().expect("the objects are valid");
}

fn main() {
    let folder = std::env::args().nth(1).expect("a folder to fill");
    let folder = Path::new(&folder);
    let mut ws = Workspace::open(folder, Writer::inline()).expect("the folder can be opened");
    let today = time::today();
    let on = |days: i64| time::add_days(today, days);
    let project = |name: &str, color, about: &str| Project { description: about.into(), ..Project::new(name, color) };
    let garden = ws.put(
        "Add",
        project("Garden plan", Tint::Green, "A vegetable garden behind the house, ready to plant in spring."),
    );
    let cards = ws.put("Add", project("Spring cards", Tint::Orange, "Four cards, printed by hand."));
    let studio = ws.put("Add", project("Studio move", Tint::Purple, "Out of the cellar, into the light."));

    let step = |title: &str, done| Subtask { done, ..Subtask::new(title) };
    let none = Priority::None;
    let mut draw = None;
    for (title, due, priority, project, steps) in [
        ("Ask about the greenhouse key", Some(-1), none, &garden, vec![]),
        ("Choose the envelope colour", Some(0), Priority::High, &cards, vec![]),
        (
            "Draw the beds to scale",
            Some(0),
            Priority::Medium,
            &garden,
            vec![
                step("Measure the long wall", true),
                step("Mark the tap and the drain", false),
                step("Try the path at 60 cm", false),
            ],
        ),
        ("Send the proof to the printer", Some(0), none, &cards, vec![]),
        ("Water the seedlings", Some(0), none, &garden, vec![]),
        ("Book the van", Some(1), none, &studio, vec![]),
        ("Order seed potatoes", Some(1), Priority::High, &garden, vec![]),
        ("Move the path", Some(2), none, &garden, vec![]),
        ("Fix the rain barrel", Some(7), none, &garden, vec![]),
        ("Compare drip hoses", None, none, &garden, vec![]),
        ("Paint the plant labels", None, none, &garden, vec![]),
        ("Measure the new shelves", None, none, &studio, vec![]),
        ("Write the open studios sign", None, Priority::High, &cards, vec![]),
    ] {
        let due = due.map(on);
        let id =
            ws.put("Add", Task { due, priority, project: Some(project.clone()), subtasks: steps, ..Task::new(title) });
        draw = draw.or((title == "Draw the beds to scale").then_some(id));
    }
    let done = [
        (
            &garden,
            vec!["Order compost", "Clear the south wall", "Sharpen the spade", "Sort the seeds", "Find the hose"],
        ),
        (
            &cards,
            vec![
                "Pay the paper invoice",
                "Sketch the hare",
                "Cut the first block",
                "Choose the paper",
                "Test the green",
                "Fold ten blanks",
                "Ask for a quote",
            ],
        ),
    ];
    for (project, titles) in done {
        for (n, title) in titles.into_iter().enumerate() {
            let at = time::now() - jiff::Span::new().hours(if n == 0 { 1 } else { 40 * n as i64 });
            ws.put("Add", Task { project: Some(project.clone()), done: Some(at), ..Task::new(title) });
        }
    }

    let mut old = Vec::new();
    let beds = ws.pages.create(Shelf::Notes, "Garden", "Bed layout", BEDS);
    ws.pages.edit(&beds, |p| (p.project, p.tags) = (Some(garden.clone()), vec!["beds".into()]));
    for (folder, title, text, hours) in NOTES {
        let id = ws.pages.create(Shelf::Notes, folder, title, text);
        let project = match folder {
            "Garden" => Some(garden.clone()),
            "Studio" => Some(cards.clone()),
            _ => None,
        };
        ws.pages.edit(&id, |p| p.project = project);
        old.push((id, hours));
    }
    for (title, text) in [
        ("Community garden rules", "Water early. Close the gate. Share the tools.\n"),
        ("Studio lease", "Two years, with the option of a third. The heating is included.\n"),
    ] {
        ws.pages.create(Shelf::Documents, "", title, text);
    }
    let draw = draw.expect("a task of the list");
    let link = Ref::new(RefKind::Note, beds.clone());
    ws.change::<Task>("Change", &draw, |t| {
        t.links = vec![link.clone()];
        t.description = "One square is 10 cm. Leave room for the barrow between the long bed and the wall.".into();
    });
    let path = ws.tasks.items().iter().find(|t| t.title == "Move the path").map(|t| t.id.clone());
    ws.change::<Task>("Change", &path.expect("a task of the list"), |t| t.links = vec![link.clone()]);
    map(&mut ws, &garden, &beds, &draw);
    plan(&mut ws);

    let zone = time::zone_name(&time::local_zone());
    let days = |n: i64| n - i64::from(today.weekday().to_monday_zero_offset());
    for (title, day, from, to, color, place) in [
        ("Open the studio", 0, (8, 30), (9, 30), Tint::Yellow, ""),
        ("Proof check", 0, (11, 0), (12, 15), Tint::Orange, "Print room"),
        ("Plant the raised beds", 0, (14, 30), (16, 15), Tint::Green, "Community garden"),
        ("Call the nursery", 0, (18, 0), (18, 30), Tint::Blue, ""),
        ("Planting workshop", 1, (10, 0), (12, 0), Tint::Green, "Community garden"),
        ("Pack the first orders", 1, (14, 0), (15, 30), Tint::Orange, "Print room"),
        ("Dinner with Mira", 2, (19, 0), (21, 0), Tint::Pink, ""),
        ("Swim", 3, (18, 0), (19, 30), Tint::Teal, ""),
        ("Week plan", days(0), (9, 0), (10, 0), Tint::Yellow, ""),
        ("Cut the paper stock", days(0), (13, 0), (15, 30), Tint::Orange, "Print room"),
        ("Call with the printer", days(1), (10, 0), (11, 30), Tint::Blue, ""),
        ("Sow the lettuce", days(1), (14, 0), (16, 0), Tint::Green, "Greenhouse"),
        ("First proofs", days(2), (9, 30), (12, 0), Tint::Orange, "Print room"),
        ("See the new room", days(2), (15, 0), (16, 0), Tint::Purple, ""),
        ("Dentist", days(9), (11, 0), (12, 0), Tint::Red, ""),
        ("Print the hare", days(-6), (10, 0), (13, 0), Tint::Orange, "Print room"),
    ] {
        let at = |(hour, minute): (i8, i8)| on(day).at(hour, minute, 0, 0);
        let event = Event::new(title, When::Time { start: at(from), end: at(to), zone: zone.clone() });
        let project = match color {
            Tint::Green => Some(garden.clone()),
            Tint::Orange => Some(cards.clone()),
            _ => None,
        };
        let links = if title == "Plant the raised beds" { vec![link.clone()] } else { Vec::new() };
        ws.put("Add", Event { color, location: place.into(), project, links, ..event });
    }
    let weekend = Event::new("Open studios weekend", When::Day { first: on(days(5)), last: on(days(6)) });
    ws.put("Add", Event { color: Tint::Pink, ..weekend });
    let cards = Ref::new(RefKind::Project, cards);
    let canvas = ws.boards.list().iter().find(|b| b.info.title == "Garden map").map(|b| b.info.id.clone());
    let map = Ref::new(RefKind::Canvas, canvas.expect("it was just made"));
    let text = Ref::new(RefKind::Note, old[0].0.clone());
    ws.set_state("recent", serde_json::json!([link, map, text, cards]));
    ws.save_and_wait().expect("everything is saved");

    // The files say when they were changed. A workspace of one minute has only one day.
    for (id, hours) in old {
        let Some(path) = ws.pages.get(&id).map(|p| ws.pages.root().join(p.path())) else { continue };
        let at = time::now() - jiff::Span::new().hours(hours);
        let text = std::fs::read_to_string(&path).expect("the file is there");
        let line = |l: &str| if l.starts_with("updated:") { format!("updated: {at}") } else { l.to_string() };
        let text: Vec<String> = text.lines().map(line).collect();
        std::fs::write(&path, text.join("\n") + "\n").expect("the file can be written");
    }
    println!("A small workspace in {}", folder.display());
}
