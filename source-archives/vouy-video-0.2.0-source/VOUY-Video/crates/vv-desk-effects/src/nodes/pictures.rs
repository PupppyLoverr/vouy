//! Small pictures of what every step gives out. One is made at a time, away from the window's thread, and only when
//! something that the step draws from has changed.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context, RenderImage, Task};
use vv_core::model::{Clip, Graph, Node, NodeKind, TrackKind};
use vv_core::{Id, Project};
use vv_engine::render::Options;

use super::Nodes;
use super::graph::upstream;
use crate::state::{app, transport};
use crate::ui::{drop_picture, to_image};

/// Sharp enough for a step at twice its size.
const WIDE: f32 = 300.;

#[derive(Default)]
pub struct Pictures {
    held: HashMap<Id, (u64, Option<Arc<RenderImage>>)>,
    work: Option<Task<()>>,
}

/// The project with only this clip, unmoved and uncut, whose graph ends at `node`. What lies below stays when it is used.
pub fn alone(p: &Project, sequence: Id, clip: Id, node: Id) -> Option<Project> {
    let mut p = p.clone();
    let s = Arc::make_mut(p.sequences.iter_mut().find(|s| s.id == sequence)?);
    let track = s.tracks.iter().position(|t| t.clips.iter().any(|c| c.id == clip))?;
    let below = {
        let g = s.find_clip(clip)?.1.graph.clone()?;
        let up = upstream(&g, node);
        g.nodes.iter().any(|n| up.contains(&n.id) && n.kind == NodeKind::Backdrop)
    };
    let keep = s.tracks[track].id;
    let mut i = 0;
    s.tracks.retain(|t| {
        i += 1;
        t.id == keep || below && i <= track && t.kind == TrackKind::Video
    });
    let t = Arc::make_mut(s.tracks.iter_mut().find(|t| t.id == keep)?);
    (t.hidden, t.solo) = (false, false);
    t.transitions.clear();
    let c = Arc::make_mut(t.clips.iter_mut().find(|c| c.id == clip)?);
    let fit = c.transform.remove("fit");
    c.transform.clear();
    c.transform.extend(fit.map(|f| ("fit".to_string(), f)));
    c.masks.clear();
    (c.enabled, c.parent, c.three_d, c.motion_blur, c.blend) = (true, None, false, false, Default::default());
    let mut g: Graph = (**c.graph.as_ref()?).clone();
    g.output = node;
    c.graph = Some(g.into());
    Some(p)
}

/// Changes whenever the picture of a step does.
fn sign(p: &Project, c: &Clip, g: &Graph, node: Id, frame: i64) -> u64 {
    let up = upstream(g, node);
    let mut nodes: Vec<&Node> = g.nodes.iter().filter(|n| up.contains(&n.id)).collect();
    nodes.sort_by_key(|n| n.id);
    let mut h = DefaultHasher::new();
    for n in &nodes {
        // Moving a step about changes nothing.
        serde_json::to_string(&(n.id, &n.kind, &n.params, &n.inputs)).unwrap_or_default().hash(&mut h);
    }
    serde_json::to_string(&(&c.content, &c.params, c.src_in, &c.speed, c.transform.get("fit"))).unwrap_or_default().hash(&mut h);
    (frame, node).hash(&mut h);
    if nodes.iter().any(|n| n.kind == NodeKind::Backdrop) {
        for t in p.active().tracks_of(TrackKind::Video).take_while(|t| t.clips.iter().all(|x| x.id != c.id)) {
            serde_json::to_string(&t.clip_at(frame)).unwrap_or_default().hash(&mut h);
        }
    }
    h.finish()
}

impl Pictures {
    pub fn get(&self, node: Id) -> Option<&Arc<RenderImage>> {
        self.held.get(&node).and_then(|p| p.1.as_ref())
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.work = None;
        self.held.drain().filter_map(|(_, p)| p.1).for_each(|p| drop_picture(p, cx));
    }
}

impl Nodes {
    /// Starts on the next picture that is missing or out of date. Does nothing while the film plays.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        if self.pictures.work.is_some() || transport(cx).read(cx).playing {
            return;
        }
        let Some((c, g)) = self.held(cx) else { return self.pictures.clear(cx) };
        let state = app(cx);
        let s = state.read(cx);
        // Away from the clip its nearest picture stands for it.
        let frame = s.playhead().clamp(c.start, (c.end() - 1).max(c.start));
        let (project, session) = (s.project.clone(), s.session.clone());
        let gone: Vec<Id> = self.pictures.held.keys().copied().filter(|id| g.nodes.iter().all(|n| n.id != *id)).collect();
        // The steps that the clip is made from first, so that pictures appear in the order of the work.
        let mut order: Vec<Id> = g.nodes.iter().map(|n| n.id).collect();
        order.sort_by_key(|id| upstream(&g, *id).len());
        let next = order.into_iter().find_map(|id| {
            let sign = sign(&project, &c, &g, id, frame);
            (self.pictures.held.get(&id).is_none_or(|h| h.0 != sign)).then_some((id, sign))
        });
        for id in gone {
            if let Some((_, Some(p))) = self.pictures.held.remove(&id) {
                drop_picture(p, cx);
            }
        }
        let Some((id, sign)) = next else { return };
        let (sequence, clip) = (project.active_sequence, c.id);
        let scale = (WIDE / project.active().settings.width as f32).min(1.);
        self.pictures.work = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(30)).await;
            let picture = cx
                .background_executor()
                .spawn(async move {
                    let p = alone(&project, sequence, clip, id)?;
                    to_image(&session.render_project(&p, sequence, frame, Options { scale, draft: true, transparent: true, sdr_preview: true }))
                })
                .await;
            this.update(cx, |n, cx| {
                n.pictures.work = None;
                if let Some((_, Some(old))) = n.pictures.held.insert(id, (sign, picture)) {
                    drop_picture(old, cx);
                }
                cx.notify();
                n.look(cx);
            })
            .ok();
        }));
    }
}
