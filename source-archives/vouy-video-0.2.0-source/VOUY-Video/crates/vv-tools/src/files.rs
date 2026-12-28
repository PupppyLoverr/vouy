//! The files that a project names: media, proxies, and tables or pictures in the settings of effects.

use std::collections::BTreeSet;
use vv_core::model::NodeKind;
use vv_core::registry::{self, Def, ParamKind};
use vv_core::{Content, ParamMap, Project};

pub fn named(p: &Project) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for m in &p.media {
        out.extend([Some(&m.path), m.proxy.as_ref()].into_iter().flatten().filter(|f| !f.is_empty()).cloned());
    }
    for t in p.sequences.iter().flat_map(|s| &s.tracks) {
        for x in &t.transitions {
            settings(registry::transition(&x.kind), &x.params, &mut out);
        }
        for c in &t.clips {
            if let Content::Generator { kind } = &c.content {
                settings(registry::generator(kind), &c.params, &mut out);
            }
            for e in &c.effects {
                settings(registry::effect(&e.kind), &e.params, &mut out);
            }
            for n in c.graph.iter().flat_map(|g| &g.nodes) {
                match &n.kind {
                    NodeKind::Effect(kind) => settings(registry::effect(kind), &n.params, &mut out),
                    NodeKind::Generator(kind) => settings(registry::generator(kind), &n.params, &mut out),
                    _ => {}
                }
            }
        }
    }
    out
}

fn settings(def: Option<&Def>, params: &ParamMap, out: &mut BTreeSet<String>) {
    let Some(def) = def.filter(|d| d.params.iter().any(|p| matches!(p.kind, ParamKind::File { .. }))) else { return };
    for (key, p) in params {
        // The look of a LUT is read as a file too when no built-in one has that name.
        let is_file = def.param(key).is_some_and(|d| matches!(d.kind, ParamKind::File { .. })) || (def.kind, key.as_str()) == ("lut", "look");
        if is_file {
            out.extend(std::iter::once(&p.value).chain(p.keys.iter().map(|k| &k.v)).map(|v| v.text()).filter(|t| !t.is_empty()));
        }
    }
}

/// Whether this names a look of the library and not a file.
pub fn is_built_in(name: &str) -> bool {
    vv_library::cube(name).is_some()
}
