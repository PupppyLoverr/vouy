use crate::app::{App, Cmd, Cx, How, Screen};
use crate::kit::{self, Look};
use crate::ui::{Keys, Node, Return, Role, col, icon, input, row, scroll, text};

pub const MAIL: &str = "";
const ISSUES: &str = "https://github.com/mohameodo/vouy/issues/new";
const MOST: usize = 1500;
const NOTE: usize = 600;

const WHY: [(&str, &str); 3] = [("harm", "It's harmful or unsafe"), ("wrong", "It's wrong or made up"), ("other", "Something else")];

pub struct Report {
    words: String,
    from: String,
    why: Option<usize>,
    note: String,
    add: bool,
}

pub fn report(cx: &mut App, words: &str, from: &str) {
    cx.present(Report { words: words.into(), from: from.into(), why: None, note: String::new(), add: true }, How::Sheet);
}

pub fn body(why: &str, note: &str, from: &str, words: Option<&str>) -> String {
    let mut out = format!("Reason: {why}\nWhere: {from}\nApp: Vouy {}\n", super::about::version());
    let note = cut(note.trim(), NOTE);
    if !note.is_empty() {
        out.push_str(&format!("Note: {note}\n"));
    }
    if let Some(w) = words.map(str::trim).filter(|w| !w.is_empty()) {
        let kept = cut(w, MOST);
        let more = if kept.len() < w.len() { "..." } else { "" };
        out.push_str(&format!("\nThe reply:\n{kept}{more}\n"));
    }
    out
}

fn cut(s: &str, most: usize) -> &str {
    let end = s.char_indices().map(|(i, c)| i + c.len_utf8()).take_while(|e| *e <= most).last().unwrap_or(0);
    &s[..end]
}

pub fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn link(mail: bool, body: &str) -> String {
    let title = "Report a reply";
    if mail { format!("mailto:{MAIL}?subject={}&body={}", enc(title), enc(body)) } else { format!("{ISSUES}?title={}&body={}", enc(title), enc(body)) }
}

impl Report {
    fn text(&self) -> Option<String> {
        let why = WHY.get(self.why?)?.1;
        Some(body(why, &self.note, &self.from, self.add.then_some(self.words.as_str())))
    }

    fn send(&mut self, cx: &mut Cx, mail: bool) {
        let Some(b) = self.text() else {
            cx.sorry("Pick a reason first.");
            return;
        };
        cx.back();
        cx.cmd(Cmd::Visit { url: link(mail, &b) });
    }
}

impl Screen for Report {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let reasons = WHY.iter().enumerate().map(|(i, (id, words))| {
            let on = self.why == Some(i);
            row()
                .h(52.)
                .px(18.)
                .key(*id)
                .role(Role::Button)
                .picked(on)
                .child(text(*words).font(17., 24.).flex1().one_line())
                .when(on, |n| n.child(icon("check", 21.).color(t.info)))
                .tap(move |s: &mut Report, _cx| s.why = Some(i))
        });
        let note = input(self.note.clone(), "Add a few words, if you like")
            .h(52.)
            .px(16.)
            .bg(t.fill2)
            .round(14.)
            .text_size(17.)
            .key("note")
            .keys(Keys::Text, Return::Done)
            .typed(|s: &mut Report, _cx, w| s.note = w.into());
        let add = super::sw(&t, "Add the reply's words", "", self.add).switched(|s: &mut Report, _cx, on| s.add = on);
        let shown = self.text().unwrap_or_else(|| "Pick a reason to see what will be sent.".into());
        let preview = col()
            .mx(18.)
            .mt(14.)
            .pad(14., 14., 14., 14.)
            .round(14.)
            .bg(t.fill)
            .gap(6.)
            .child(text("What will be sent").font(14., 19.).weight(600).color(t.muted))
            .child(text(shown).font(14., 20.).color(t.soft).can_pick());
        let mut buttons = row().px(18.).pt(16.).gap(10.);
        if !MAIL.is_empty() {
            buttons = buttons.child(kit::bt(&t, "Email it", Look::Fill).tap(|s: &mut Report, cx| s.send(cx, true)));
        }
        buttons = buttons.child(kit::bt(&t, "Open the issue page", Look::Main).tap(|s: &mut Report, cx| s.send(cx, false)));
        let words = "Nothing is sent from the app. You see the report first, then send it from Mail or the issue page.";
        let inside = col()
            .child(col().px(18.).pb(6.).child(text(words).font(16., 23.).color(t.muted)))
            .kids(reasons)
            .child(col().px(18.).pt(8.).child(note))
            .child(col().mx(-16.).pt(12.).child(kit::grp(&t, [add])))
            .child(preview)
            .child(buttons);
        kit::sheet(cx, "Report this reply", None, [scroll().max_h((cx.room.h * 0.72).max(300.)).child(inside)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_holds_only_what_was_chosen() {
        let b = body("It's wrong or made up", "  ", "A task", None);
        assert!(b.contains("Reason: It's wrong or made up") && !b.contains("Note") && !b.contains("The reply"));
        let b = body("Something else", "rude", "Crew, Scout", Some("hello there"));
        assert!(b.contains("Note: rude") && b.ends_with("The reply:\nhello there\n"));
        assert_eq!(body("x", "", "y", Some(&"a".repeat(2000))).matches('a').count(), MOST + 1);
    }

    #[test]
    fn long_words_keep_the_link_short() {
        let b = body("Something else", &"é".repeat(5000), "A task", Some(&"字".repeat(5000)));
        assert!(b.contains(&"é".repeat(NOTE / 2)) && b.contains(&"字".repeat(MOST / 3)) && b.contains("..."));
        assert!(link(false, &b).len() < 8000, "{}", link(false, &b).len());
    }

    #[test]
    fn links_are_escaped() {
        assert_eq!(enc("a b&c/é"), "a%20b%26c%2F%C3%A9");
        assert!(link(false, "x y").starts_with("https://github.com/mohameodo/vouy/issues/new?title=Report%20a%20reply&body=x%20y"));
        assert!(link(true, "x").starts_with("mailto:"));
    }
}
