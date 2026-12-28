use super::attachments::{MAX_FILE_BYTES, Store, file_name, read_inside, read_limited, stem_of};
use super::{LISTED, clean_title};
use crate::canvas::vouyboard::{self, Imported};
use crate::canvas::{Board, Edge, Info, Kind, Node, shelf};
use crate::store::Notice;
use crate::{Actor, Id, Ref, RefKind, Workspace, fsx};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    format: String,
}

/// What a canvas file holds, before it is checked and added.
struct NewCanvas {
    info: Info,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    skipped: Vec<String>,
}

/// Opens a canvas file of this app or a `.vouyboard.json` as a new canvas.
/// What could not be taken over is listed in the notices.
pub fn canvas(ws: &mut Workspace, from: &Path) -> Result<Id, String> {
    let name = file_name(from);
    let mut store = Store::open(&ws.attachments());
    let result = read_limited(from, MAX_FILE_BYTES)
        .and_then(|bytes| {
            let is_own = serde_json::from_slice::<Head>(&bytes).is_ok_and(|h| h.format == shelf::FORMAT);
            if is_own {
                return own_canvas(from, &bytes, &mut store);
            }
            Ok(foreign_canvas(from, vouyboard::import(&bytes)?, &mut store))
        })
        .and_then(|new| add_canvas(ws, new));
    match result {
        Ok((id, skipped)) => {
            if !skipped.is_empty() {
                let list = skipped.iter().take(LISTED).cloned().collect::<Vec<_>>().join(", ");
                ws.notices.push(Notice::info(format!("Not everything in {name} could be opened: {list}.")));
            }
            Ok(id)
        }
        Err(problem) => {
            store.undo();
            let problem = if problem.is_empty() { "this is not a canvas file" } else { &problem };
            Err(format!("Could not open {name}: {problem}"))
        }
    }
}

/// Reads a canvas file and, when it is inside another workspace, the newest
/// changes and the pictures next to it.
fn own_canvas(from: &Path, bytes: &[u8], store: &mut Store) -> Result<NewCanvas, String> {
    let is_in_place = from.file_name().is_some_and(|n| n == "canvas.json");
    let journal = if is_in_place { fs::read(from.with_file_name("journal.log")).ok() } else { None };
    let (board, damaged) = shelf::parse_with_journal(bytes, &journal.unwrap_or_default())?;
    let mut new = NewCanvas::of(&board);
    if damaged > 0 {
        new.skipped.push(format!("{damaged} damaged object(s)"));
    }
    let root = from.canonicalize().ok().and_then(|p| p.ancestors().nth(3).map(Path::to_path_buf));
    if let Some(root) = root.filter(|r| r.join("workspace.json").is_file()) {
        let pictures = root.join("attachments");
        new.store_images(store, |file| read_inside(&pictures, file, MAX_FILE_BYTES));
    }
    Ok(new)
}

fn foreign_canvas(from: &Path, read: Imported, store: &mut Store) -> NewCanvas {
    let mut new = NewCanvas::of(&read.board);
    new.skipped = read.skipped;
    new.info.title = read.title;
    if new.info.title.trim().is_empty() {
        new.info.title = stem_of(Path::new(&stem_of(from)));
    }
    let images: HashMap<String, Vec<u8>> = read.images.into_iter().collect();
    new.store_images(store, |file| images.get(file).cloned().ok_or("the picture is not in the file".into()));
    new
}

impl NewCanvas {
    fn of(board: &Board) -> Self {
        Self {
            info: board.info().clone(),
            nodes: board.nodes().cloned().collect(),
            edges: board.edges().cloned().collect(),
            skipped: Vec::new(),
        }
    }

    /// Stores the pictures as attachments and uses their new names.
    fn store_images(&mut self, store: &mut Store, read: impl Fn(&str) -> Result<Vec<u8>, String>) {
        let mut names: HashMap<String, Result<String, String>> = HashMap::new();
        for node in &mut self.nodes {
            let Kind::Image { file, .. } = &mut node.kind else { continue };
            let stored = names.entry(file.clone()).or_insert_with_key(|file| {
                let stored = read(file).and_then(|bytes| store.put(&bytes, file));
                if let Err(problem) = &stored {
                    self.skipped.push(format!("{file} ({problem})"));
                }
                stored
            });
            if let Ok(name) = stored {
                *file = name.clone();
            }
        }
    }

    fn build(self) -> Result<Board, String> {
        let mut board = Board::new(self.info);
        let mut draft = board.edit(Actor::Human, "Import");
        for node in self.nodes {
            draft.put(node);
        }
        for edge in self.edges {
            draft.put_edge(edge);
        }
        draft.commit().map_err(|invalid| invalid.reason)?;
        Ok(board)
    }
}

fn add_canvas(ws: &mut Workspace, mut new: NewCanvas) -> Result<(Id, Vec<String>), String> {
    let old = Ref::new(RefKind::Canvas, new.info.id.clone());
    // The folder may hold a canvas that could not be opened.
    let is_known = ws.boards.summary(&old.id).is_some() || ws.boards.dir().join(old.id.as_str()).exists();
    if is_known || ws.trash.entries().iter().any(|e| e.item == old.id) {
        new.info.id = Id::new("c");
    }
    let id = new.info.id.clone();
    let this = Ref::new(RefKind::Canvas, id.clone());
    let title = clean_title(&new.info.title);
    new.info.title = if title.is_empty() { "Untitled".into() } else { title };
    new.info.project = new.info.project.take().filter(|p| ws.projects.get(p).is_some());
    for node in &mut new.nodes {
        node.links.iter_mut().filter(|l| **l == old).for_each(|l| *l = this.clone());
        node.links.retain(|link| *link == this || ws.title_of(link).is_some());
        if let Kind::Item { target, .. } = &mut node.kind
            && *target == old
        {
            *target = this.clone();
        }
    }
    let skipped = std::mem::take(&mut new.skipped);
    let board = new.build()?;
    let dir = ws.boards.dir().join(id.as_str());
    let written = fsx::write_atomic(&dir.join("canvas.json"), &shelf::snapshot_bytes(&board));
    let result = match written {
        Ok(()) if ws.boards.adopt(&id, &mut ws.notices) => return Ok((id, skipped)),
        Ok(()) => "it could not be read back after copying".to_string(),
        Err(error) => error.to_string(),
    };
    let _ = fs::remove_dir_all(dir);
    Err(result)
}

#[cfg(test)]
mod tests {
    use super::super::attachment_bytes;
    use super::super::tests::{PNG, workspace};
    use super::*;
    use crate::canvas::{End, Limits};
    use crate::fsx::scratch;
    use crate::store::Writer;
    use crate::tasks::Task;

    fn sample(ws: &mut Workspace) -> (Id, Id, Id) {
        let picture = attachment_bytes(ws, PNG, "map.png").unwrap();
        let task = ws.put("Add", Task::new("Call"));
        let info = Info { tags: vec!["trip".into()], description: "Where to go".into(), ..Info::new("Trip") };
        let canvas = ws.boards.create(info);
        let mut draft = ws.boards.get_mut(&canvas).unwrap().edit(Actor::Human, "Add");
        let group = draft.put(Node::new(Kind::Group { title: "All".into() }, 0.0, 0.0));
        let image = Node::new(Kind::Image { file: picture, alt: "Map".into() }, 10.0, 10.0);
        let image = draft.put(Node { group: Some(group), links: vec![Ref::new(RefKind::Task, task)], ..image });
        let target = Ref::new(RefKind::Canvas, canvas.clone());
        let item = draft.put(Node::new(Kind::Item { target, title: "Trip".into() }, 0.0, 0.0));
        draft.put_edge(Edge { label: "to".into(), ..Edge::new(End::on(image.clone()), End::on(item.clone())) });
        draft.commit().unwrap();
        ws.save_and_wait().unwrap();
        (canvas, image, item)
    }

    #[test]
    fn a_canvas_of_another_workspace_comes_with_its_pictures_and_last_changes() {
        let mut from = workspace("canvas-from");
        let (canvas, image, item) = sample(&mut from);
        let mut draft = from.boards.get_mut(&canvas).unwrap().edit(Actor::Human, "Add");
        let late = draft.put(Node::new(Kind::Sticky { text: "Only in the journal".into() }, 0.0, 0.0));
        draft.commit().unwrap();
        from.save_and_wait().unwrap();
        let file = from.boards.dir().join(canvas.as_str()).join("canvas.json");
        assert!(!fs::read_to_string(&file).unwrap().contains("Only in the journal"));

        let mut ws = workspace("canvas-to");
        attachment_bytes(&mut ws, b"another picture", "map.png").unwrap();
        let first = super::canvas(&mut ws, &file).unwrap();
        let second = super::canvas(&mut ws, &file).unwrap();
        assert_eq!(first, canvas);
        assert_ne!(second, canvas);
        for id in [first, second] {
            let info = ws.boards.summary(&id).unwrap().info.clone();
            assert_eq!((info.title.as_str(), info.description.as_str()), ("Trip", "Where to go"));
            assert_eq!(info.tags, ["trip"]);
            let board = ws.boards.open(&id, &mut Vec::new()).unwrap();
            assert_eq!((board.len(), board.edges().count()), (4, 1));
            assert!(board.node(&late).is_some() && !board.can_undo());
            let node = board.node(&image).unwrap();
            assert!(matches!(&node.kind, Kind::Image { file, .. } if file == "map-2.png"));
            assert!(node.links.is_empty() && node.group.is_some());
            let target = Ref::new(RefKind::Canvas, id.clone());
            assert!(matches!(&board.node(&item).unwrap().kind, Kind::Item { target: t, .. } if *t == target));
        }
        assert_eq!(fs::read(ws.attachments().join("map-2.png")).unwrap(), PNG);
        assert!(ws.notices.is_empty());
    }

    #[test]
    fn a_board_of_another_app_brings_the_pictures_inside_it() {
        let mut ws = workspace("canvas-foreign");
        let mut board = Board::new(Info::new(""));
        let mut draft = board.edit(Actor::Human, "Add");
        for file in ["one.png", "one.png", "gone.png"] {
            draft.put(Node::new(Kind::Image { file: file.into(), alt: String::new() }, 0.0, 0.0));
        }
        draft.commit().unwrap();
        attachment_bytes(&mut ws, b"mine", "one.png").unwrap();
        let read = Imported {
            title: " ".into(),
            board,
            images: vec![("one.png".into(), PNG.to_vec())],
            skipped: vec!["a video".into()],
        };
        let mut store = Store::open(&ws.attachments());
        let new = foreign_canvas(Path::new("/x/My board.vouyboard.json"), read, &mut store);
        let (id, skipped) = add_canvas(&mut ws, new).unwrap();
        assert_eq!(skipped, ["a video", "gone.png (the picture is not in the file)"]);
        assert_eq!(ws.boards.summary(&id).unwrap().info.title, "My board");
        let board = ws.boards.open(&id, &mut Vec::new()).unwrap();
        let mut files: Vec<_> = board
            .nodes()
            .filter_map(|n| if let Kind::Image { file, .. } = &n.kind { Some(file.clone()) } else { None })
            .collect();
        files.sort();
        assert_eq!(files, ["gone.png", "one-2.png", "one-2.png"]);
    }

    #[test]
    fn damaged_objects_are_left_out_and_reported() {
        let mut ws = workspace("canvas-damaged");
        let (canvas, image, _) = sample(&mut ws);
        let file = ws.boards.dir().join(canvas.as_str()).join("canvas.json");
        let mut json: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        for node in json["nodes"].as_array_mut().unwrap() {
            if node["id"] == image.as_str() {
                node["w"] = serde_json::json!(Limits::SIZE * 2.0);
            }
        }
        let copy = fsx::scratch("canvas-damaged-file").join("trip.json");
        fs::write(&copy, json.to_string()).unwrap();
        let id = super::canvas(&mut ws, &copy).unwrap();
        let board = ws.boards.open(&id, &mut Vec::new()).unwrap();
        assert_eq!((board.len(), board.edges().count()), (2, 0));
        assert!(
            ws.notices.iter().any(|n| n.text.contains("Not everything in trip.json could be opened: ")),
            "{:?}",
            ws.notices
        );
    }

    #[test]
    fn other_files_are_refused_and_leave_nothing() {
        let mut ws = workspace("canvas-refused");
        let dir = fsx::scratch("canvas-refused-files");
        for (name, text) in
            [("a.json", "{}"), ("b.json", "not json"), ("c.json", "{\"format\":\"aevora-canvas\",\"version\":99}")]
        {
            fs::write(dir.join(name), text).unwrap();
            let problem = super::canvas(&mut ws, &dir.join(name)).unwrap_err();
            assert!(problem.starts_with(&format!("Could not open {name}: ")) && !problem.ends_with(": "), "{problem}");
        }
        assert!(ws.boards.list().is_empty());
    }

    #[test]
    fn a_canvas_that_did_not_load_is_not_replaced() {
        let dir = scratch("canvas-newer");
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        let (canvas, ..) = sample(&mut ws);
        drop(ws);
        let place = dir.join("canvases").join(canvas.as_str());
        let text = fs::read_to_string(place.join("canvas.json")).unwrap();
        let copy = scratch("canvas-copy").join("copy.json");
        fs::write(&copy, &text).unwrap();
        let newer = text.replacen("\"version\": 1", "\"version\": 1000", 1);
        assert_ne!(newer, text);
        fs::write(place.join("canvas.json"), &newer).unwrap();
        fs::remove_file(place.join("summary.json")).unwrap();
        let mut ws = Workspace::open(&dir, Writer::inline()).unwrap();
        assert!(ws.boards.summary(&canvas).is_none());
        assert_ne!(super::canvas(&mut ws, &copy).unwrap(), canvas);
        assert_eq!(fs::read_to_string(place.join("canvas.json")).unwrap(), newer);
    }

    #[cfg(unix)]
    #[test]
    fn a_picture_that_is_a_link_to_elsewhere_is_not_copied() {
        let mut from = workspace("canvas-link-from");
        let (canvas, ..) = sample(&mut from);
        let picture = from.attachments().join("map.png");
        let secret = scratch("canvas-secret").join("secret");
        fs::write(&secret, "secret").unwrap();
        fs::remove_file(&picture).unwrap();
        std::os::unix::fs::symlink(&secret, &picture).unwrap();
        let mut ws = workspace("canvas-link-to");
        super::canvas(&mut ws, &from.boards.dir().join(canvas.as_str()).join("canvas.json")).unwrap();
        assert_eq!(fs::read_dir(ws.attachments()).unwrap().count(), 0);
        assert!(ws.notices[0].text.contains("map.png"), "{:?}", ws.notices);
    }
}
