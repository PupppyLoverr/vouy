//! Settings, Control (6.12): what an AI gets, how often it asks, and what it may do outside the film. The last one is the
//! permission of the engine itself.

use std::collections::BTreeMap;

use gpui::{AnyElement, App, AppContext, Context, Entity, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_connect::ai::Entry;
use vv_connect::permissions::{Approvals, Rule, Scope};
use vv_core::control::{Asks, Defaults, Gets};

use super::own::{Links, SUGGESTED, links, stays};
use super::{set_defaults, set_policy, set_rules};
use crate::agents;
use crate::ai_state;
use crate::assistant::who_name;
use crate::commands::{complain, run};
use crate::file_dialog::Want;
use crate::files;
use crate::kit::{chapter, column, line, says};
use crate::theme::{BW, Sizes, Theme};
use crate::ui::{Item, Place, Scroller, button, choice, h, heading, icon_button, item, nth, number, open_menu, scroll_area, segmented, v};

/// The columns of the table, in their order.
const RULES: [(Rule, &str); 3] = [(Rule::Allow, "Allowed"), (Rule::Ask, "Ask me"), (Rule::Deny, "Never")];
/// In the order of `ai_state::Gets` and `ai_state::Asks`, which have the words.
const GETS: [Gets; 4] = [Gets::Film, Gets::Scene, Gets::Tracks, Gets::Range];
const ASKS: [Asks; 3] = [Asks::EveryStage, Asks::StartAndEnd, Asks::Never];
/// The width of one column.
const CELL: f32 = 76.;

/// The rows of the table. Who may change the film is no matter of a table: the person gives a part of it (7.2).
const ROWS: [Scope; 7] = [Scope::Read, Scope::Outside, Scope::Files, Scope::Destroy, Scope::Network, Scope::Spend, Scope::Run];

/// What a rule is about, with what it covers where the name does not say it.
fn scope_text(s: Scope) -> (&'static str, &'static str) {
    match s {
        Scope::Read => ("Read files of the film", ""),
        Scope::Edit => ("Change the film", "Only the part that you give it"),
        Scope::Outside => ("Read other files", "Outside the folders below"),
        Scope::Files => ("Write files", ""),
        Scope::Destroy => ("Delete or overwrite files", ""),
        Scope::Network => ("Use the network", "Also to send data to other services"),
        Scope::Spend => ("Spend money or credits", ""),
        Scope::Run => ("Start other programs", ""),
    }
}

/// The rules of one agent as a sentence.
fn sentence(rules: &BTreeMap<Scope, Rule>) -> String {
    let part = |r: Rule, word: &str| {
        let list: Vec<&str> = rules.iter().filter(|x| *x.1 == r).map(|x| x.0.label()).collect();
        (!list.is_empty()).then(|| format!("{word} {}", list.join(", ")))
    };
    let parts: Vec<String> = [part(Rule::Allow, "May"), part(Rule::Ask, "Asks before it may"), part(Rule::Deny, "May never")].into_iter().flatten().collect();
    format!("{}.", parts.join(". "))
}

/// Answers with "always" that an agent got since the app was started: where the rule that holds is not a saved one.
fn answered(who: &str, a: &Approvals) -> BTreeMap<Scope, Rule> {
    let (own, policy) = (a.agent_rules().remove(who).unwrap_or_default(), a.policy());
    let saved = |s: Scope| own.get(&s).copied().unwrap_or_else(|| policy.rule(s));
    Scope::ALL.iter().map(|s| (*s, a.rule(who, *s))).filter(|(s, r)| *r != saved(*s)).collect()
}

/// The name of a group of rows, with what adds one.
fn titled(name: &'static str, add: impl IntoElement, cx: &App) -> gpui::Div {
    h().w_full().pt(px(24.)).pb(px(4.)).child(div().flex_1().child(heading(name, cx))).child(div().flex_none().child(add.into_any_element()))
}

/// A menu to set the rules of one agent.
fn agent_menu(who: String, cx: &App) -> Vec<Item> {
    let now = agents::app(cx).approvals.agent_rules().remove(&who).unwrap_or_default();
    let rows = Scope::ALL.iter().map(|s| {
        let on = now.get(s).copied();
        let line = |label: &'static str, rule: Option<Rule>| {
            let (who, s, now) = (who.clone(), *s, now.clone());
            item(label, move |_, cx| {
                let mut rules = now.clone();
                match rule {
                    Some(r) => _ = rules.insert(s, r),
                    None => _ = rules.remove(&s),
                }
                set_rules(&who, rules, cx);
                cx.refresh_windows();
            })
            .checked(on == rule)
            .into()
        };
        let mut items = vec![line("As for every agent", None), Item::Line];
        items.extend(RULES.iter().map(|r| line(r.1, Some(r.0))));
        crate::ui::submenu(scope_text(*s).0, None, items)
    });
    rows.collect()
}

pub struct Control {
    links: Entity<Links>,
    scroll: Scroller,
}

impl Control {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        crate::assistant::start(window, cx);
        let (links, desk) = (links(cx), crate::assistant::desk::desk(cx));
        cx.new(|cx| {
            cx.observe(&links, |_, _, cx| cx.notify()).detach();
            cx.observe(&desk, |_, _, cx| cx.notify()).detach();
            Self { links, scroll: Scroller::new() }
        })
    }

    fn table(&self, cx: &App) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let policy = agents::app(cx).approvals.policy();
        // An older setting can still keep every agent from the film. It has to be seen to be changed.
        let film = (policy.rule(Scope::Edit) != Rule::Allow).then_some(Scope::Edit);
        let names = h().flex_none().children(RULES.iter().map(|r| s.label.on(div()).w(px(CELL)).text_center().text_color(t.dim).child(r.1)));
        let rows = film.into_iter().chain(ROWS).enumerate().map(|(i, scope)| {
            let (name, about) = scope_text(scope);
            let about = if scope == Scope::Outside && policy.folders.is_empty() { "Outside the folder of the film" } else { about };
            let on = RULES.iter().position(|r| r.0 == policy.rule(scope)).unwrap_or(1);
            let policy = policy.clone();
            let cells = segmented(nth("rule", i as u64), RULES.iter().map(|r| choice(SharedString::from(format!("{name}: {}", r.1)))).collect(), on, move |i, _, cx| {
                let mut p = policy.clone();
                p.rules.insert(scope, RULES[i].0);
                set_policy(p, cx);
                cx.refresh_windows();
            });
            div().border_t(BW).border_color(t.line).child(line(name, about, cells.cells(px(CELL)), cx))
        });
        v().child(h().h(s.h_row).child(div().flex_1()).child(names)).children(rows).into_any_element()
    }

    /// What one job of the built-in AI may use. An agent from outside is paid for in its own program.
    fn budget(&self, cx: &App) -> AnyElement {
        let Some(e) = self.links.read(cx).answers().cloned() else {
            let connect = button("budget-connect", "Connect a model").on_click(|_, window, cx| run("connections.model", window, cx));
            return v().child(line("Budget", "For one job of the built-in AI, once there is one", connect, cx)).into_any_element();
        };
        let keep = |set: fn(&mut Entry, f64)| {
            let links = self.links.clone();
            let name = e.connection.name.clone();
            move |x: f64, _: &mut Window, cx: &mut App| {
                let Some(mut e) = links.read(cx).entry(&name).cloned() else { return };
                set(&mut e, x);
                if let Err(why) = links.read(cx).book().clone().save(e) {
                    complain(why.to_string(), cx);
                }
                links.update(cx, |l, cx| l.reload(cx));
            }
        };
        let field = |id: &'static str, value: f64, step: f64, decimals: usize, unit: SharedString, set: fn(&mut Entry, f64)| {
            let keep = keep(set);
            div().mr(px(-6.)).child(number(id, value).range(0., 1e10).step(step).decimals(decimals).unit(unit).width(px(140.)).on_change(move |x, _, w, cx| keep(x, w, cx)))
        };
        let tokens = e.budget.tokens.unwrap_or(0) as f64;
        let money = e.connection.prices.known() || e.budget.money.is_some();
        let currency = SharedString::from(e.connection.prices.currency().to_owned());
        let none = !e.budget.is_set() && !stays(&e.connection);
        let name = ai_state::built_in(cx);
        v().child(line(
            "Budget",
            format!("One job of {name}. It then stops and asks you"),
            field("budget-tokens", tokens, SUGGESTED as f64 / 4., 0, "tokens".into(), |e, x| e.budget.tokens = (x >= 1.).then_some(x as u64)),
            cx,
        ))
        .when(money, |d| {
            let at = e.budget.money.unwrap_or(0.);
            d.child(line("", "Whichever comes first", field("budget-money", at, 0.5, 2, currency, |e, x| e.budget.money = (x > 0.).then_some(x)), cx))
        })
        .child(line("Requests in one job", "", field("budget-steps", f64::from(e.steps()), 10., 0, "requests".into(), |e, x| e.steps = Some(x.max(1.) as u32)), cx))
        .child(line("Time for one job", "", field("budget-minutes", f64::from(e.minutes()), 5., 0, "minutes".into(), |e, x| e.minutes = Some(x.max(1.) as u32)), cx))
        .when(none, |d| d.child(says("Without a budget nothing is sent.", cx)))
        .when(e.budget.is_set(), |d| d.child(says("Zero sets no limit of that kind.", cx)))
        .into_any_element()
    }

    fn people(&self, cx: &App) -> AnyElement {
        let tools = agents::app(cx);
        let saved = tools.approvals.agent_rules();
        let mut known: Vec<String> = tools.session.control_view().known.into_iter().map(|a| a.name).collect();
        known.extend(tools.identities.list().into_iter().map(|c| c.name));
        known.push(vv_tools::assistant::WHO.into());
        known.extend(saved.keys().cloned());
        known.sort();
        known.dedup();
        let rows: Vec<_> =
            known.iter().map(|w| (w.clone(), saved.get(w).cloned().unwrap_or_default(), answered(w, &tools.approvals))).filter(|r| !r.1.is_empty() || !r.2.is_empty()).collect();
        known.retain(|w| !rows.iter().any(|r| r.0 == *w));
        let none = rows.is_empty();
        let rows = rows.into_iter().enumerate().map(|(i, (who, own, answers))| {
            let (away, edit, keep) = (who.clone(), who.clone(), who.clone());
            let mut both = own.clone();
            both.extend(answers.clone());
            let controls = h()
                .gap(px(8.))
                .when(!answers.is_empty(), |d| {
                    d.child(button(nth("keep", i as u64), "Keep").ghost().tip("These hold after the app was closed, too").on_click(move |_, _, cx| {
                        set_rules(&keep, both.clone(), cx);
                        cx.refresh_windows();
                    }))
                })
                .child(button(nth("edit", i as u64), "Change").on_open(move |at, window, cx| _ = open_menu(Place::BelowEnd(at), agent_menu(edit.clone(), cx), window, cx)))
                .child(icon_button(nth("away", i as u64), "x").tip("Remove its rules, so that those above hold").on_click(move |_, _, cx| {
                    set_rules(&away, BTreeMap::new(), cx);
                    cx.refresh_windows();
                }));
            v().pb(px(4.))
                .child(line(who_name(&who), "", controls, cx))
                .when(!own.is_empty(), |d| d.child(says(sentence(&own), cx)))
                .when(!answers.is_empty(), |d| d.child(says(format!("Until the app closes: {}", sentence(&answers).to_lowercase()), cx)))
        });
        let rows: Vec<_> = rows.collect();
        let add = button("add-agent", "Add").icon("plus").on_open(move |at, window, cx| {
            let items = known.iter().map(|w| crate::ui::submenu(who_name(w), None, agent_menu(w.clone(), cx))).collect();
            open_menu(Place::BelowEnd(at), items, window, cx);
        });
        v().child(titled("Rules for one agent", add, cx))
            .when(none, |d| d.child(says("No agent has rules of its own.", cx)))
            .children(rows)
            .into_any_element()
    }

    fn folders(&self, cx: &App) -> AnyElement {
        let policy = agents::app(cx).approvals.policy();
        let rows = policy.folders.iter().enumerate().map(|(i, f)| {
            let policy = policy.clone();
            let away = icon_button(nth("folder", i as u64), "x").tip("An AI may no longer use this folder").on_click(move |_, _, cx| {
                let mut p = policy.clone();
                p.folders.remove(i);
                set_policy(p, cx);
                cx.refresh_windows();
            });
            line(f.display().to_string(), "", away, cx)
        });
        let add = button("add-folder", "Add a folder").icon("plus").on_click(|_, window, cx| {
            files::pick(Want::folder("A folder an AI may use"), window, cx, |paths, _, cx| {
                let mut p = agents::app(cx).approvals.policy();
                for f in paths {
                    if !p.folders.contains(&f) {
                        p.folders.push(f);
                    }
                }
                set_policy(p, cx);
                cx.refresh_windows();
            })
        });
        v().child(titled("Folders an AI may use", add, cx))
            .child(says(if policy.folders.is_empty() { "None yet, so an AI may read the folder of the open film and no other." } else { "An AI may read these folders and write into them without asking. The folder of the film counts only when it is one of them." }, cx))
            .children(rows)
            .into_any_element()
    }
}

impl Render for Control {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = agents::app(cx).session.control_defaults();
        let s = *Sizes::get(cx);
        let gets = GETS.iter().position(|g| *g == now.gets).unwrap_or(0);
        let asks = ASKS.iter().position(|a| *a == now.asks).unwrap_or(0);
        let wide = |el: AnyElement| div().w(px(480.)).child(el);
        let gets = segmented("gets", ai_state::Gets::ALL.iter().map(|g| choice(g.words())).collect(), gets, move |i, _, cx| {
            let d = Defaults { gets: GETS[i], ..agents::app(cx).session.control_defaults() };
            set_defaults(d, cx);
        });
        let asks = segmented("asks", ai_state::Asks::ALL.iter().map(|a| choice(a.words())).collect(), asks, move |i, _, cx| {
            let d = Defaults { asks: ASKS[i], ..agents::app(cx).session.control_defaults() };
            set_defaults(d, cx);
        });
        let page = column()
            .child(chapter("Control", true, cx))
            .child(line("It gets", "", wide(gets.wide().into_any_element()), cx).py(px(2.)))
            .child(line("It asks", "", wide(asks.wide().into_any_element()), cx).py(px(2.)))
            .child(says("New requests and hand-overs start with these. In a long film, a request takes the scene at the playhead.", cx).pt(px(4.)))
            .child(chapter("Outside the film", false, cx))
            .child(says("These always win over the two settings above.", cx).pb(px(8.)))
            .child(self.table(cx))
            .child(div().pt(px(12.)).child(self.budget(cx)))
            .child(self.people(cx))
            .child(self.folders(cx))
            .child(div().h(s.h_row));
        div().size_full().child(scroll_area("control").track(&self.scroll).child(page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_said_in_a_sentence() {
        let r = BTreeMap::from([(Scope::Files, Rule::Allow), (Scope::Network, Rule::Allow), (Scope::Spend, Rule::Deny)]);
        assert_eq!(sentence(&r), "May write files, send data to other services. May never spend money or credits.");
    }

    #[test]
    fn answers_of_this_session_are_told_from_saved_rules() {
        let a = Approvals::default();
        a.set_agent_rules("Codex", BTreeMap::from([(Scope::Files, Rule::Deny)]));
        assert!(answered("Codex", &a).is_empty() && answered("Other", &a).is_empty());
        a.set_interactive(true);
        std::thread::scope(|s| {
            s.spawn(|| a.check("Codex", Scope::Run, "Start it", "", None, &|| false));
            while a.waiting().is_empty() {
                std::thread::yield_now();
            }
            a.answer(a.waiting()[0].id, true, true);
        });
        assert_eq!(answered("Codex", &a), BTreeMap::from([(Scope::Run, Rule::Allow)]));
        a.set_agent_rules("Codex", BTreeMap::new());
        assert!(answered("Codex", &a).is_empty());
    }

    #[test]
    fn every_permission_of_the_engine_can_be_seen() {
        for s in Scope::ALL {
            assert!(ROWS.contains(&s) || s == Scope::Edit, "{s:?} has no row");
            let (name, about) = scope_text(s);
            assert!(!name.is_empty() && !name.ends_with('.') && !about.ends_with('.'));
        }
    }
}
