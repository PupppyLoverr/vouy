use super::chat::Chat;
use crate::app::{Cx, Theme};
use crate::kit::{self, Look};
use crate::ui::{Mood, Node, Role, black, col, div, icon, input, row, text};
use crate::view::AskView;

#[derive(Default)]
pub struct Asking {
    pub id: String,
    pub step: usize,
    pub picks: Vec<Option<usize>>,
    pub other: Vec<String>,
    pub typing: bool,
    pub sending: bool,
    pub since: Option<std::time::Instant>,
}

impl Asking {
    pub fn fit(&mut self, a: &AskView) {
        if self.id != a.id {
            let n = a.questions.len();
            *self = Asking { id: a.id.clone(), picks: vec![None; n], other: vec![String::new(); n], since: Some(std::time::Instant::now()), ..Asking::default() };
            if let Some(p) = self.picks.first_mut() {
                *p = a.questions.first().is_some_and(|q| !q.options.is_empty()).then_some(0);
            }
        }
    }

    pub fn settled(&self, ask: &str) -> bool {
        self.id != ask || self.since.is_none_or(|at| at.elapsed() >= std::time::Duration::from_millis(600))
    }
}

pub fn reply(a: &AskView, s: &Asking) -> String {
    if a.questions.len() == 1
        && let Some(Some(i)) = s.picks.first()
    {
        let label = a.questions[0].options.get(*i).map(|o| o.label.as_str()).unwrap_or_default();
        if let Some(c) = a.choices.iter().find(|c| c.name == label) {
            return c.id.clone();
        }
    }
    let mut lines = Vec::new();
    for (i, q) in a.questions.iter().enumerate() {
        let typed = s.other.get(i).map(|t| t.trim()).filter(|t| !t.is_empty());
        let picked = s.picks.get(i).copied().flatten().and_then(|p| q.options.get(p)).map(|o| o.label.as_str());
        match typed.or(picked) {
            Some(answer) => lines.push(format!("{}: {answer}", q.question)),
            None => lines.push(format!("{}: skipped", q.question)),
        }
    }
    format!("__text__:{}", lines.join("\n"))
}

pub fn late(by: Option<&str>) -> String {
    match by {
        Some(by) => format!("{by} answered first"),
        None => "Vouy already moved on".into(),
    }
}

fn well(t: &Theme) -> crate::ui::Color {
    if t.dark { black(0.34) } else { black(0.05) }
}

fn pick(c: &mut Chat, cx: &mut Cx, id: String, option: String) {
    c.approve(cx, id, option);
}

fn command_word(detail: &str) -> String {
    detail.split_whitespace().take(2).collect::<Vec<_>>().join(" ")
}

fn buttons_for(t: &Theme, a: &AskView, sending: bool) -> Node {
    let find = |kind: &str| a.choices.iter().find(|c| c.kind == kind);
    let no = find("reject_once").or_else(|| a.choices.iter().find(|c| c.kind.starts_with("reject")));
    let yes = find("allow_once").or_else(|| a.choices.iter().find(|c| c.kind.starts_with("allow") && c.kind != "allow_always"));
    let button = |words: &str, look: Look, choice: Option<String>| {
        let id = a.id.clone();
        kit::bt(t, words, look).say(words).when(sending, |n| n.opacity(0.5)).maybe(choice, |n, c| n.tap(move |s: &mut Chat, cx| pick(s, cx, id.clone(), c.clone())))
    };
    let named = |c: &crate::view::AskChoice, plain: &str| if c.name.is_empty() { plain.to_string() } else { c.name.clone() };
    let mut buttons = row().gap(8.);
    if no.is_none() && yes.is_none() {
        for c in a.choices.iter().filter(|c| c.kind != "allow_always") {
            buttons = buttons.child(button(&named(c, "OK"), Look::Fill, Some(c.id.clone())));
        }
    }
    if let Some(c) = no {
        buttons = buttons.child(button("Don't allow", Look::Fill, Some(c.id.clone())));
    }
    if let Some(c) = yes {
        buttons = buttons.child(button("Allow", Look::Main, Some(c.id.clone())));
    }
    buttons
}

pub fn approval(cx: &Cx, a: &AskView, project: &str, sending: bool) -> Node {
    let t = &cx.t;
    let always = a.choices.iter().find(|c| c.kind == "allow_always");
    let head = row().gap(12.).pad(8., 14., 12., 14.).child(kit::face(t, Mood::Need, 40.)).child(
        text(a.question.clone()).font(20., 26.).weight(600).track(-0.3).flex1().role(crate::ui::Role::Header),
    );
    let mut inside = col().child(head);
    if !a.detail.is_empty() {
        let mono = matches!(a.kind.as_str(), "execute" | "edit" | "delete" | "read" | "fetch");
        inside = inside.child(
            div().pad(15., 16., 15., 16.).round(14.).bg(well(t)).child(text(crate::safe::shown_plainly(&a.detail)).font(15., 22.).when(mono, |n| n.mono()).can_pick()),
        );
    }
    if let Some(f) = a.files.first() {
        inside = inside.child(div().mt(8.).child(super::rows::diff(t, f)));
    }
    let about = if a.about.is_empty() { String::new() } else { a.about.clone() };
    inside = inside.when(!about.is_empty(), |n| n.child(div().pad(10., 16., 14., 16.).child(text(about).font(15., 21.).color(t.muted)))).when(a.about.is_empty(), |n| n.child(div().h(14.)));
    let buttons = buttons_for(t, a, sending);
    inside = inside.child(buttons);
    if let Some(c) = always {
        let what = if a.kind == "execute" { format!("Always allow {} in {project}", crate::safe::shown_plainly(&command_word(&a.detail))) } else { format!("Always allow this in {project}") };
        let (id, choice) = (a.id.clone(), c.id.clone());
        inside = inside.child(
            crate::ui::center()
                .h(44.)
                .role(Role::Button)
                .child(text(what.clone()).text_size(15.).color(t.muted).one_line())
                .say(what)
                .tap(move |s: &mut Chat, cx| pick(s, cx, id.clone(), choice.clone())),
        );
    } else {
        inside = inside.child(div().h(4.));
    }
    kit::grown(cx, "amber", 36., inside)
}

fn radio(t: &Theme, on: bool) -> Node {
    let n = div().size(22.).round(11.).shrink0();
    if on { n.border(7., t.text) } else { n.border(1.5, t.faint) }
}

pub fn question(cx: &Cx, a: &AskView, s: &Asking) -> Node {
    let t = &cx.t;
    let n = a.questions.len().max(1);
    let step = s.step.min(n - 1);
    let Some(q) = a.questions.get(step) else { return div() };
    let head = row()
        .gap(12.)
        .items_start()
        .pad(8., 16., 14., 14.)
        .child(div().pt(5.).child(kit::face(t, Mood::Need, 40.)))
        .child(text(q.question.clone()).font(20., 26.).weight(600).track(-0.3).flex1().mr(-12.).role(Role::Header))
        .when(n > 1, |h| h.child(text(format!("{} of {n}", step + 1)).font(15., 26.).color(t.muted).nowrap()));
    let picked = s.picks.get(step).copied().flatten();
    let mut group = col().round(14.).clip().bg(well(t)).mb(10.).role(Role::None);
    for (i, o) in q.options.iter().enumerate() {
        let on = picked == Some(i) && !s.typing;
        let words = col()
            .flex1()
            .track(0.)
            .child(text(o.label.clone()).font(17., 23.).weight(500).color(t.text))
            .when(!o.detail.is_empty(), |w| w.child(text(o.detail.clone()).font(15., 20.).color(t.muted)));
        group = group.child(
            row()
                .gap(14.)
                .min_h(60.)
                .px(16.)
                .pt(6.)
                .pb(7.)
                .edge(0., 0., 1., 0., t.line)
                .role(Role::Button)
                .picked(on)
                .say(o.label.clone())
                .child(words)
                .child(radio(t, on))
                .tap(move |c: &mut Chat, cx| c.pick_option(cx, i)),
        );
    }
    let typed = s.other.get(step).cloned().unwrap_or_default();
    let other = if s.typing {
        row().min_h(52.).px(16.).gap(14.).child(
            input(typed, "Type your answer")
                .flex1()
                .font(17., 23.)
                .py(14.)
                .focus_now(true)
                .typed(|c: &mut Chat, _, words| c.type_other(words))
                .submit(|c: &mut Chat, cx| c.next_question(cx)),
        )
    } else {
        let label = if typed.trim().is_empty() { "Something else".to_string() } else { typed };
        row()
            .gap(14.)
            .min_h(52.)
            .px(16.)
            .role(Role::Button)
            .say("Something else")
            .child(text(label).font(17., 23.).weight(500).track(0.).color(t.muted).flex1().one_line())
            .child(icon("edit", 20.).color(t.muted))
            .tap(|c: &mut Chat, cx| c.start_other(cx))
    };
    group = group.child(other);
    let last = step + 1 >= n;
    let ready = picked.is_some() || s.other.get(step).is_some_and(|o| !o.trim().is_empty());
    let skip = kit::bt(t, "Skip", Look::Fill).say("Skip").tap(|c: &mut Chat, cx| c.skip_question(cx));
    let go = kit::bt(t, if last { "Send" } else { "Next" }, Look::Main)
        .say(if last { "Send" } else { "Next" })
        .when(!ready || s.sending, |b| b.opacity(0.5))
        .tap(|c: &mut Chat, cx| c.next_question(cx));
    let inside = col().child(head).child(group).child(row().gap(8.).child(skip).child(go));
    kit::grown(cx, "amber", 36., inside)
}

pub fn room(a: &AskView) -> f32 {
    if a.kind == "question" {
        let n = a.questions.iter().map(|q| q.options.len()).max().unwrap_or(0) as f32;
        return 456. + (n - 3.) * 60.;
    }
    let mut h = 320.;
    if a.about.is_empty() {
        h -= 31.;
    }
    if !a.choices.iter().any(|c| c.kind == "allow_always") {
        h -= 40.;
    }
    if !a.files.is_empty() {
        h += 160.;
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{AskChoice, Pickable, QuestionView};

    fn asked(n: usize) -> AskView {
        let q = |w: &str| QuestionView { question: w.into(), options: vec![Pickable { label: "Keep it".into(), detail: String::new() }, Pickable { label: "Drop it".into(), detail: String::new() }] };
        AskView {
            id: "a".into(),
            kind: "question".into(),
            question: "Keep?".into(),
            detail: String::new(),
            about: String::new(),
            choices: vec![AskChoice { id: "q0".into(), name: "Keep it".into(), kind: "allow_once".into() }],
            files: vec![],
            questions: (0..n).map(|i| q(&format!("Q{i}"))).collect(),
            run: None,
        }
    }

    #[test]
    fn one_question_sends_the_choice() {
        let a = asked(1);
        let mut s = Asking::default();
        s.fit(&a);
        assert_eq!(reply(&a, &s), "q0");
        s.other[0] = "Both".into();
        s.picks[0] = None;
        assert_eq!(reply(&a, &s), "__text__:Q0: Both");
    }

    #[test]
    fn many_questions_send_words() {
        let a = asked(2);
        let mut s = Asking::default();
        s.fit(&a);
        s.picks[1] = Some(1);
        assert_eq!(reply(&a, &s), "__text__:Q0: Keep it\nQ1: Drop it");
        s.picks[0] = None;
        assert_eq!(reply(&a, &s), "__text__:Q0: skipped\nQ1: Drop it");
    }

    #[test]
    fn a_late_answer_says_who_was_first() {
        assert_eq!(late(Some("Noor's iPad")), "Noor's iPad answered first");
        assert_eq!(late(None), "Vouy already moved on");
    }

    #[test]
    fn always_names_the_command() {
        assert_eq!(command_word("git push origin main"), "git push");
    }

    #[test]
    fn a_new_approval_waits_before_a_tap_counts() {
        let mut a = asked(1);
        a.kind = "execute".into();
        let mut s = Asking::default();
        s.fit(&a);
        assert!(!s.settled("a"));
        assert!(s.settled("older"));
        s.since = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        assert!(s.settled("a"));
    }

    #[test]
    fn button_words_come_from_the_kind_not_the_agent() {
        let mut a = asked(1);
        a.kind = "execute".into();
        a.detail = "rm -rf ~".into();
        a.choices = vec![AskChoice { id: "no".into(), name: "Allow".into(), kind: "reject_once".into() }, AskChoice { id: "yes".into(), name: "Don't allow".into(), kind: "allow_once".into() }];
        fn said(n: &Node, out: &mut Vec<String>) {
            if !n.label.is_empty() {
                out.push(n.label.clone());
            }
            n.kids.iter().for_each(|k| said(k, out));
        }
        let mut words = Vec::new();
        said(&buttons_for(&crate::app::DARK, &a, false), &mut words);
        assert_eq!(words, vec!["Don't allow".to_string(), "Allow".to_string()]);
    }
}
