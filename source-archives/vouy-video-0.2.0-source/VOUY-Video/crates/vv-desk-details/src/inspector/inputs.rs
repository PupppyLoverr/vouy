//! Text fields that belong to a value of the project. They take over what changes elsewhere, and what is typed becomes one
//! undo step.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Context, Entity, Focusable, Subscription, Window, prelude::*};

use crate::ui::{InputEvent, Phase, TextInput};

/// Typing counts as over after this pause.
const PAUSE: Duration = Duration::from_millis(900);

#[derive(Default)]
struct State {
    /// The text as the project has it, or as it was typed last.
    text: String,
    /// Typed, but not yet finished.
    open: bool,
    turn: u64,
}

struct Entry {
    view: Entity<TextInput>,
    state: Rc<RefCell<State>>,
    used: bool,
    _subs: [Subscription; 2],
}

#[derive(Default)]
pub struct Inputs(HashMap<String, Entry>);

/// How a field looks and behaves.
#[derive(Clone, Copy, Default)]
pub struct Kind {
    pub placeholder: &'static str,
    /// More than one makes a field with several lines.
    pub rows: usize,
    pub mono: bool,
    /// Reports every letter as a `Live` change. Otherwise only the finished text counts.
    pub live: bool,
}

impl Inputs {
    pub fn begin(&mut self) {
        self.0.values_mut().for_each(|e| e.used = false);
    }

    /// Forgets the fields that were not shown.
    pub fn end(&mut self) {
        self.0.retain(|_, e| e.used);
    }

    /// The field with this key, showing `text`. `key` must name the thing it belongs to, since `on` is kept from the first
    /// call.
    pub fn get<T: 'static>(
        &mut self,
        key: String,
        text: &str,
        kind: Kind,
        on: impl Fn(&str, Phase, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Entity<TextInput> {
        if let Some(e) = self.0.get_mut(&key) {
            e.used = true;
            let fresh = {
                let mut s = e.state.borrow_mut();
                let fresh = !s.open && s.text != text;
                if fresh {
                    s.text = text.into();
                }
                fresh
            };
            let view = e.view.clone();
            if fresh {
                view.update(cx, |i, cx| i.set_text(text.to_string(), cx));
            }
            return view;
        }
        let state = Rc::new(RefCell::new(State { text: text.into(), ..Default::default() }));
        let view = cx.new(|cx| {
            let i = TextInput::new(kind.placeholder, cx).with_text(text.to_string());
            let i = if kind.rows > 1 { i.multiline().rows(kind.rows) } else { i };
            if kind.mono { i.mono() } else { i }
        });
        let on: Rc<dyn Fn(&str, Phase, &mut Window, &mut App)> = Rc::new(on);
        let finish = {
            let (state, on) = (state.clone(), on.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let text = {
                    let mut s = state.borrow_mut();
                    if !std::mem::take(&mut s.open) {
                        return;
                    }
                    s.turn += 1;
                    s.text.clone()
                };
                on(&text, Phase::Done, window, cx);
            })
        };
        let typed = window.subscribe(&view, cx, {
            let (state, finish, before) = (state.clone(), finish.clone(), RefCell::new(text.to_string()));
            move |input, e: &InputEvent, window, cx| match e {
                InputEvent::Changed => {
                    let text = input.read(cx).text().to_string();
                    let turn = {
                        let mut s = state.borrow_mut();
                        if s.text == text {
                            return;
                        }
                        if !s.open {
                            before.replace(s.text.clone());
                        }
                        (s.text, s.open, s.turn) = (text.clone(), true, s.turn + 1);
                        s.turn
                    };
                    if !kind.live {
                        return;
                    }
                    on(&text, Phase::Live, window, cx);
                    let (state, finish) = (state.clone(), finish.clone());
                    window
                        .spawn(cx, async move |cx| {
                            cx.background_executor().timer(PAUSE).await;
                            if state.borrow().turn == turn {
                                cx.update(|window, cx| finish(window, cx)).ok();
                            }
                        })
                        .detach();
                }
                InputEvent::Submit(_) => finish(window, cx),
                InputEvent::Cancel => {
                    let was = state.borrow().open.then(|| before.borrow().clone());
                    if let Some(was) = was {
                        (state.borrow_mut().open, state.borrow_mut().text) = (false, was.clone());
                        input.update(cx, |i, cx| i.set_text(was.clone(), cx));
                        on(&was, Phase::Cancel, window, cx);
                    }
                }
            }
        });
        let left = window.on_focus_out(&view.focus_handle(cx), cx, move |_, window, cx| finish(window, cx));
        self.0.insert(key, Entry { view: view.clone(), state, used: true, _subs: [typed, left] });
        view
    }
}
