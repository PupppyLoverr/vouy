//! What agents read before they design.

const ALL: [(&str, &str, &str); 8] = [
    ("layout", "Frames, spacing, alignment and hierarchy", include_str!("../skills/layout.md")),
    ("type", "Sizes, weights, line height and wording", include_str!("../skills/type.md")),
    ("color", "Palettes, variables, contrast and dark mode", include_str!("../skills/color.md")),
    ("components", "Reusable parts, variants and states", include_str!("../skills/components.md")),
    ("design-systems", "Variables, styles and a set of components", include_str!("../skills/design-systems.md")),
    ("websites", "Landing pages and sites that export to HTML", include_str!("../skills/websites.md")),
    ("motion", "Animations and transitions", include_str!("../skills/motion.md")),
    ("screenshots", "Rebuilding a picture of a screen as a design", include_str!("../skills/screenshots.md")),
];

pub fn names() -> Vec<&'static str> {
    ALL.iter().map(|s| s.0).collect()
}

pub fn text(name: &str) -> Option<&'static str> {
    ALL.iter().find(|s| s.0 == name).map(|s| s.2)
}

pub(crate) fn index() -> String {
    ALL.iter().map(|(name, about, _)| format!("- {name}: {about}\n")).collect()
}
