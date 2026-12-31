use serde_json::{Value, json};

const READY: [(&str, &str); 7] = [
    ("vouy", "fur-ink"),
    ("scout", "fur-orange+goggles"),
    ("maker", "fur-blue+headphones"),
    ("critic", "fur-snow+glasses"),
    ("tester", "fur-lime+antenna"),
    ("writer", "fur-red+beret"),
    ("keeper", "fur-violet+cap"),
];

const FURS: [(&str, &str, u32); 12] = [
    ("fur-ink", "Midnight", 0x232a3a),
    ("fur-blue", "Blue", 0x2f7fd8),
    ("fur-teal", "Teal", 0x1d9f8c),
    ("fur-mint", "Mint", 0x9cc9b0),
    ("fur-lime", "Lime", 0x9dbb35),
    ("fur-gold", "Gold", 0xd9a326),
    ("fur-orange", "Orange", 0xe0812c),
    ("fur-red", "Red", 0xc42e55),
    ("fur-pink", "Pink", 0xe58db0),
    ("fur-violet", "Violet", 0x7060cf),
    ("fur-cocoa", "Cocoa", 0x7a4a2a),
    ("fur-snow", "Snow", 0xc9c5bf),
];

const SLOTS: [(&str, &[(&str, &str)]); 4] = [
    ("neck", &[("cape", "Cape"), ("medal", "Medal"), ("bowtie", "Bow tie"), ("scarf", "Scarf")]),
    ("feet", &[("shoes", "Sneakers"), ("boots", "Rain boots")]),
    ("face", &[("glasses", "Glasses"), ("shades", "Sunglasses"), ("monocle", "Monocle")]),
    ("head", &[("beanie", "Beanie"), ("cap", "Cap"), ("beret", "Beret"), ("crown", "Crown"), ("wizard", "Wizard hat"), ("tophat", "Top hat"), ("party", "Party hat"), ("headphones", "Headphones"), ("goggles", "Goggles"), ("antenna", "Antenna"), ("bow", "Bow"), ("flower", "Flower")]),
];

pub struct Outfit {
    pub fur: &'static str,
    pub worn: [Option<&'static str>; 4],
}

impl Outfit {
    pub fn of(look: &str) -> Option<Self> {
        let parts = READY.iter().find(|(n, _)| *n == look).map_or(look, |(_, p)| p);
        let mut parts = parts.split('+');
        let first = parts.next()?;
        let fur = FURS.iter().find(|(n, ..)| *n == first)?.0;
        let mut worn = [None; 4];
        for p in parts {
            let (slot, name) = SLOTS.iter().enumerate().find_map(|(i, (_, all))| all.iter().find(|(n, _)| *n == p).map(|(n, _)| (i, *n)))?;
            if worn[slot].replace(name).is_some() {
                return None;
            }
        }
        Some(Self { fur, worn })
    }

    pub fn from_parts(fur: &str, hats: &Value) -> Option<Self> {
        let fur = FURS.iter().find(|(n, ..)| *n == fur)?.0;
        let mut worn = [None; 4];
        for (i, (slot, all)) in SLOTS.iter().enumerate() {
            if let Some(want) = hats[*slot].as_str().filter(|w| !w.is_empty()) {
                worn[i] = Some(all.iter().find(|(n, _)| *n == want)?.0);
            }
        }
        Some(Self { fur, worn })
    }

    pub fn look(&self) -> String {
        let mut out = self.fur.to_string();
        for w in self.worn.iter().flatten() {
            out.push('+');
            out.push_str(w);
        }
        READY.iter().find(|(_, p)| *p == out).map_or(out, |(n, _)| n.to_string())
    }

    pub fn colour(&self) -> String {
        FURS.iter().find(|(n, ..)| *n == self.fur).map(|(.., c)| format!("#{c:06X}")).unwrap_or_default()
    }

    pub fn hats(&self) -> Value {
        let mut v = json!({});
        for (i, (slot, _)) in SLOTS.iter().enumerate() {
            v[*slot] = json!(self.worn[i]);
        }
        v
    }
}

pub fn valid(look: &str) -> bool {
    Outfit::of(look).is_some()
}

pub fn shown(look: &str) -> Value {
    let o = Outfit::of(look).or_else(|| Outfit::of("vouy"));
    match o {
        Some(o) => json!({"look": look, "fur": o.fur, "colour": o.colour(), "hats": o.hats()}),
        None => json!({"look": look, "fur": null, "colour": null, "hats": {}}),
    }
}

pub fn choices() -> Value {
    let mut v = json!({"colours": FURS.iter().map(|(f, n, c)| json!({"fur": f, "name": n, "colour": format!("#{c:06X}")})).collect::<Vec<_>>()});
    for (slot, all) in SLOTS {
        v[slot] = json!(all.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>());
    }
    v
}

pub fn colour_number(look: &str) -> u32 {
    Outfit::of(look).and_then(|o| FURS.iter().find(|(n, ..)| *n == o.fur).map(|(.., c)| *c)).unwrap_or(0x3B82F6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_come_apart_and_go_back_together() {
        let scout = Outfit::of("scout").unwrap();
        assert_eq!(scout.fur, "fur-orange");
        assert_eq!(scout.hats()["head"], "goggles");
        assert_eq!(scout.look(), "scout");
        let pixel = Outfit::from_parts("fur-teal", &json!({"head": "beanie"})).unwrap();
        assert_eq!(pixel.look(), "fur-teal+beanie");
        assert_eq!(pixel.colour(), "#1D9F8C");
        assert!(Outfit::from_parts("fur-teal", &json!({"head": "laser"})).is_none());
        assert!(valid("fur-gold+bowtie+monocle+tophat") && !valid("fur-gold+crown+tophat") && !valid("nope"));
        assert_eq!(choices()["head"].as_array().unwrap().len(), 12);
    }
}
