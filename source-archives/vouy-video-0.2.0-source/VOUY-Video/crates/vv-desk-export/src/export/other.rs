//! The timeline for another editor: which program reads it, and what will not be there.

use std::sync::Arc;

use gpui::{AnyElement, Context, IntoElement, div, prelude::*};
use vv_core::Project;
use vv_engine::interchange::{self, Target};

use super::file::under;
use super::plan;
use super::{Export, TimelineOut};
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, Tone, property_row, select, toast_with, v};

pub const NO_QUEUE: &str = "A timeline is written at once and needs no queue";

impl TimelineOut {
    /// Takes a program and one of its formats, the best one when the last one does not suit it.
    fn suit(&mut self, target: Target) {
        self.target = target;
        if !target.formats().contains(&self.format) {
            self.format = target.formats()[0];
        }
    }
}

impl Export {
    /// Finds out what another editor will not get, before anything is written.
    pub(super) fn preview_timeline(&mut self, project: &Arc<Project>, cx: &mut Context<Self>) {
        let (target, format) = (self.timeline.target, self.timeline.format);
        let key = (Arc::as_ptr(project) as usize, target, format);
        if self.timeline.of == Some(key) {
            return;
        }
        self.timeline.of = Some(key);
        let p = project.clone();
        cx.spawn(async move |me, cx| {
            let work = async move { interchange::export_for(format, target, &p, p.active_sequence).map(|x| x.1).map_err(|e| e.to_string()) };
            let r = cx.background_executor().spawn(work).await;
            me.update(cx, |e, cx| {
                if e.timeline.of == Some(key) {
                    e.timeline.report = Some(r);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn write_timeline(&mut self, cx: &mut Context<Self>) {
        let (target, format) = (self.timeline.target, self.timeline.format);
        let sequence = app(cx).read(cx).project.active_sequence;
        let name = Some(plan::clean(self.name.read(cx).text())).filter(|n| !n.is_empty()).unwrap_or_else(|| "Film".into());
        let path = self.folder.join(format!("{name}.{}", format.extension()));
        self.there.borrow_mut().clear();
        let path = if self.replace { path } else { plan::free(path, &|p| p.exists()) };
        let shown = path.clone();
        app(cx).update(cx, |s, cx| {
            s.run(
                move |s| s.export_timeline_for(format, target, sequence, &path),
                move |_, r, cx| match r {
                    Ok(_) => {
                        let name = shown.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        toast_with(Tone::Good, format!("{name} was written."), "Show in folder", move |_, cx| cx.reveal_path(&shown), cx)
                    }
                    Err(e) => crate::commands::complain(e, cx),
                },
                cx,
            );
        });
    }

    pub(super) fn other_file(&self, cx: &Context<Self>) -> AnyElement {
        let s = *Sizes::get(cx);
        let (target, format) = (self.timeline.target, self.timeline.format);
        let (a, b) = (cx.entity(), cx.entity());
        let programs = Target::ALL.iter().map(|t| Choose::from(t.label())).collect();
        let formats = target.formats();
        let pick_program = move |i: usize, _: &mut gpui::Window, cx: &mut gpui::App| a.update(cx, |e, cx| e.change(cx, |e| e.timeline.suit(Target::ALL[i])));
        let pick_format = move |i: usize, _: &mut gpui::Window, cx: &mut gpui::App| b.update(cx, |e, cx| e.change(cx, |e| e.timeline.format = formats[i]));
        v().w_full()
            .child(self.name_part(format.extension(), cx))
            .child(self.place_part(cx))
            .child(div().flex_none().h(s.gap_rows))
            .child(property_row("program-row", "Program").value(select("program", programs, Target::ALL.iter().position(|t| *t == target), pick_program)))
            .child(property_row("kind-row", "File").value(select("kind", formats.iter().map(|f| f.name().into()).collect(), formats.iter().position(|f| *f == format), pick_format)))
            .when(target == Target::Resolve, |d| d.child(under("Not checked in the program itself.", cx)))
            .into_any_element()
    }

    /// What comes along, what differs there and what is left out.
    pub(super) fn other_checks(&self, cx: &Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let body = |text: String| s.body.on(div()).text_color(t.dim).child(text).into_any_element();
        match &self.timeline.report {
            None => body("Reading the timeline".into()),
            Some(Err(e)) => body(e.clone()),
            Some(Ok(r)) => {
                let list = |title: &'static str, lines: &[String], strong: bool| {
                    (!lines.is_empty()).then(|| {
                        v().gap(gpui::px(2.))
                            .child(s.body.on(div()).text_color(t.text).child(title))
                            .children(lines.iter().map(|l| s.label.on(div()).text_color(if strong { t.text } else { t.dim }).child(l.clone())))
                    })
                };
                v().gap(gpui::px(10.)).children(list("Left out", &r.lost, true)).children(list("Different there", &r.changed, false)).children(list("Comes along", &r.kept, false)).into_any_element()
            }
        }
    }

    pub(super) fn other_sum(&self) -> String {
        match &self.timeline.report {
            Some(Ok(r)) if r.lost.is_empty() => "Nothing is left out".into(),
            Some(Ok(r)) => format!("{} left out", super::count(r.lost.len(), "thing")),
            _ => String::new(),
        }
    }
}
