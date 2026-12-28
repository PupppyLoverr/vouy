//! A scene card in the right column of the whole film. Every field is typed where it stands.

use gpui::{AnyElement, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use vv_core::papers::{Body, How, SceneCard, ShotCard};

use crate::acts;
use crate::column::Column;
use crate::names::length_name;
use crate::papers::{self, follow, spoken, written};
use crate::theme::{Sizes, Theme};
use crate::typing::{self, Part, What, typing};
use crate::ui::{button, control_context, field, frame_line, h, icon_button, key_focus, nth, scroll_area, v};

/// What stands for a shot: "No picture yet" while there is none.
fn picture(s: &ShotCard) -> &'static str {
    match (&s.clip, &s.from, &s.body) {
        (Some(_), ..) => "In the film",
        (_, Some(_), _) => "From the footage",
        (_, _, Some(Body::Picture { media: None, .. })) | (_, _, None) => "No picture yet",
        _ => "Drawn",
    }
}

impl Column {
    /// A text that becomes a field when it is pressed. `add` stands where there is no text.
    fn block(&self, key: u64, what: What, text: &str, add: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let inside = |on: bool| follow(on, key, &self.last, &self.card);
        if let Some(input) = typing(cx).read(cx).field(what) {
            let on = gpui::Focusable::focus_handle(input.read(cx), cx).is_focused(window);
            return div().relative().w_full().child(field(&input).side()).child(inside(on)).into_any_element();
        }
        let id: gpui::ElementId = ("card-block", key).into();
        let (focus, by_key) = key_focus(&id, window, cx);
        let on = focus.is_focused(window) && by_key;
        let open = move |window: &mut Window, cx: &mut gpui::App| {
            let back = crate::whole_film::focus(cx).unwrap_or_else(|| cx.focus_handle());
            typing::start(what, back, window, cx)
        };
        if text.is_empty() {
            let b = button(id, add).focus(&focus).ghost().on_click(move |_, window, cx| open(window, cx));
            return h().relative().child(b).child(inside(on)).ml(px(-12.)).into_any_element();
        }
        div()
            .id(id)
            .relative()
            .w_full()
            .px(px(8.))
            .mx(px(-8.))
            .py(px(3.))
            .rounded(crate::theme::R_FIELD)
            .hover(|d| d.bg(t.hover))
            .cursor_text()
            .track_focus(&focus)
            .key_context(control_context())
            .role(gpui::Role::Button)
            .aria_label(SharedString::from(text.to_string()))
            .child(SharedString::from(text.to_string()))
            .child(inside(on))
            .when(on, |d| d.child(frame_line(crate::theme::R_FIELD, px(0.), px(2.), t.focus)))
            .on_click(move |_, window, cx| open(window, cx))
            .into_any_element()
    }

    /// The fields of a card, from its purpose to its shots.
    pub fn card(&self, c: &SceneCard, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let id = c.id;
        let head = |text: &'static str| s.label.on(div()).pt(px(12.)).text_color(t.dim).child(text);
        let mut all: Vec<AnyElement> = vec![];
        let by = crate::ai_state::built_in_first(cx);
        all.push(head("What it is for").into_any_element());
        all.push(self.block(1, What::Card(id, Part::Purpose), &c.purpose, "Write what it is for", window, cx));

        all.push(head("Words").into_any_element());
        for (i, w) in c.words.iter().enumerate() {
            // Words of the footage are what somebody said there. They can go, and never change.
            let text = if w.how == How::Dialogue {
                div().w_full().py(px(3.)).child(w.text.clone()).into_any_element()
            } else {
                self.block(100 + i as u64, What::Card(id, Part::Words(i)), &w.text, "Write the words", window, cx)
            };
            let who = w.who.and_then(|who| crate::state::app(cx).read(cx).project.papers.as_ref()?.cast.iter().find(|x| x.id == who).map(|x| x.name.clone()));
            let says: SharedString = who.map_or(spoken(w.how), |n| format!("{}, {n}", spoken(w.how)).into());
            let row = v().flex_1().min_w_0().child(text).child(s.label.on(div()).text_color(t.faint).child(says));
            let off = icon_button(("words-off", i), "x").tip("Remove these words").on_click(move |_, _, cx| papers::remove_words(id, i, cx));
            all.push(h().w_full().items_start().gap(px(12.)).child(row).child(off).into_any_element());
        }
        let voice = self.block(50, What::Card(id, Part::NewWords(How::Narration)), "", "Add words for the voice", window, cx);
        let screen = self.block(51, What::Card(id, Part::NewWords(How::OnScreen)), "", "Add words on the screen", window, cx);
        all.extend([voice, screen]);

        all.push(head("Shots").into_any_element());
        for (i, x) in c.shots.iter().enumerate() {
            let shot = x.id;
            let mut says = picture(x).to_string();
            for more in [&x.size, &x.movement] {
                if !more.is_empty() {
                    says.push_str(&format!(", {more}"));
                }
            }
            if x.seconds > 0. {
                says.push_str(&format!(", {}", length_name(x.seconds)));
            }
            let text = self.block(1_000 + shot, What::Card(id, Part::Shot(shot)), &x.text, "Write what it shows", window, cx);
            let row = v().flex_1().min_w_0().child(text).child(s.label.on(div()).text_color(t.faint).child(says));
            let off = icon_button(nth("shot-off", shot), "x").tip("Remove this shot").on_click(move |_, _, cx| papers::remove_shot(shot, cx));
            let number = div().flex_none().w(px(18.)).pt(px(3.)).text_color(t.dim).child((i + 1).to_string());
            all.push(h().w_full().items_start().gap(px(12.)).child(number).child(row).child(off).into_any_element());
        }
        all.push(self.block(52, What::Card(id, Part::NewShot), "", "Add a shot", window, cx));

        if !c.sound.is_empty() {
            let moods: Vec<&str> = c.sound.iter().map(|x| x.mood.as_str()).filter(|m| !m.is_empty()).collect();
            all.push(head("Music").into_any_element());
            all.push(div().w_full().child(moods.join(", then ")).into_any_element());
        }
        let blank = c.purpose.is_empty() && c.words.is_empty() && c.shots.is_empty() && c.sound.is_empty();
        all.extend(written(&c.mark, &by).filter(|_| !blank).map(|w| s.label.on(div()).pt(px(16.)).pb(px(12.)).text_color(t.faint).child(w).into_any_element()));
        // The fields have an edge around them, so there is room for it at both sides.
        let inside = v().flex_none().w_full().px(px(8.)).gap(px(4.)).children(all);
        div().flex_1().min_h(px(60.)).mx(px(-8.)).child(scroll_area("scene-card").track(&self.card).on(t.stage).child(inside)).into_any_element()
    }

    /// A scene that is written and not in the film yet.
    pub fn planned(&self, c: &SceneCard, number: usize, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let id = c.id;
        let typed = typing(cx).read(cx).what();
        let typed = |part| typed == Some(What::Card(id, part));
        // It is the title, so it looks like one until it is typed.
        let title = if typed(Part::Name) { div() } else { s.title.on(div()) };
        let title = title.flex_1().min_w_0().child(self.block(2, What::Card(id, Part::Name), &c.name, "Write a name", window, cx));
        let long = s.body.number().on(div()).flex_none().text_right().w(px(if typed(Part::Length) { 96. } else { 56. })).child(self.block(3, What::Card(id, Part::Length), &length_name(c.seconds), "Length", window, cx));
        let head = h().w_full().gap(px(16.)).child(div().flex_none().text_color(t.dim).child(number.to_string())).child(title).child(long);
        let place = if c.chapter.is_empty() { "Planned. It is not in the film yet.".to_string() } else { format!("{}. Planned, not in the film yet.", c.chapter) };
        let info = v().flex_none().w_full().pt(px(8.)).child(head).child(div().w_full().truncate().text_color(t.faint).child(place));
        let acts = h()
            .flex_none()
            .w_full()
            .gap(px(8.))
            .pt(px(12.))
            .pb(s.margin)
            .child(button("card-new", "New scene card").command("card.new"))
            .child(div().flex_1())
            .child(icon_button("card-earlier", "arrow-left").command("card.earlier"))
            .child(icon_button("card-later", "arrow-right").command("card.later"))
            .child(icon_button("card-remove", "trash").command("card.remove"));
        let lay = h().flex_none().w_full().pt(px(12.)).child(button("card-lay", "Lay it into the film").primary().command("card.lay").tip("After the scene before it. A picture that is missing gets an empty card."));
        vec![info.into_any_element(), self.card(c, window, cx), lay.into_any_element(), acts.into_any_element()]
    }

    /// The row that leads to the treatment.
    pub fn treatment_line(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let a = crate::state::app(cx).read(cx);
        let words = papers::of(&a.project).map(|p| if p.treatment.says.is_empty() { p.treatment.request.clone() } else { p.treatment.says.clone() });
        let says = words.filter(|w| !w.is_empty()).map_or("Nothing written yet".to_string(), |w| w.lines().next().unwrap_or_default().to_string());
        h().flex_none()
            .w_full()
            .gap(px(12.))
            .pt(px(8.))
            .child(button("film-treatment", "Treatment").command("film.treatment").key("T"))
            .child(div().flex_1().min_w_0().truncate().text_color(t.dim).child(says))
            .into_any_element()
    }

    pub fn add_card(scene: vv_core::Id) -> impl IntoElement {
        h().ml(px(-12.)).child(button("scene-card-add", "Add a scene card").ghost().on_click(move |_, _, cx| papers::add_for(scene, cx)))
    }
}

/// Enter on a planned scene opens the first field that is still to be written.
pub fn write(window: &mut Window, cx: &mut gpui::App) {
    let Some(id) = papers::picked(cx) else { return };
    acts::rename(What::Card(id, Part::Purpose), None, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_says_whether_it_has_a_picture() {
        let empty = ShotCard::default();
        assert_eq!(picture(&empty), "No picture yet");
        assert_eq!(picture(&ShotCard { body: Some(Body::Picture { media: None, crop: None }), ..empty.clone() }), "No picture yet");
        assert_eq!(picture(&ShotCard { body: Some(Body::Statement), ..empty.clone() }), "Drawn");
        assert_eq!(picture(&ShotCard { from: Some(Default::default()), clip: Some(4), ..empty }), "In the film");
    }
}
