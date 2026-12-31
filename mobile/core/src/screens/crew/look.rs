use super::data::{Mate, Person};
use crate::app::{App, CrewStyle, Theme};
use crate::kit;
use crate::ui::{Color, Node, hex, image};

pub const FURS: [(&str, &str, u32); 8] = [
    ("fur-teal", "Teal", 0x1d9f8c),
    ("fur-orange", "Orange", 0xe0812c),
    ("fur-blue", "Blue", 0x2f7fd8),
    ("fur-lime", "Lime", 0x9dbb35),
    ("fur-red", "Red", 0xc42e55),
    ("fur-violet", "Violet", 0x7060cf),
    ("fur-gold", "Gold", 0xd9a326),
    ("fur-pink", "Pink", 0xe58db0),
];

pub const HEADS: [&str; 6] = ["none", "beanie", "cap", "crown", "headphones", "party"];

pub fn key(id: &str) -> &str {
    id.strip_prefix("crew:").unwrap_or(id)
}

pub fn parse_hex(s: &str) -> Option<Color> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    u32::from_str_radix(s, 16).ok().map(hex)
}

fn fur_part(fur: &str) -> &str {
    let name = fur.strip_prefix("fur-").unwrap_or(fur);
    if FURS.iter().any(|(f, _, _)| f.strip_prefix("fur-") == Some(name)) && name != "teal" { name } else { "" }
}

pub fn head_name(hat: Option<&String>) -> &str {
    hat.map(String::as_str).filter(|h| HEADS.contains(h)).unwrap_or("none")
}

pub fn small_src(fur: &str, hat: Option<&String>) -> String {
    let part = fur_part(fur);
    let head = head_name(hat);
    if part.is_empty() { format!("asset:hat-{head}") } else { format!("asset:hat-{head}-{part}") }
}

fn new_back(dark: bool) -> Color {
    hex(if dark { 0x0c2e29 } else { 0xcfeee9 })
}

pub fn colour(m: &Mate) -> Color {
    if m.ready { kit::crew_color(key(&m.id)) } else { parse_hex(&m.colour).unwrap_or_else(|| kit::crew_color(&m.id)) }
}

pub fn face(cx: &mut App, m: &Mate, size: f32, busy: bool) -> Node {
    if m.ready {
        return kit::head(cx, key(&m.id), size, busy);
    }
    if cx.style().crew == CrewStyle::Simple {
        return kit::flat_head_in("new", colour(m), size);
    }
    made(cx, &m.fur, m.hats.head.as_ref(), size)
}

pub fn made(cx: &App, fur: &str, hat: Option<&String>, size: f32) -> Node {
    image(small_src(fur, hat)).size(size).shrink0().round(size / 2.).bg(new_back(cx.t.dark))
}

pub fn person(cx: &mut App, p: &Person, mates: &[Mate], size: f32) -> Node {
    match mates.iter().find(|m| m.id == p.id) {
        Some(m) => face(cx, &m.clone(), size, false),
        None if kit::known_crew(key(&p.id)) => kit::head(cx, key(&p.id), size, false),
        None => made(cx, "fur-teal", None, size),
    }
}

pub fn big(cx: &mut App, m: &Mate, w: f32) -> Node {
    if m.ready {
        return kit::big_head(cx, key(&m.id), w);
    }
    big_made(cx, &m.fur, m.hats.head.as_ref(), colour(m), w)
}

pub fn big_made(cx: &mut App, fur: &str, hat: Option<&String>, color: Color, w: f32) -> Node {
    if cx.style().crew == CrewStyle::Simple {
        return kit::flat_head_in("new", color, w / 1.7);
    }
    if head_name(hat) == "beanie" {
        let part = fur_part(fur);
        let src = if part.is_empty() { "asset:crew-new-big".to_string() } else { format!("asset:crew-new-big-{part}") };
        return image(src).wh(w, w * 496. / 600.).shrink0();
    }
    let size = w * 0.74;
    crate::ui::center().wh(w, w * 496. / 600.).child(image(small_src(fur, hat)).size(size).shrink0())
}

pub fn wave_of(m: Option<&Mate>) -> &'static str {
    let Some(m) = m else { return "blue" };
    match key(&m.id) {
        "scout" => "scout",
        "maker" => "maker",
        "critic" => "critic",
        "tester" => "tester",
        "writer" => "writer",
        "keeper" => "keeper",
        _ => match fur_part(&m.fur) {
            "orange" => "scout",
            "lime" => "tester",
            "red" | "pink" => "writer",
            "violet" => "keeper",
            "gold" => "amber",
            _ => "blue",
        },
    }
}

pub fn name_color(t: &Theme, m: Option<&Mate>, id: &str) -> Color {
    let dark = t.dark;
    let pick = |d: u32, l: u32| hex(if dark { d } else { l });
    match key(id) {
        "scout" => pick(0xf0a050, 0xb8621e),
        "maker" => pick(0x62a8f5, 0x2f6fd0),
        "critic" => pick(0xc4c0ba, 0x6e6a64),
        "tester" => pick(0xb6cf45, 0x5f7f12),
        "writer" => pick(0xf2688e, 0xc43a66),
        "keeper" => pick(0xa293f5, 0x6a55d0),
        _ => m.map_or(t.muted, colour),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_follow_fur_and_hat() {
        assert_eq!(small_src("fur-teal", None), "asset:hat-none");
        assert_eq!(small_src("fur-orange", Some(&"cap".into())), "asset:hat-cap-orange");
        assert_eq!(small_src("fur-plaid", Some(&"tophat".into())), "asset:hat-none");
        assert_eq!(key("crew:scout"), "scout");
        assert_eq!(parse_hex("#1D9F8C"), Some(hex(0x1d9f8c)));
        assert_eq!(parse_hex("nope"), None);
    }
}
