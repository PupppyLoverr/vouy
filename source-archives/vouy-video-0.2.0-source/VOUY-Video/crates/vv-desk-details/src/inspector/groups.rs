//! Which settings of a text stand together, and in what order. Settings that no group names still show, in the last one.

use vv_core::Value;
use vv_core::registry::Def;

pub struct Group {
    pub id: &'static str,
    pub name: &'static str,
    pub keys: &'static [&'static str],
}

const fn g(id: &'static str, name: &'static str, keys: &'static [&'static str]) -> Group {
    Group { id, name, keys }
}

pub const LETTERS: &[Group] = &[
    g(
        "text",
        "Text",
        &[
            "text", "from", "to", "progress", "decimals", "prefix", "suffix", "grouping", "font", "weight", "size", "place", "tracking", "line_height", "wrap",
            "max_words", "color", "stroke", "box_color", "highlight", "highlight_color",
        ],
    ),
    g(
        "letters",
        "Letters",
        &[
            "italic", "case", "align", "hold", "fill", "color2", "gradient_angle", "stroke_color", "stroke_only", "shadow_color", "shadow_blur", "shadow_offset",
            "box_padding", "box_radius",
        ],
    ),
    g("arrives", "Arrives and leaves", &["anim_in", "anim_in_time", "anim_out", "anim_out_time", "anim_by", "anim_order", "anim_overlap", "anim_amount"]),
];

/// Settings that few need. While they stand untouched they are drawn weaker.
pub const OPTIONAL: &[&str] = &[
    "crop_left", "crop_right", "crop_top", "crop_bottom", "corner_radius", "anchor", "skew", "flip_x", "flip_y", "spatial_curve", "auto_orient", "italic", "case", "hold",
    "stroke", "box_color", "shadow_color", "tracking", "line_height", "anim_in", "anim_out", "fade_in", "fade_out",
];

/// The settings that no group has.
pub fn rest(def: &'static Def) -> Vec<&'static str> {
    def.params.iter().map(|p| p.key).filter(|k| !LETTERS.iter().any(|g| g.keys.contains(k))).collect()
}

/// Whether a setting does anything now. The colour of the second gradient stop does nothing in a solid fill.
pub fn is_used(key: &str, value: &dyn Fn(&str) -> Option<Value>) -> bool {
    let is = |k: &str, v: &str| value(k).is_none_or(|x| x.text() == v);
    let more = |k: &str| value(k).is_none_or(|x| x.num() > 0.);
    let seen = |k: &str| value(k).is_none_or(|x| x.color()[3] > 0.);
    match key {
        "color2" | "gradient_angle" if value("fill").is_some() => is("fill", "gradient"),
        "stroke_color" | "stroke_only" if value("stroke").is_some() => more("stroke"),
        "shadow_blur" | "shadow_offset" if value("shadow_color").is_some() => seen("shadow_color"),
        "box_padding" | "box_radius" => seen("box_color"),
        "anim_in_time" => !is("anim_in", "none"),
        "anim_out_time" => !is("anim_out", "none"),
        "anim_by" | "anim_order" | "anim_overlap" | "anim_amount" => !is("anim_in", "none") || !is("anim_out", "none"),
        "highlight_color" => !is("highlight", "none"),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use vv_core::registry;

    #[test]
    fn nothing_is_lost_and_nothing_shows_twice() {
        for kind in ["title", "counter", "caption"] {
            let def = registry::generator(kind).unwrap();
            let named = LETTERS.iter().flat_map(|g| g.keys.iter().copied()).filter(|k| def.param(k).is_some());
            let keys: Vec<&str> = named.chain(rest(def)).collect();
            let once: HashSet<&str> = keys.iter().copied().collect();
            assert_eq!(keys.len(), once.len(), "{kind}");
            for p in &def.params {
                assert!(once.contains(p.key), "{kind}.{} has no row", p.key);
            }
        }
    }

    #[test]
    fn the_groups_know_only_settings_that_exist() {
        let all = ["title", "counter", "caption"].map(|k| registry::generator(k).unwrap());
        for k in LETTERS.iter().flat_map(|g| g.keys) {
            assert!(all.iter().any(|d| d.param(k).is_some()), "{k}");
        }
        for k in OPTIONAL {
            let here = registry::TRANSFORM.param(k).is_some() || registry::STRIP.param(k).is_some() || all.iter().any(|d| d.param(k).is_some());
            assert!(here, "{k}");
        }
    }

    #[test]
    fn settings_without_use_are_hidden() {
        let title = registry::generator("title").unwrap();
        let plain = |k: &str| title.param(k).map(|p| p.default_value());
        assert!(!is_used("color2", &plain) && !is_used("anim_in_time", &plain) && !is_used("stroke_color", &plain) && !is_used("box_padding", &plain));
        assert!(is_used("color", &plain) && is_used("stroke", &plain) && is_used("box_color", &plain));
        let lively = |k: &str| if k == "anim_out" { Some("fade".into()) } else { plain(k) };
        assert!(is_used("anim_out_time", &lively) && is_used("anim_by", &lively) && !is_used("anim_in_time", &lively));
        // A gradient generator has a second colour, but no fill to choose.
        let gradient = registry::generator("gradient").unwrap();
        assert!(is_used("color2", &|k: &str| gradient.param(k).map(|p| p.default_value())));
    }
}
