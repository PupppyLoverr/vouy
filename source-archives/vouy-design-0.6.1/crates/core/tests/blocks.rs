//! Pictures of all blocks, for people who look at them. Set VOUY_DESIGN_SHOTS to a folder.

use std::path::PathBuf;

use vouy_design_core::blocks;
use vouy_design_core::doc::{NodeId, NodeKind};
use vouy_design_core::tools::{Format, What, render};

#[test]
fn every_block_can_be_drawn() {
    let folder = std::env::var_os("VOUY_DESIGN_SHOTS").map(PathBuf::from);
    let only = std::env::var("VOUY_DESIGN_BLOCK").ok();
    for b in blocks::all().iter().filter(|b| only.as_deref().is_none_or(|o| o.split(',').any(|o| o == b.id))) {
        for mode in ["light", "dark"] {
            let mut e = b.document().unwrap();
            let c = e.variable_collections()[0].clone();
            let id = c.modes.iter().find(|m| m.name == mode).unwrap().id.clone();
            let tops = e.page_node().children.clone();
            e.set_variable_mode(&tops, &c.id, Some(&id)).unwrap();
            assert!(tops.iter().all(|t| matches!(e.node(*t).unwrap().kind, NodeKind::Frame(_))));
            // Screens next to each other are too small in one picture.
            let sheets: Vec<Vec<NodeId>> = if folder.is_some() { tops.into_iter().map(|t| vec![t]).collect() } else { vec![tops] };
            for (i, sheet) in sheets.into_iter().enumerate() {
                let area = e.bounds_of(&sheet).unwrap();
                let scale = if folder.is_some() { (1800. / area.w.max(area.h)).min(1.5) } else { 0.1 };
                let png = render(e.doc.clone(), &What::Layers(sheet), Format::Png, scale).unwrap();
                if let Some(f) = &folder {
                    std::fs::create_dir_all(f).unwrap();
                    std::fs::write(f.join(format!("block-{}-{}-{mode}.png", b.id, i + 1)), png).unwrap();
                }
            }
        }
    }
}
