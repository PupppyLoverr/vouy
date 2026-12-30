//! Dialogs of the prototype: opening a link, the web page and the picture of a transition.

use std::path::PathBuf;

use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};
use vouy_design_core::doc::{Action, NodeId, Transition};
use vouy_design_core::export::sanitize_file_name;
use vouy_design_core::file::write_atomic;
use vouy_design_core::ops::prototype::screen_of;
use vouy_design_core::play::{encode_gif, export_html, transition_frames};

use crate::overlays::dialogs::{Ask, Dialog};
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

/// Deeply nested layers need more stack than the threads of the pool have.
const STACK: usize = 32 << 20;

#[derive(Clone)]
pub struct WebJob {
    pub start: NodeId,
    pub scale: f32,
    pub busy: bool,
}

#[derive(Clone)]
pub struct GifJob {
    from: NodeId,
    to: NodeId,
    transition: Transition,
    pub fps: u32,
    pub scale: f32,
    pub busy: bool,
}

fn line(label: &'static str, content: AnyElement, cx: &gpui::App) -> AnyElement {
    let t = Theme::get(cx);
    div()
        .min_h(px(28.))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().w(px(64.)).flex_none().text_color(t.faint).child(label))
        .child(content)
        .into_any_element()
}

fn picks<T: Copy + PartialEq + 'static>(
    list: &[(T, &'static str)],
    now: T,
    cx: &mut Context<Workspace>,
    set: impl Fn(&mut Workspace, T) + Copy + 'static,
) -> AnyElement {
    let items = list.iter().map(|(v, name)| {
        let v = *v;
        ui::word(*name, *name, v == now, cx).on_click(cx.listener(move |this, _, _, cx| {
            set(this, v);
            cx.notify();
        }))
    });
    div().flex().gap(px(2.)).children(items.collect::<Vec<_>>()).into_any_element()
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

impl Workspace {
    /// Shows the whole address, because its beginning alone can mislead.
    pub fn link_dialog(&self, list: Vec<String>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let Some(url) = list.first().cloned() else { return div().into_any_element() };
        let more = list.len() - 1;
        let next = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if let Some(Dialog::Link(list)) = &mut this.dialog {
                list.remove(0);
                if list.is_empty() {
                    this.close_dialog(window, cx);
                }
            }
            cx.notify();
        };
        // A long address has no spaces to break at.
        let parts: Vec<AnyElement> = url.chars().collect::<Vec<_>>().chunks(46).map(|c| div().child(c.iter().collect::<String>()).into_any_element()).collect();
        self.sheet(420., "Open this link?", cx)
            .debug_selector(|| "link-dialog".into())
            .child(div().text_color(t.muted).child("The prototype wants to open a page in your browser."))
            .child(
                div()
                    .id("link-address")
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(t.field)
                    .text_size(px(12.5))
                    .flex()
                    .flex_col()
                    .children(parts),
            )
            .when(more > 0, |d| d.child(div().text_size(px(12.5)).text_color(t.faint).child(format!("{} after this one", plural(more, "more link")))))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        ui::button("link-cancel", "Cancel", false, cx)
                            .debug_selector(|| "link-cancel".into())
                            .on_click(cx.listener(move |this, _, window, cx| next(this, window, cx))),
                    )
                    .child(ui::button("link-open", "Open", true, cx).debug_selector(|| "link-open".into()).on_click(cx.listener(
                        move |this, _, window, cx| {
                            cx.open_url(&url);
                            next(this, window, cx);
                        },
                    ))),
            )
            .into_any_element()
    }

    pub fn show_web(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.ed.selection().first().and_then(|id| screen_of(&self.ed.doc, *id));
        let start = chosen.or_else(|| vouy_design_core::play::Player::start_on(&self.ed.doc, self.ed.page()));
        match start {
            Some(start) => self.dialog = Some(Dialog::Web(WebJob { start, scale: 2., busy: false })),
            None => self.say("Draw a frame first. Every frame is a screen of the prototype.", true, cx),
        }
    }

    /// The interaction a picture can be made of: it goes to another frame and moves on the way.
    pub fn gif_link(&self) -> Option<(NodeId, NodeId, Transition)> {
        let (id, _, r) = self.open_link()?;
        let to = r.actions.iter().find_map(|a| match a {
            Action::Navigate { dest, .. } => Some(*dest),
            _ => None,
        })?;
        Some((screen_of(&self.ed.doc, id)?, to, r.transition?))
    }

    pub fn show_gif(&mut self, cx: &mut Context<Self>) {
        match self.gif_link() {
            Some((from, to, transition)) => self.dialog = Some(Dialog::Gif(GifJob { from, to, transition, fps: 25, scale: 1., busy: false })),
            None => self.say("Select a layer whose interaction goes to another frame with an animation.", true, cx),
        }
    }

    fn job_buttons(&self, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(ui::button("job-cancel", "Cancel", false, cx).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))))
            .child(
                ui::button("job-go", if busy { "Exporting" } else { "Save as" }, true, cx)
                    .debug_selector(|| "job-go".into())
                    .on_click(cx.listener(|this, _, window, cx| this.save_prototype(window, cx))),
            )
            .into_any_element()
    }

    pub fn web_dialog(&self, job: WebJob, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let flows: Vec<(NodeId, String)> = self.ed.flows(self.ed.page()).into_iter().map(|f| (f.start, f.name.clone())).collect();
        let others = self.frames().into_iter().filter(|id| !flows.iter().any(|f| f.0 == *id)).map(|id| (id, String::new()));
        let rows: Vec<_> = flows
            .iter()
            .cloned()
            .chain(others)
            .enumerate()
            .map(|(i, (id, flow))| {
                let on = id == job.start;
                ui::list_row(("web-start", i), on, cx)
                    .debug_selector(move || format!("web-start-{i}"))
                    .child(div().flex_1().min_w_0().truncate().child(self.name_of_layer(id)))
                    .when(!flow.is_empty(), |d| d.child(div().flex_none().max_w(px(140.)).truncate().pr(px(4.)).text_color(t.faint).child(flow)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Dialog::Web(job)) = &mut this.dialog {
                            job.start = id;
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let scale = picks(&[(1., "1x"), (2., "2x"), (3., "3x")], job.scale, cx, |this, v| {
            if let Some(Dialog::Web(job)) = &mut this.dialog {
                job.scale = v;
            }
        });
        self.sheet(420., "Prototype as web page", cx)
            .debug_selector(|| "web-dialog".into())
            .child(
                div()
                    .text_color(t.muted)
                    .child("One file that plays in any browser, also without a network. It holds every frame that can be reached from the start."),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_color(t.faint).child("Start"))
                    .child(div().id("web-starts").max_h(px(180.)).overflow_y_scroll().flex().flex_col().gap(px(1.)).children(rows))
                    .child(line("Sharpness", scale, cx)),
            )
            .child(self.job_buttons(job.busy, cx))
            .into_any_element()
    }

    pub fn gif_dialog(&self, job: GifJob, cx: &mut Context<Self>) -> AnyElement {
        let what = format!("{} to {}", self.name_of_layer(job.from), self.name_of_layer(job.to));
        let fps = picks(&[(10, "10"), (25, "25"), (50, "50")], job.fps, cx, |this, v| {
            if let Some(Dialog::Gif(job)) = &mut this.dialog {
                job.fps = v;
            }
        });
        let scale = picks(&[(0.5, "0.5x"), (1., "1x"), (2., "2x")], job.scale, cx, |this, v| {
            if let Some(Dialog::Gif(job)) = &mut this.dialog {
                job.scale = v;
            }
        });
        self.sheet(420., "Transition as GIF", cx)
            .debug_selector(|| "gif-dialog".into())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(line("Frames", div().flex_1().min_w_0().truncate().child(what).into_any_element(), cx))
                    .child(line("Speed", div().flex().items_center().gap(px(8.)).child(fps).child("pictures a second").into_any_element(), cx))
                    .child(line("Size", scale, cx)),
            )
            .child(self.job_buttons(job.busy, cx))
            .into_any_element()
    }

    pub fn web_notes_dialog(&self, title: &'static str, notes: Vec<String>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = notes.into_iter().map(|n| {
            div()
                .flex()
                .gap(px(8.))
                .text_size(px(12.5))
                .text_color(t.soft)
                .child(div().mt(px(7.)).size(px(4.)).flex_none().rounded_full().bg(t.faint))
                .child(div().flex_1().min_w_0().child(n))
        });
        self.sheet(440., title, cx)
            .debug_selector(|| "web-notes".into())
            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child("Some things play differently there"))
            .child(div().id("web-note-list").max_h(px(300.)).overflow_y_scroll().flex().flex_col().gap(px(8.)).children(rows))
            .child(
                div().flex().justify_end().child(
                    ui::button("notes-done", "Done", true, cx)
                        .debug_selector(|| "notes-done".into())
                        .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
                ),
            )
            .into_any_element()
    }

    /// Asks where the file goes, with the settings of the open dialog.
    pub fn save_prototype(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, ask) = match &self.dialog {
            Some(Dialog::Web(job)) if !job.busy => (format!("{}.html", sanitize_file_name(&self.ed.doc.name)), Ask::Web),
            Some(Dialog::Gif(job)) if !job.busy => {
                let what = format!("{} to {}", self.name_of_layer(job.from), self.name_of_layer(job.to));
                (format!("{}.gif", sanitize_file_name(&what)), Ask::Gif)
            }
            _ => return,
        };
        let dir = self.save_dir();
        let picked = cx.prompt_for_new_path(&dir, Some(&name));
        let typed = dir.join(name);
        cx.spawn_in(window, async move |this, cx| {
            let answer = picked.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                // The system dialog already asked before it returned a file that exists.
                Ok(Ok(Some(path))) => this.write_prototype(path, true, cx),
                Ok(Ok(None)) => {}
                _ => this.ask_path(ask, typed, window, cx),
            });
        })
        .detach();
    }

    /// Makes the file on another thread. The window stays usable.
    pub fn write_prototype(&mut self, path: PathBuf, over: bool, cx: &mut Context<Self>) {
        type Made = Result<(Vec<u8>, String, Vec<String>), String>;
        let doc = self.ed.doc.clone();
        let (ending, work): (&str, Box<dyn FnOnce() -> Made + Send>) = match &mut self.dialog {
            Some(Dialog::Web(job)) if !job.busy => {
                job.busy = true;
                let job = job.clone();
                let make = move || {
                    let page = export_html(&doc, job.start, job.scale).map_err(|e| e.to_string())?;
                    Ok((page.html.into_bytes(), format!(" with {}", plural(page.screens, "screen")), page.notes))
                };
                ("html", Box::new(make))
            }
            Some(Dialog::Gif(job)) if !job.busy => {
                job.busy = true;
                let job = job.clone();
                let make = move || {
                    let frames = transition_frames(&doc, job.from, job.to, &job.transition, job.fps, job.scale).map_err(|e| e.to_string())?;
                    let bytes = encode_gif(&frames, job.fps).ok_or("The GIF could not be made.")?;
                    Ok((bytes, format!(" with {}", plural(frames.len(), "picture")), Vec::new()))
                };
                ("gif", Box::new(make))
            }
            _ => return,
        };
        // Nobody was asked about the name with the ending added.
        let named = path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending));
        let over = over && named;
        let path = if named {
            path
        } else {
            let mut name = path.into_os_string();
            name.push(format!(".{ending}"));
            PathBuf::from(name)
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let to = path.clone();
            let work = move || -> Result<(String, Vec<String>), String> {
                let (bytes, what, notes) = work()?;
                write_atomic(&to, &bytes, over).map_err(|e| e.to_string())?;
                Ok((what, notes))
            };
            let done = cx
                .background_executor()
                .spawn(async move {
                    let thread = std::thread::Builder::new().stack_size(STACK).spawn(work).map_err(|e| e.to_string())?;
                    thread.join().unwrap_or_else(|_| Err("The prototype could not be drawn.".into()))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let ours = matches!(this.dialog, Some(Dialog::Web(WebJob { busy: true, .. }) | Dialog::Gif(GifJob { busy: true, .. })));
                match done {
                    Ok((what, notes)) => {
                        // A dialog that was opened meanwhile stays.
                        if ours || this.dialog.is_none() {
                            this.dialog = (!notes.is_empty()).then_some(Dialog::WebNotes(notes));
                        }
                        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        this.say(format!("Saved {name}{what}."), false, cx);
                    }
                    Err(e) => {
                        if let Some(Dialog::Web(WebJob { busy, .. }) | Dialog::Gif(GifJob { busy, .. })) = &mut this.dialog {
                            *busy = false;
                        }
                        this.say(e, true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
