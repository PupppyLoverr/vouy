//! The dialog that turns a folder of Figma files into designs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{AnyElement, ClipboardItem, Context, div, prelude::*, px};
use vouy_design_core::folder::{self, Done, Job, Outcome, Report};

use crate::overlays::dialogs::{Ask, Dialog};
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// Files that the report shows. Copying the list gives all of them.
const LISTED: usize = 200;
const OUT: &str = "vo.uy designs";

#[derive(Clone)]
pub enum Step {
    Ready,
    /// The number of the file that is read now.
    Running(usize),
    Over(Arc<Report>),
}

#[derive(Clone)]
pub struct FolderJob {
    pub from: PathBuf,
    pub out: PathBuf,
    pub jobs: Arc<Vec<Job>>,
    pub step: Step,
    stop: Arc<AtomicBool>,
}

impl FolderJob {
    pub fn running(&self) -> bool {
        matches!(self.step, Step::Running(_))
    }
}

/// Converts one file on a stack that deeply nested layers fit on.
fn convert(job: Job, stop: Arc<AtomicBool>) -> Option<Done> {
    let failed = Done { job: job.clone(), outcome: Outcome::Failed("It cannot be read.".into()) };
    let work = move || folder::run(std::slice::from_ref(&job), |_, _| !stop.load(Ordering::Relaxed)).done.pop();
    let thread = std::thread::Builder::new().name("folder import".into()).stack_size(32 << 20).spawn(work);
    thread.ok().and_then(|t| t.join().ok()).unwrap_or(Some(failed))
}

impl Workspace {
    pub fn folder_picked(&mut self, from: PathBuf, cx: &mut Context<Self>) {
        let out = from.join(OUT);
        self.plan_folder(from, out, cx);
    }

    pub fn folder_out_picked(&mut self, out: PathBuf, cx: &mut Context<Self>) {
        if let Some(Dialog::Folder(job)) = &self.dialog
            && matches!(job.step, Step::Ready)
        {
            self.plan_folder(job.from.clone(), out, cx);
        }
    }

    fn plan_folder(&mut self, from: PathBuf, out: PathBuf, cx: &mut Context<Self>) {
        match folder::plan(&from, &out) {
            Ok(jobs) if jobs.is_empty() => self.say(format!("{} has no .fig or .svg files.", shown(&from)), true, cx),
            Ok(jobs) => {
                self.dialog = Some(Dialog::Folder(FolderJob { from, out, jobs: Arc::new(jobs), step: Step::Ready, stop: Default::default() }));
                cx.notify();
            }
            Err(e) => self.say(format!("{} could not be opened. {e}", shown(&from)), true, cx),
        }
    }

    pub fn confirm_folder(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        match &self.dialog {
            Some(Dialog::Folder(FolderJob { step: Step::Ready, .. })) => self.run_folder(cx),
            Some(Dialog::Folder(FolderJob { step: Step::Over(_), .. })) => self.close_dialog(window, cx),
            _ => {}
        }
    }

    fn run_folder(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Folder(job)) = &mut self.dialog else { return };
        job.step = Step::Running(0);
        let (jobs, stop) = (job.jobs.clone(), job.stop.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut report = Report::default();
            for (i, job) in jobs.iter().enumerate() {
                let shown = this.update(cx, |this, cx| {
                    // Closing the dialog ends the work too.
                    match this.own_folder(&stop) {
                        Some(own) => own.step = Step::Running(i),
                        None => stop.store(true, Ordering::Relaxed),
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
                let done = if stop.load(Ordering::Relaxed) {
                    None
                } else {
                    let (job, stop) = (job.clone(), stop.clone());
                    cx.background_executor().spawn(async move { convert(job, stop) }).await
                };
                let Some(done) = done else {
                    report.left = jobs.len() - i;
                    break;
                };
                report.done.push(done);
            }
            let _ = this.update(cx, |this, cx| {
                match this.own_folder(&stop) {
                    Some(own) => own.step = Step::Over(Arc::new(report)),
                    None => this.say(report.summary(), report.failed() > 0, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn own_folder(&mut self, stop: &Arc<AtomicBool>) -> Option<&mut FolderJob> {
        match &mut self.dialog {
            Some(Dialog::Folder(job)) if Arc::ptr_eq(&job.stop, stop) => Some(job),
            _ => None,
        }
    }

    pub fn folder_dialog(&self, job: FolderJob, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let text = |text: String| div().text_size(px(12.5)).text_color(t.muted).child(text);
        let buttons = div().flex().justify_end().gap(px(8.));
        match &job.step {
            Step::Ready => {
                let folder = ui::stop(div().id("folder-out"))
                    .debug_selector(|| "folder-out".into())
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .rounded(px(8.))
                    .bg(t.field)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.selected))
                    .tip("Choose where the designs go")
                    .child(ui::icon("folder", 12., t.faint))
                    .child(div().flex_1().min_w_0().truncate().child(job.out.display().to_string()))
                    .on_click(cx.listener(|this, _, window, cx| this.pick(Ask::DesignFolder, window, cx)));
                let row = |label: &'static str| {
                    div().min_h(px(28.)).flex().items_center().gap(px(10.)).child(div().w(px(64.)).flex_none().text_color(t.faint).child(label))
                };
                let files = if job.jobs.len() == 1 { "1 file".to_string() } else { format!("{} files", job.jobs.len()) };
                self.sheet(460., "Import a folder of Figma files", cx)
                    .child(text(
                        "Every .fig and .svg file in the folder becomes a design. The files themselves are not changed, and designs that exist are kept."
                            .into(),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(row("From").child(div().flex_1().min_w_0().truncate().child(job.from.display().to_string())))
                            .child(row("Found").child(files))
                            .child(row("To").child(folder)),
                    )
                    .child(
                        buttons
                            .child(
                                ui::button("folder-cancel", "Cancel", false, cx)
                                    .debug_selector(|| "folder-cancel".into())
                                    .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
                            )
                            .child(
                                ui::button("folder-go", "Convert", true, cx)
                                    .debug_selector(|| "folder-go".into())
                                    .on_click(cx.listener(|this, _, _, cx| this.run_folder(cx))),
                            ),
                    )
                    .into_any_element()
            }
            Step::Running(at) => {
                let (all, stopping) = (job.jobs.len(), job.stop.load(Ordering::Relaxed));
                let name = job.jobs.get(*at).map(|j| shown(&j.from)).unwrap_or_default();
                let line = if stopping { "Stopping after this file.".to_string() } else { format!("{} of {all}: {name}", at + 1) };
                let stop = job.stop.clone();
                self.sheet(460., "Converting", cx)
                    .child(div().text_size(px(12.5)).text_color(t.muted).truncate().child(line))
                    .child(
                        div()
                            .h(px(4.))
                            .w_full()
                            .rounded_full()
                            .bg(t.field)
                            .child(div().h_full().rounded_full().bg(t.muted).w(gpui::relative(*at as f32 / all.max(1) as f32))),
                    )
                    .child(buttons.child(ui::button("folder-stop", "Stop", false, cx).debug_selector(|| "folder-stop".into()).on_click(cx.listener(
                        move |_, _, _, cx| {
                            stop.store(true, Ordering::Relaxed);
                            cx.notify();
                        },
                    ))))
                    .into_any_element()
            }
            Step::Over(report) => {
                let room = (self.area.size.height - px(230.)).max(px(140.)).min(px(420.));
                let more = report.done.len().saturating_sub(LISTED);
                // What went wrong is the first thing to see.
                let mut done: Vec<&Done> = report.done.iter().collect();
                done.sort_by_key(|d| !matches!(d.outcome, Outcome::Failed(_)));
                let rows = done.into_iter().take(LISTED).map(|d| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().text_color(t.soft).child(d.title()))
                        .children(d.lines().iter().map(|l| div().pl(px(12.)).text_color(t.faint).child(l.clone())))
                });
                let report_to_copy = report.clone();
                self.sheet(460., if report.left > 0 { "Stopped" } else { "The folder is converted" }, cx)
                    .child(text(report.summary()))
                    .child(text(format!("The designs are in {}.", job.out.display())))
                    .child(
                        div()
                            .id("folder-report")
                            .debug_selector(|| "folder-report".into())
                            .max_h(room)
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .text_size(px(12.5))
                            .children(rows)
                            .when(more > 0, |d| d.child(div().text_color(t.faint).child(format!("and {more} more")))),
                    )
                    .child(
                        buttons
                            .child(ui::button("folder-copy", "Copy the list", false, cx).debug_selector(|| "folder-copy".into()).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(report_to_copy.text()));
                                    this.say("Copied the list.", false, cx);
                                },
                            )))
                            .child(
                                ui::button("folder-ok", "OK", true, cx)
                                    .debug_selector(|| "folder-ok".into())
                                    .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}

fn shown(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
