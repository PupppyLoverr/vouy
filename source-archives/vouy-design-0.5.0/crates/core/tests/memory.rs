//! What a large design takes in memory, with a limit that fails when it grows.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use vouy_design_core::Editor;
use vouy_design_core::doc::{Document, Node, Rect, Vec2};
use vouy_design_core::render::{TileBudget, TileCache, Viewport};

struct Counted;

static USED: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the system allocator as it is.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        USED.fetch_add(l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        USED.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOCATOR: Counted = Counted;

const LAYERS: usize = 10_000;

/// One test, so that nothing else takes memory at the same time.
#[test]
fn ten_thousand_layers_stay_small() {
    let text = {
        let mut e = Editor::blank("t");
        let page = e.page();
        for i in 0..LAYERS {
            let r = Rect::new((i % 100) as f32 * 14., (i / 100) as f32 * 18., 12., 14.);
            let id = e.doc.alloc_id();
            let n = if i % 5 == 0 { Node::text(id, r, "Label", Default::default()) } else { Node::rectangle(id, r) };
            e.doc.nodes.insert(id, Node { parent: Some(page), ..n });
            e.doc.nodes.get_mut(&page).unwrap().children.push(id);
        }
        serde_json::to_string(&e.doc).unwrap()
    };

    let start = USED.load(Relaxed);
    let doc: Document = serde_json::from_str(&text).unwrap();
    let read = (USED.load(Relaxed) - start) / LAYERS;

    // Far away from the layers: only the index and the snapshot are made, no picture.
    let mut tiles = TileCache::new();
    let away = Viewport { offset: Vec2::new(90_000., 90_000.), ..Default::default() };
    tiles.render_tiles(&doc, doc.pages[0], &away, (64, 64), 1, TileBudget::unlimited());
    let drawn = (USED.load(Relaxed) - start) / LAYERS - read;

    let before = USED.load(Relaxed);
    let copy = doc.clone();
    let copied = (USED.load(Relaxed) - before) / LAYERS;

    println!("bytes for a layer: {read} in the document, {drawn} to draw it, {copied} in a copy");
    assert!(read <= 1_300, "{read}");
    assert!(drawn <= 400, "{drawn}");
    assert!(copied <= 48, "{copied}");
    drop(copy);
}
