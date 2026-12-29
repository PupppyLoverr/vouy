//! The common classes of Tailwind CSS, for pages that leave making their rules to its script.

use std::rc::Rc;

use super::css::{Decl, Screen, declarations};

/// What Tailwind takes away from the looks that browsers give.
pub const RESET: &str = "
*, ::before, ::after { box-sizing: border-box; border-width: 0; border-style: solid; border-color: #e5e7eb }
html { line-height: 1.5; font-family: ui-sans-serif, system-ui, sans-serif }
body { margin: 0; line-height: inherit } h1, h2, h3, h4, h5, h6 { font-size: inherit; font-weight: inherit }
a { color: inherit; text-decoration: inherit } blockquote, dl, dd, h1, h2, h3, h4, h5, h6, hr, figure, p, pre, fieldset, ol, ul, menu { margin: 0 }
fieldset, legend, ol, ul, menu { padding: 0; list-style: none } hr { border-top-width: 1px }
button, input, select, textarea { font: inherit; color: inherit; background: transparent; padding: 0; border-radius: 0; letter-spacing: inherit }
img, svg, video, canvas, iframe { display: block } img, video { max-width: 100%; height: auto }
";

const SHADES: [&str; 11] = ["50", "100", "200", "300", "400", "500", "600", "700", "800", "900", "950"];
const PALETTE: [(&str, &str); 22] = [
    ("slate", "f8fafc f1f5f9 e2e8f0 cbd5e1 94a3b8 64748b 475569 334155 1e293b 0f172a 020617"),
    ("gray", "f9fafb f3f4f6 e5e7eb d1d5db 9ca3af 6b7280 4b5563 374151 1f2937 111827 030712"),
    ("zinc", "fafafa f4f4f5 e4e4e7 d4d4d8 a1a1aa 71717a 52525b 3f3f46 27272a 18181b 09090b"),
    ("neutral", "fafafa f5f5f5 e5e5e5 d4d4d4 a3a3a3 737373 525252 404040 262626 171717 0a0a0a"),
    ("stone", "fafaf9 f5f5f4 e7e5e4 d6d3d1 a8a29e 78716c 57534e 44403c 292524 1c1917 0c0a09"),
    ("red", "fef2f2 fee2e2 fecaca fca5a5 f87171 ef4444 dc2626 b91c1c 991b1b 7f1d1d 450a0a"),
    ("orange", "fff7ed ffedd5 fed7aa fdba74 fb923c f97316 ea580c c2410c 9a3412 7c2d12 431407"),
    ("amber", "fffbeb fef3c7 fde68a fcd34d fbbf24 f59e0b d97706 b45309 92400e 78350f 451a03"),
    ("yellow", "fefce8 fef9c3 fef08a fde047 facc15 eab308 ca8a04 a16207 854d0e 713f12 422006"),
    ("lime", "f7fee7 ecfccb d9f99d bef264 a3e635 84cc16 65a30d 4d7c0f 3f6212 365314 1a2e05"),
    ("green", "f0fdf4 dcfce7 bbf7d0 86efac 4ade80 22c55e 16a34a 15803d 166534 14532d 052e16"),
    ("emerald", "ecfdf5 d1fae5 a7f3d0 6ee7b7 34d399 10b981 059669 047857 065f46 064e3b 022c22"),
    ("teal", "f0fdfa ccfbf1 99f6e4 5eead4 2dd4bf 14b8a6 0d9488 0f766e 115e59 134e4a 042f2e"),
    ("cyan", "ecfeff cffafe a5f3fc 67e8f9 22d3ee 06b6d4 0891b2 0e7490 155e75 164e63 083344"),
    ("sky", "f0f9ff e0f2fe bae6fd 7dd3fc 38bdf8 0ea5e9 0284c7 0369a1 075985 0c4a6e 082f49"),
    ("blue", "eff6ff dbeafe bfdbfe 93c5fd 60a5fa 3b82f6 2563eb 1d4ed8 1e40af 1e3a8a 172554"),
    ("indigo", "eef2ff e0e7ff c7d2fe a5b4fc 818cf8 6366f1 4f46e5 4338ca 3730a3 312e81 1e1b4b"),
    ("violet", "f5f3ff ede9fe ddd6fe c4b5fd a78bfa 8b5cf6 7c3aed 6d28d9 5b21b6 4c1d95 2e1065"),
    ("purple", "faf5ff f3e8ff e9d5ff d8b4fe c084fc a855f7 9333ea 7e22ce 6b21a8 581c87 3b0764"),
    ("fuchsia", "fdf4ff fae8ff f5d0fe f0abfc e879f9 d946ef c026d3 a21caf 86198f 701a75 4a044e"),
    ("pink", "fdf2f8 fce7f3 fbcfe8 f9a8d4 f472b6 ec4899 db2777 be185d 9d174d 831843 500724"),
    ("rose", "fff1f2 ffe4e6 fecdd3 fda4af fb7185 f43f5e e11d48 be123c 9f1239 881337 4c0519"),
];

fn color(name: &str) -> Option<String> {
    let (name, share) = match name.split_once('/') {
        Some((n, s)) => (n, s.parse::<f32>().ok()? / 100.),
        None => (name, 1.),
    };
    if let Some(own) = free(name) {
        let is_color = own.starts_with(['#']) || own.contains('(');
        return is_color.then(|| if share < 1. { format!("color-mix(in srgb, {own} {}%, transparent)", share * 100.) } else { own });
    }
    let hex = match name {
        "white" => "ffffff",
        "black" => "000000",
        "transparent" => return Some("transparent".into()),
        "current" => return Some("currentcolor".into()),
        "inherit" => return Some("inherit".into()),
        n => {
            let (name, shade) = n.rsplit_once('-')?;
            let at = SHADES.iter().position(|s| *s == shade)?;
            PALETTE.iter().find(|p| p.0 == name)?.1.split(' ').nth(at)?
        }
    };
    let alpha = (share.clamp(0., 1.) * 255.).round() as u8;
    Some(format!("#{hex}{alpha:02x}"))
}

/// A value in square brackets.
fn free(text: &str) -> Option<String> {
    let v = text.strip_prefix('[')?.strip_suffix(']')?;
    (!v.contains([';', '{', '}'])).then(|| v.replace('_', " "))
}

/// A step of the spacing scale, a share or a value of its own.
fn step(text: &str) -> Option<String> {
    if let Some(v) = free(text) {
        return Some(v);
    }
    match text {
        "px" => return Some("1px".into()),
        "full" => return Some("100%".into()),
        "auto" => return Some("auto".into()),
        _ => {}
    }
    if let Some((a, b)) = text.split_once('/') {
        let (a, b): (f32, f32) = (a.parse().ok()?, b.parse().ok()?);
        return (b > 0.).then(|| format!("{}%", a / b * 100.));
    }
    let v: f32 = text.parse().ok().filter(|v: &f32| (0. ..=2000.).contains(v))?;
    Some(format!("{}rem", v / 4.))
}

fn breakpoint(name: &str) -> Option<f32> {
    Some(match name {
        "sm" => 640.,
        "md" => 768.,
        "lg" => 1024.,
        "xl" => 1280.,
        "2xl" => 1536.,
        _ => return None,
    })
}

pub fn is_utility(class: &str, screen: Screen) -> bool {
    utility(class, screen).is_some() || class.contains(':')
}

/// The declarations of a class with their rank: later ones win.
pub fn utility(class: &str, screen: Screen) -> Option<(u32, Vec<Decl>)> {
    let mut rest = class;
    let mut rank = 0;
    while let Some(at) = rest.find(':').filter(|i| !rest[..*i].contains('[')) {
        let name = &rest[..at];
        if let Some(w) = breakpoint(name) {
            if screen.width < w {
                return None;
            }
            rank += w as u32 * 10;
        } else {
            let w = name.strip_prefix("max-").and_then(breakpoint)?;
            if screen.width >= w {
                return None;
            }
            rank += 1;
        }
        rest = &rest[at + 1..];
    }
    let strong = rest.starts_with('!');
    let rest = rest.trim_matches('!');
    let (fine, css) = rule(rest)?;
    let mut out = declarations(&css);
    out.iter_mut().for_each(|d| d.important = strong);
    Some((rank + fine, out))
}

fn keyword(name: &str) -> Option<&'static str> {
    Some(match name {
        "flex" => "display:flex",
        "inline-flex" => "display:inline-flex",
        "grid" => "display:grid",
        "inline-grid" => "display:inline-grid",
        "block" => "display:block",
        "inline-block" => "display:inline-block",
        "inline" => "display:inline",
        "hidden" => "display:none",
        "contents" => "display:contents",
        "table" => "display:table",
        "flex-row" => "flex-direction:row",
        "flex-row-reverse" => "flex-direction:row-reverse",
        "flex-col" => "flex-direction:column",
        "flex-col-reverse" => "flex-direction:column-reverse",
        "flex-wrap" => "flex-wrap:wrap",
        "flex-nowrap" => "flex-wrap:nowrap",
        "flex-1" => "flex:1 1 0%",
        "flex-auto" => "flex:1 1 auto",
        "flex-initial" => "flex:0 1 auto",
        "flex-none" => "flex:none",
        "grow" | "flex-grow" => "flex-grow:1",
        "grow-0" | "flex-grow-0" => "flex-grow:0",
        "shrink" | "flex-shrink" => "flex-shrink:1",
        "shrink-0" | "flex-shrink-0" => "flex-shrink:0",
        "items-start" => "align-items:flex-start",
        "items-center" => "align-items:center",
        "items-end" => "align-items:flex-end",
        "items-baseline" => "align-items:baseline",
        "items-stretch" => "align-items:stretch",
        "justify-start" => "justify-content:flex-start",
        "justify-center" => "justify-content:center",
        "justify-end" => "justify-content:flex-end",
        "justify-between" => "justify-content:space-between",
        "justify-around" => "justify-content:space-around",
        "justify-evenly" => "justify-content:space-evenly",
        "place-items-center" => "place-items:center",
        "place-content-center" => "place-content:center",
        "self-start" => "align-self:flex-start",
        "self-center" => "align-self:center",
        "self-end" => "align-self:flex-end",
        "self-stretch" => "align-self:stretch",
        "justify-items-center" => "justify-items:center",
        "justify-self-center" => "justify-self:center",
        "justify-self-end" => "justify-self:end",
        "relative" => "position:relative",
        "absolute" => "position:absolute",
        "fixed" => "position:fixed",
        "sticky" => "position:sticky",
        "static" => "position:static",
        "overflow-hidden" => "overflow:hidden",
        "overflow-auto" => "overflow:auto",
        "overflow-x-auto" => "overflow-x:auto",
        "overflow-y-auto" => "overflow-y:auto",
        "truncate" => "overflow:hidden;white-space:nowrap",
        "whitespace-nowrap" => "white-space:nowrap",
        "whitespace-pre-wrap" => "white-space:pre-wrap",
        "text-left" => "text-align:left",
        "text-center" => "text-align:center",
        "text-right" => "text-align:right",
        "text-justify" => "text-align:justify",
        "uppercase" => "text-transform:uppercase",
        "lowercase" => "text-transform:lowercase",
        "capitalize" => "text-transform:capitalize",
        "normal-case" => "text-transform:none",
        "italic" => "font-style:italic",
        "not-italic" => "font-style:normal",
        "underline" => "text-decoration-line:underline",
        "line-through" => "text-decoration-line:line-through",
        "no-underline" => "text-decoration-line:none",
        "tabular-nums" => "font-variant-numeric:tabular-nums",
        "font-thin" => "font-weight:100",
        "font-extralight" => "font-weight:200",
        "font-light" => "font-weight:300",
        "font-normal" => "font-weight:400",
        "font-medium" => "font-weight:500",
        "font-semibold" => "font-weight:600",
        "font-bold" => "font-weight:700",
        "font-extrabold" => "font-weight:800",
        "font-black" => "font-weight:900",
        "font-sans" => "font-family:ui-sans-serif,sans-serif",
        "font-serif" => "font-family:ui-serif,serif",
        "font-mono" => "font-family:ui-monospace,monospace",
        "tracking-tighter" => "letter-spacing:-.05em",
        "tracking-tight" => "letter-spacing:-.025em",
        "tracking-normal" => "letter-spacing:0px",
        "tracking-wide" => "letter-spacing:.025em",
        "tracking-wider" => "letter-spacing:.05em",
        "tracking-widest" => "letter-spacing:.1em",
        "leading-none" => "line-height:1",
        "leading-tight" => "line-height:1.25",
        "leading-snug" => "line-height:1.375",
        "leading-normal" => "line-height:1.5",
        "leading-relaxed" => "line-height:1.625",
        "leading-loose" => "line-height:2",
        "rounded-none" => "border-radius:0px",
        "rounded-sm" => "border-radius:2px",
        "rounded" => "border-radius:4px",
        "rounded-md" => "border-radius:6px",
        "rounded-lg" => "border-radius:8px",
        "rounded-xl" => "border-radius:12px",
        "rounded-2xl" => "border-radius:16px",
        "rounded-3xl" => "border-radius:24px",
        "rounded-full" => "border-radius:9999px",
        "border" => "border-width:1px",
        "border-t" => "border-top-width:1px",
        "border-r" => "border-right-width:1px",
        "border-b" => "border-bottom-width:1px",
        "border-l" => "border-left-width:1px",
        "border-dashed" => "border-style:dashed",
        "border-dotted" => "border-style:dotted",
        "border-none" => "border-style:none",
        "shadow-sm" => "box-shadow:0 1px 2px 0 rgb(0 0 0 / 0.05)",
        "shadow" => "box-shadow:0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)",
        "shadow-md" => "box-shadow:0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)",
        "shadow-lg" => "box-shadow:0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)",
        "shadow-xl" => "box-shadow:0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)",
        "shadow-2xl" => "box-shadow:0 25px 50px -12px rgb(0 0 0 / 0.25)",
        "shadow-inner" => "box-shadow:inset 0 2px 4px 0 rgb(0 0 0 / 0.05)",
        "shadow-none" => "box-shadow:none",
        "blur-sm" => "filter:blur(4px)",
        "blur" => "filter:blur(8px)",
        "blur-xl" => "filter:blur(24px)",
        "blur-2xl" => "filter:blur(40px)",
        "blur-3xl" => "filter:blur(64px)",
        "backdrop-blur-sm" => "backdrop-filter:blur(4px)",
        "backdrop-blur" => "backdrop-filter:blur(8px)",
        "backdrop-blur-md" => "backdrop-filter:blur(12px)",
        "backdrop-blur-lg" => "backdrop-filter:blur(16px)",
        "backdrop-blur-xl" => "backdrop-filter:blur(24px)",
        "object-cover" => "object-fit:cover",
        "object-contain" => "object-fit:contain",
        "bg-cover" => "background-size:cover",
        "bg-contain" => "background-size:contain",
        "bg-center" => "background-position:center",
        "bg-no-repeat" => "background-repeat:no-repeat",
        "bg-clip-text" => "background-clip:text",
        "aspect-square" => "aspect-ratio:1/1",
        "aspect-video" => "aspect-ratio:16/9",
        "mx-auto" => "margin-left:auto;margin-right:auto",
        "container" => "width:100%",
        "invisible" => "visibility:hidden",
        "min-h-screen" => "min-height:100vh",
        "h-screen" => "height:100vh",
        "w-screen" => "width:100vw",
        "w-fit" => "width:fit-content",
        "h-auto" => "height:auto",
        "list-disc" => "list-style-type:disc",
        "list-decimal" => "list-style-type:decimal",
        "list-none" => "list-style-type:none",
        "col-span-full" => "grid-column:1 / -1",
        "sr-only" => "display:none",
        "antialiased" => "",
        _ => return None,
    })
}

/// Rank within a screen size, and the CSS. Classes for all sides come before those for some.
fn rule(name: &str) -> Option<(u32, String)> {
    if let Some(css) = keyword(name) {
        let rank = u32::from(name.starts_with("border-") && name.len() == 8 || name == "leading-none") + u32::from(name.starts_with("leading"));
        return Some((rank, css.into()));
    }
    let (minus, name) = name.strip_prefix('-').map_or(("", name), |n| ("-", n));
    let split = name.find("-[").or_else(|| name.rfind('-'));
    // Colours have dashes of their own, so they are looked for from the front.
    let first = name.split_once('-');
    if let Some((what, value)) = first
        && minus.is_empty()
        && let Some(c) = color(value)
    {
        let css = match what {
            "text" => format!("color:{c}"),
            "bg" => format!("background-color:{c}"),
            "border" => format!("border-color:{c}"),
            "fill" => format!("fill:{c}"),
            "stroke" => format!("stroke:{c}"),
            "from" => format!("--tw-from:{c};--tw-stops:{c},var(--tw-to,transparent)"),
            "via" => format!("--tw-stops:var(--tw-from),{c},var(--tw-to,transparent)"),
            "to" => format!("--tw-to:{c}"),
            _ => return None,
        };
        return Some((u32::from(what == "via"), css));
    }
    if let Some(to) = name.strip_prefix("bg-gradient-to-").or(name.strip_prefix("bg-linear-to-")) {
        let to = match to {
            "t" => "top",
            "b" => "bottom",
            "l" => "left",
            "r" => "right",
            "tl" => "top left",
            "tr" => "top right",
            "bl" => "bottom left",
            "br" => "bottom right",
            _ => return None,
        };
        return Some((0, format!("background-image:linear-gradient(to {to}, var(--tw-stops))")));
    }
    let (what, value) = name.split_at(split?);
    let value = &value[1..];
    let number = || value.parse::<u32>().ok().filter(|v| (1..=100).contains(v));
    let len = || step(value).map(|v| if minus.is_empty() || v == "auto" { v } else { format!("calc({v} * -1)") });
    let size = |v: &str| match v {
        "xs" => Some("20rem"),
        "sm" => Some("24rem"),
        "md" => Some("28rem"),
        "lg" => Some("32rem"),
        "xl" => Some("36rem"),
        "2xl" => Some("42rem"),
        "3xl" => Some("48rem"),
        "4xl" => Some("56rem"),
        "5xl" => Some("64rem"),
        "6xl" => Some("72rem"),
        "7xl" => Some("80rem"),
        "none" => Some("none"),
        _ => None,
    };
    let css = match what {
        "p" => (0, format!("padding:{}", len()?)),
        "px" => (1, format!("padding-inline:{}", len()?)),
        "py" => (1, format!("padding-block:{}", len()?)),
        "pt" => (2, format!("padding-top:{}", len()?)),
        "pr" => (2, format!("padding-right:{}", len()?)),
        "pb" => (2, format!("padding-bottom:{}", len()?)),
        "pl" => (2, format!("padding-left:{}", len()?)),
        "m" => (0, format!("margin:{}", len()?)),
        "mx" => (1, format!("margin-inline:{}", len()?)),
        "my" => (1, format!("margin-block:{}", len()?)),
        "mt" => (2, format!("margin-top:{}", len()?)),
        "mr" => (2, format!("margin-right:{}", len()?)),
        "mb" => (2, format!("margin-bottom:{}", len()?)),
        "ml" => (2, format!("margin-left:{}", len()?)),
        "gap" => (0, format!("gap:{}", len()?)),
        "gap-x" => (1, format!("column-gap:{}", len()?)),
        "gap-y" => (1, format!("row-gap:{}", len()?)),
        // The space between children is the same as a gap in all but rare cases.
        "space-x" => (0, format!("column-gap:{}", len()?)),
        "space-y" => (0, format!("--tw-space:{0};row-gap:{0};flex-direction:column;display:flex", len()?)),
        "w" => (1, format!("width:{}", len()?)),
        "h" => (1, format!("height:{}", len()?)),
        "size" => (0, format!("width:{0};height:{0}", len()?)),
        "min-w" => (0, format!("min-width:{}", size(value).map(String::from).or_else(len)?)),
        "max-w" => (0, format!("max-width:{}", size(value).map(String::from).or_else(len).or((value == "prose").then(|| "65ch".into()))?)),
        "max-w-screen" => (0, format!("max-width:{}px", breakpoint(value)?)),
        "min-h" => (0, format!("min-height:{}", len()?)),
        "max-h" => (0, format!("max-height:{}", len()?)),
        "inset" => (0, format!("inset:{}", len()?)),
        "inset-x" => (1, format!("left:{0};right:{0}", len()?)),
        "inset-y" => (1, format!("top:{0};bottom:{0}", len()?)),
        "top" | "right" | "bottom" | "left" => (2, format!("{what}:{}", len()?)),
        "basis" => (1, format!("flex-basis:{}", len()?)),
        "translate-x" => (0, format!("transform:translateX({})", len()?)),
        "translate-y" => (0, format!("transform:translateY({})", len()?)),
        "z" => (0, format!("z-index:{minus}{}", free(value).unwrap_or(value.into()))),
        "order" => (0, format!("order:{minus}{}", number()?)),
        "opacity" => (0, format!("opacity:{}", free(value).or_else(|| Some((value.parse::<f32>().ok()? / 100.).to_string()))?)),
        "leading" => (3, format!("line-height:{}", step(value)?)),
        "tracking" => (0, format!("letter-spacing:{}", free(value)?)),
        "font" => (0, format!("font-family:{}", free(value)?)),
        "aspect" => (0, format!("aspect-ratio:{}", free(value)?)),
        "shadow" => (0, format!("box-shadow:{}", free(value)?)),
        "bg" => (0, format!("background-image:{}", free(value).filter(|v| v.contains("url(") || v.contains("gradient("))?)),
        "line-clamp" => (0, format!("line-clamp:{}", number()?)),
        "border" => (0, format!("border-width:{}", free(value).or_else(|| Some(format!("{}px", value.parse::<u8>().ok()?)))?)),
        "border-t" | "border-r" | "border-b" | "border-l" => {
            let side = ["top", "right", "bottom", "left"][["border-t", "border-r", "border-b", "border-l"].iter().position(|w| *w == what)?];
            (1, format!("border-{side}-width:{}", free(value).or_else(|| Some(format!("{}px", value.parse::<u8>().ok()?)))?))
        }
        "stroke" => (0, format!("stroke-width:{}", number()?)),
        "rounded" => (0, format!("border-radius:{}", free(value)?)),
        "rounded-t" | "rounded-b" | "rounded-l" | "rounded-r" => {
            let v = match value {
                "none" => "0px",
                "sm" => "2px",
                "md" => "6px",
                "lg" => "8px",
                "xl" => "12px",
                "2xl" => "16px",
                "3xl" => "24px",
                "full" => "9999px",
                _ => return None,
            };
            let corners = match what {
                "rounded-t" => ["top-left", "top-right"],
                "rounded-b" => ["bottom-left", "bottom-right"],
                "rounded-l" => ["top-left", "bottom-left"],
                _ => ["top-right", "bottom-right"],
            };
            (1, corners.map(|c| format!("border-{c}-radius:{v}")).join(";"))
        }
        "grid-cols" => (0, format!("grid-template-columns:{}", free(value).or_else(|| Some(format!("repeat({}, minmax(0, 1fr))", number()?)))?)),
        "col-span" => (0, format!("grid-column:span {0} / span {0}", number()?)),
        "row-span" => (0, format!("grid-row:span {0} / span {0}", number()?)),
        "col-start" => (1, format!("grid-column-start:{}", number()?)),
        "text" => {
            let (value, line) = value.split_once('/').map_or((value, None), |(a, b)| (a, step(b)));
            let (size, height) = match value {
                "xs" => ("12px", "16px"),
                "sm" => ("14px", "20px"),
                "base" => ("16px", "24px"),
                "lg" => ("18px", "28px"),
                "xl" => ("20px", "28px"),
                "2xl" => ("24px", "32px"),
                "3xl" => ("30px", "36px"),
                "4xl" => ("36px", "40px"),
                "5xl" => ("48px", "1"),
                "6xl" => ("60px", "1"),
                "7xl" => ("72px", "1"),
                "8xl" => ("96px", "1"),
                "9xl" => ("128px", "1"),
                _ => return Some((0, format!("font-size:{}", free(value)?))),
            };
            (0, format!("font-size:{size};line-height:{}", line.unwrap_or(height.into())))
        }
        _ => return None,
    };
    Some(css)
}

/// All declarations of the classes of an element, the weakest first.
pub fn of(classes: &[String], screen: Screen, defined: impl Fn(&str) -> bool) -> Vec<Decl> {
    let mut found: Vec<(u32, usize, Rc<Vec<Decl>>)> = Vec::new();
    for (i, class) in classes.iter().enumerate().filter(|(_, c)| !defined(c)) {
        found.extend(utility(class, screen).map(|(rank, d)| (rank, i, Rc::new(d))));
    }
    found.sort_by_key(|f| (f.0, f.1));
    found.iter().flat_map(|f| f.2.iter().cloned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_become_rules() {
        let screen = Screen { width: 1000., height: 800. };
        let show = |c: &str| {
            let classes: Vec<String> = c.split(' ').map(String::from).collect();
            of(&classes, screen, |_| false).iter().map(|d| format!("{}:{}", d.name, d.value)).collect::<Vec<_>>().join(";")
        };
        for (class, css) in [
            ("pt-2 p-4", "padding:1rem;padding-top:0.5rem"),
            ("md:p-8 p-4 xl:p-10 hover:p-12", "padding:1rem;padding:2rem"),
            ("bg-slate-900/50", "background-color:#0f172a80"),
            ("text-[13px] text-[#ff0000]", "font-size:13px;color:#ff0000"),
            ("grid-cols-3 w-1/2 -mt-1", "grid-template-columns:repeat(3, minmax(0, 1fr));width:50%;margin-top:calc(0.25rem * -1)"),
            ("max-w-2xl nonsense foo-bar - [ text-", "max-width:42rem"),
        ] {
            assert_eq!(show(class), css, "{class}");
        }
    }
}
