//! The person's own servers: the menu under the message box that picks where a
//! new task runs, and the list in Settings.

use gpui::{AnyElement, Context, Entity, SharedString, div, prelude::*, px};

use crate::app::VouyApp;
use crate::i18n::tr;
use crate::remote_engine as re;
use crate::theme::Theme;
use crate::ui::text_input::TextInput;
use crate::ui::{button, field, menu_item, menu_title, spinner};
use crate::view_settings::Section;

/// The server whose projects the menu shows. None while they load.
#[derive(Default)]
pub struct Servers {
    open: Option<(String, Option<Result<Vec<String>, String>>)>,
    connecting: bool,
    asking: bool,
    phone: Option<Phone>,
}

struct Phone {
    server: String,
    link: String,
    code: std::sync::Arc<gpui::RenderImage>,
}

impl VouyApp {
    pub(crate) fn place_menu(&self, in_worktree: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let here = re::split(&self.cwd).map(|s| s.0.to_string());
        if let Some((id, found)) = &self.servers.open {
            let name = re::server(id).map(|s| s.name).unwrap_or_default();
            let mut items = vec![menu_title(name, cx)];
            let note = |text: String| div().px(px(10.)).py(px(6.)).max_w(px(300.)).text_size(px(12.5)).text_color(t.muted).child(text).into_any_element();
            match found {
                None => items.push(div().px(px(10.)).py(px(6.)).child(spinner("server-wait", 14., t.muted)).into_any_element()),
                Some(Err(e)) => items.push(note(e.clone())),
                Some(Ok(list)) => {
                    for (i, path) in list.iter().enumerate() {
                        let to = path.clone();
                        let name = path.rsplit('/').next().unwrap_or_default().to_string();
                        items.push(menu_item(("server-project", i), name, *path == self.cwd, cx).on_click(cx.listener(move |this, _, _, cx| this.go_to_project(to.clone(), cx))).into_any_element());
                    }
                    let (id, list) = (id.clone(), list.clone());
                    items.push(menu_item("server-new", tr("New project"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.new_server_project(&id, &list, cx))).into_any_element());
                }
            }
            return self.popover("instance", items, cx);
        }
        let mut items = vec![
            menu_item("inst-local", tr("Local"), here.is_none() && !in_worktree, cx)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.worktree.picked = false;
                    this.menu = None;
                    this.leave_server(cx);
                    cx.notify();
                }))
                .into_any_element(),
        ];
        if here.is_none() {
            items.push(self.worktree_menu_item(cx));
        }
        for s in re::servers() {
            let id = s.id.clone();
            items.push(
                menu_item(SharedString::from(format!("inst-{id}")), s.name, here.as_ref() == Some(&id), cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_server(id.clone(), cx)))
                    .into_any_element(),
            );
        }
        items.push(
            menu_item("inst-manage", tr("Connect a server"), false, cx)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    this.show_settings(Section::General, cx);
                }))
                .into_any_element(),
        );
        self.popover("instance", items, cx)
    }

    pub(crate) fn toggle_place_menu(&mut self, cx: &mut Context<Self>) {
        self.servers.open = None;
        self.menu = if self.menu.as_deref() == Some("instance") { None } else { Some("instance".into()) };
        cx.notify();
    }

    fn show_server(&mut self, id: String, cx: &mut Context<Self>) {
        self.servers.open = Some((id.clone(), None));
        cx.notify();
        let ask = id.clone();
        let found = cx.background_executor().spawn(async move { re::folders(&ask) });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |app, cx| {
                if let Some((_, list)) = app.servers.open.as_mut().filter(|o| o.0 == id) {
                    *list = Some(found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn go_to_project(&mut self, path: String, cx: &mut Context<Self>) {
        self.menu = None;
        self.worktree.picked = false;
        crate::threads::set_hidden(&path, false);
        if !self.projects.iter().any(|p| p.path == path) {
            self.projects.insert(0, crate::threads::Project { name: crate::threads::display_name(&path), path: path.clone(), threads: vec![] });
        }
        self.new_thread_in(path, cx);
    }

    /// Opens the first project on a server, or makes one. It works with nothing on this computer.
    fn open_server(&mut self, id: String, cx: &mut Context<Self>) {
        let found = cx.background_executor().spawn(async move {
            match re::folders(&id)?.into_iter().next() {
                Some(path) => Ok(path),
                None => re::new_folder(&id, &free_name(&[])),
            }
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |app, cx| match found {
                Ok(path) => {
                    app.settings_open = false;
                    app.go_to_project(path, cx);
                }
                Err(e) => app.done(Err(e), "", false, cx),
            });
        })
        .detach();
    }

    fn new_server_project(&mut self, id: &str, taken: &[String], cx: &mut Context<Self>) {
        let name = free_name(taken);
        self.servers.open = Some((id.to_string(), None));
        cx.notify();
        let id = id.to_string();
        let ask = id.clone();
        let made = cx.background_executor().spawn(async move { re::new_folder(&ask, &name) });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |app, cx| match made {
                Ok(path) => app.go_to_project(path, cx),
                Err(e) => {
                    app.servers.open = Some((id, Some(Err(e))));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Back to a project on this computer, when the open one is on a server.
    fn leave_server(&mut self, cx: &mut Context<Self>) {
        if !re::is_remote(&self.cwd) {
            return;
        }
        let local = self.projects.iter().map(|p| p.path.clone()).find(|p| std::path::Path::new(p).is_dir());
        let home = || dirs::home_dir().unwrap_or_default().to_string_lossy().into_owned();
        self.new_thread_in(local.unwrap_or_else(home), cx);
    }

    fn connect_server(&mut self, link: &Entity<TextInput>, cx: &mut Context<Self>) {
        let text = link.read(cx).text().trim().to_string();
        if text.is_empty() || self.servers.connecting {
            return;
        }
        self.servers.connecting = true;
        cx.notify();
        let link = link.clone();
        let pair = cx.background_executor().spawn(async move { re::pair(&text) });
        cx.spawn(async move |this, cx| {
            let made = pair.await;
            let _ = this.update(cx, |app, cx| {
                app.servers.connecting = false;
                if let Ok(ref inst) = made {
                    re::clear_org_info(&inst.id);
                    link.update(cx, |i, cx| i.set_text(String::new(), cx));
                }
                app.done(made.map(|_| ()), "Connected. Pick it under the message box when you start a task.", false, cx);
            });
        })
        .detach();
    }

    fn connect_server_google(&mut self, link: &Entity<TextInput>, cx: &mut Context<Self>) {
        let typed = link.read(cx).text().trim().to_string();
        let target = if !typed.is_empty() {
            typed
        } else if let Some(first) = re::servers().into_iter().next() {
            first.url
        } else {
            String::new()
        };
        match re::google_auth_url(&target) {
            Ok(url) => {
                cx.open_url(&url);
                self.done(Ok(()), "Opened Google sign-in in your browser. Paste the returned link to finish connecting.", false, cx);
            }
            Err(e) => self.done(Err(e), "", false, cx),
        }
    }

    fn open_server_admin(&mut self, server_url: &str, cx: &mut Context<Self>) {
        match re::admin_panel_url(server_url) {
            Ok(url) => cx.open_url(&url),
            Err(e) => self.done(Err(e), "", false, cx),
        }
    }

    fn pair_phone(&mut self, id: String, cx: &mut Context<Self>) {
        if self.servers.asking {
            return;
        }
        self.servers.asking = true;
        cx.notify();
        let ask = id.clone();
        let made = cx.background_executor().spawn(async move {
            let link = re::phone_link(&ask)?;
            let code = drawn(&link).ok_or_else(|| tr("Could not render QR code"))?;
            Ok::<_, String>((link, code))
        });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |app, cx| {
                app.servers.asking = false;
                match made {
                    Ok((link, code)) => {
                        app.servers.phone = Some(Phone { server: id, link, code });
                        cx.notify();
                    }
                    Err(e) => app.done(Err(e), "", false, cx),
                }
            });
        })
        .detach();
    }

    fn phone_panel(&self, phone: &Phone, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let link = phone.link.clone();
        let copy = button("server-phone-copy", tr("Copy link"), false, cx).on_click(cx.listener(move |this, _, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()));
            this.done(Ok(()), "Mobile pair link copied", false, cx);
        }));
        let hide = button("server-phone-hide", tr("Hide QR"), false, cx).on_click(cx.listener(|this, _, _, cx| {
            this.servers.phone = None;
            cx.notify();
        }));
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(px(13.5)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(t.text).child(tr("Scan with Vouy mobile")))
            .child(div().text_size(px(12.)).text_color(t.muted).child(tr("Open Vouy on your phone and tap Scan the code. The code works once, for one hour.")))
            .child(div().pt(px(4.)).flex().gap(px(6.)).child(copy).child(hide));
        let code = div().p(px(10.)).rounded(px(14.)).bg(gpui::white()).child(gpui::img(phone.code.clone()).size(px(148.)));
        div().p(px(16.)).rounded(px(18.)).bg(t.hover).flex().items_center().gap(px(16.)).child(code).child(words).into_any_element()
    }

    fn ensure_org_loaded(&self, id: &str, cx: &mut Context<Self>) {
        if re::org_info(id).is_some() || !re::claim_org_fetch(id) {
            return;
        }
        let id = id.to_string();
        let fetch = cx.background_executor().spawn(async move { re::fetch_org_info(&id) });
        cx.spawn(async move |this, cx| {
            if fetch.await.is_some() {
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    pub(crate) fn server_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = *Theme::get(cx);
        let mut rows: Vec<AnyElement> = re::servers()
            .into_iter()
            .enumerate()
            .flat_map(|(i, s)| {
                self.ensure_org_loaded(&s.id, cx);
                let org_line = re::org_info(&s.id).map(|org| match org.user_email {
                    Some(email) => format!("{} · {} / {} seats · {email}", org.name, org.seat_count, org.max_seats),
                    None => format!("{} · {} / {} seats", org.name, org.seat_count, org.max_seats),
                });
                let id_remove = s.id.clone();
                let remove = button(("server-remove", i), tr("Remove"), false, cx).on_click(cx.listener(move |this, _, _, cx| {
                    re::clear_org_info(&id_remove);
                    let res = crate::remote_server::remove_instance(&id_remove);
                    if re::split(&this.cwd).is_some_and(|(srv, _)| srv == id_remove) {
                        this.leave_server(cx);
                    }
                    this.done(res, "Server removed", false, cx);
                }));
                let admin_url = s.url.clone();
                let admin = button(("server-admin", i), tr("Admin Panel"), false, cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.open_server_admin(&admin_url, cx);
                }));
                let id_open = s.id.clone();
                let open = button(("server-open", i), tr("Open"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.open_server(id_open.clone(), cx)));
                let id_phone = s.id.clone();
                let phone = button(("server-phone", i), tr("Pair mobile app"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.pair_phone(id_phone.clone(), cx)));
                let panel = self.servers.phone.as_ref().filter(|p| p.server == s.id).map(|p| self.phone_panel(p, cx));
                let row = self
                    .row(
                        s.name,
                        org_line,
                        div().flex().items_center().gap(px(6.)).child(open).child(phone).child(admin).child(remove).into_any_element(),
                        cx,
                    )
                    .into_any_element();
                [Some(row), panel].into_iter().flatten()
            })
            .collect();
        let link = self.prefs.server_link.clone();
        let google_link = self.prefs.server_link.clone();
        rows.push(
            div()
                .py(px(10.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().text_size(px(12.)).text_color(t.muted).child(tr("Run Vouy on a computer that is always on. Paste a server link or connect with Google.")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().child(field(&self.prefs.server_link, cx)))
                        .child(button("server-connect", tr(if self.servers.connecting { "Connecting…" } else { "Connect" }), true, cx).on_click(cx.listener(move |this, _, _, cx| this.connect_server(&link, cx))))
                        .child(button("server-google", tr("Connect with Google"), false, cx).on_click(cx.listener(move |this, _, _, cx| this.connect_server_google(&google_link, cx)))),
                )
                .into_any_element(),
        );
        rows
    }
}

fn drawn(link: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
    const EACH: u32 = 8;
    const RIM: u32 = 2;
    let code = qrcode::QrCode::new(link).ok()?;
    let (wide, cells) = (code.width() as u32, code.to_colors());
    let side = (wide + RIM * 2) * EACH;
    let dark = |v: u32| (v / EACH).checked_sub(RIM).filter(|v| *v < wide);
    let pixels = image::RgbaImage::from_fn(side, side, |x, y| match (dark(x), dark(y)) {
        (Some(x), Some(y)) if cells[(y * wide + x) as usize] == qrcode::Color::Dark => image::Rgba([0, 0, 0, 255]),
        _ => image::Rgba([255, 255, 255, 255]),
    });
    Some(std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)])))
}

fn free_name(taken: &[String]) -> String {
    let used = |n: &str| taken.iter().any(|p| p.rsplit('/').next() == Some(n));
    (1..).map(|i| if i == 1 { "project".to_string() } else { format!("project-{i}") }).find(|n| !used(n)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_link_becomes_a_square_code() {
        let link = format!("vouy://192.168.1.9:7332/?pin={}&code={}", "p".repeat(43), "c".repeat(22));
        let size = super::drawn(&link).unwrap().size(0);
        assert_eq!(size.width, size.height);
        assert!(size.width.0 % 8 == 0 && size.width.0 > 200);
    }

    #[test]
    fn a_new_project_never_takes_a_used_name() {
        let taken = ["vouy:/a/work/project".to_string(), "vouy:/a/work/project-2".to_string()];
        assert_eq!(super::free_name(&[]), "project");
        assert_eq!(super::free_name(&taken), "project-3");
    }
}
