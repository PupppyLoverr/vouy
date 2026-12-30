//! Icons for `<icon name="search"/>`: lines on a grid of 24, drawn for this app.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use vds_doc::{Affine, Node, NodeKind, Path, PathCmd, Vec2, VectorNetwork};

pub const SIDE: f32 = 24.;
const PREFIX: &str = "icon/";
const LIST: &str = include_str!("icons.txt");

type Drawn = (Vec<Path>, Option<VectorNetwork>);

fn sources() -> impl Iterator<Item = (&'static str, &'static str)> {
    LIST.lines().filter_map(|l| l.split_once(' '))
}

/// Other words for the same icon.
const ALSO: [(&str, &str); 30] = [
    ("profile", "user"),
    ("account", "user"),
    ("person", "user"),
    ("people", "users"),
    ("notifications", "bell"),
    ("notification", "bell"),
    ("sliders", "settings"),
    ("gear", "settings"),
    ("cog", "settings"),
    ("x", "close"),
    ("add", "plus"),
    ("back", "arrow-left"),
    ("email", "mail"),
    ("chat", "message"),
    ("comment", "message"),
    ("photo", "image"),
    ("picture", "image"),
    ("delete", "trash"),
    ("pencil", "edit"),
    ("location", "map-pin"),
    ("pin", "map-pin"),
    ("wallet", "card"),
    ("credit-card", "card"),
    ("activity", "trend"),
    ("bar-chart", "chart"),
    ("lightning", "bolt"),
    ("zap", "bolt"),
    ("warning", "alert"),
    ("logout", "log-out"),
    ("shopping-cart", "cart"),
];

pub fn names() -> Vec<&'static str> {
    sources().map(|s| s.0).collect()
}

fn drawn(name: &str) -> Option<&'static Drawn> {
    static DRAWN: LazyLock<BTreeMap<&'static str, Drawn>> = LazyLock::new(|| {
        let read = |d: &str| {
            let n = crate::tools::path::layer(d).ok()?;
            let NodeKind::Vector { paths, mut network } = n.kind else { return None };
            network.as_mut()?.translate(Vec2::new(n.transform.tx, n.transform.ty));
            Some((network.as_ref().map_or(paths, |net| net.to_paths()), network))
        };
        sources().filter_map(|(name, d)| Some((name, read(d)?))).collect()
    });
    DRAWN.get(name)
}

/// The name that the list has for `name`.
pub fn find(name: &str) -> Option<&'static str> {
    let name = name.trim().to_ascii_lowercase().replace('_', "-");
    let name = ALSO.iter().find(|(a, _)| *a == name).map_or(name.as_str(), |(_, n)| n);
    sources().map(|s| s.0).find(|n| *n == name)
}

/// Gives a vector layer the lines of an icon, for its size.
pub fn draw(n: &mut Node, name: &str) -> Result<(), String> {
    let found = find(name).and_then(|name| Some((name, drawn(name)?)));
    let (name, (paths, network)) = found.ok_or_else(|| {
        let near = super::hint(name, names());
        format!("there is no icon \"{name}\".{near} design_guide lists them. For another drawing use <svg>")
    })?;
    let scale = Affine { a: n.size.x / SIDE, d: n.size.y / SIDE, ..Affine::IDENTITY };
    let network = network.as_ref().map(|net| net.transformed(&scale));
    n.kind = NodeKind::Vector { paths: network.as_ref().map_or_else(|| paths.clone(), |net| net.to_paths()), network };
    n.name = format!("{PREFIX}{name}");
    Ok(())
}

/// The icon that a layer shows, unless its lines were changed.
pub fn name_of(n: &Node) -> Option<&'static str> {
    let NodeKind::Vector { paths, .. } = &n.kind else { return None };
    let name = find(n.name.strip_prefix(PREFIX)?)?;
    let (own, _) = drawn(name)?;
    let (sx, sy) = (n.size.x / SIDE, n.size.y / SIDE);
    let ends = |paths: &[Path]| paths.iter().flat_map(|p| &p.cmds).filter_map(end).collect::<Vec<Vec2>>();
    let (a, b) = (ends(paths), ends(own));
    let near = |(p, q): (&Vec2, &Vec2)| (p.x - q.x * sx).abs() < 0.05 * sx.max(1.) && (p.y - q.y * sy).abs() < 0.05 * sy.max(1.);
    let plain = n.fills.is_empty() && n.stroke.align == vds_doc::StrokeAlign::Center && n.stroke.side_weights.is_none();
    (plain && a.len() == b.len() && a.iter().zip(&b).all(near)).then_some(name)
}

fn end(c: &PathCmd) -> Option<Vec2> {
    match c {
        PathCmd::MoveTo(p) | PathCmd::LineTo(p) | PathCmd::QuadTo(_, p) | PathCmd::CubicTo(_, _, p) => Some(*p),
        PathCmd::Close => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_inside_its_box() {
        for (name, d) in sources() {
            let (paths, _) = drawn(name).unwrap_or_else(|| panic!("{name}: {d}"));
            for p in paths.iter().flat_map(|p| &p.cmds).filter_map(end) {
                assert!((1.5..=22.5).contains(&p.x) && (1.5..=22.5).contains(&p.y), "{name} {p:?}");
            }
            let mut n = super::super::attrs::fresh("icon").unwrap();
            n.size = Vec2::new(40., 40.);
            draw(&mut n, name).unwrap();
            assert_eq!(name_of(&n), Some(name));
            n.name = "icon/other".into();
            assert_eq!(name_of(&n), None);
        }
        for (_, name) in ALSO {
            assert!(find(name) == Some(name), "{name}");
        }
        assert!(drawn("home").is_some() && find("Gear") == Some("settings"));
    }
}
