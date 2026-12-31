use std::any::{Any, TypeId};
use std::sync::Arc;

use super::{App, Cx, Event, Route, Screen};
use crate::ui::{Act, Inside, Later, Node, Said, Stack};

pub struct Pane {
    pub route: Option<Route>,
    pub server: Option<String>,
    pub screen: Box<dyn Screen>,
}

impl Pane {
    pub fn new(route: Route) -> Self {
        Self { screen: route.build(), server: route.server(), route: Some(route) }
    }

    fn at(route: Route, server: Option<String>) -> Self {
        Self { server, ..Self::new(route) }
    }

    pub fn of(screen: impl Screen) -> Self {
        Self { route: None, server: None, screen: Box::new(screen) }
    }
}

impl Pane {
    fn with<R>(&mut self, cx: &mut Cx, f: impl FnOnce(&mut dyn Screen, &mut Cx) -> R) -> R {
        let at = cx.at;
        let (screen, server) = (&mut *self.screen, &mut self.server);
        cx.app.on_server(server.clone(), |app| {
            let out = f(screen, &mut Cx { app, at });
            *server = app.on.clone();
            out
        })
    }
}

pub struct Panes {
    pub panes: Vec<Pane>,
    pub widths: fn(&App) -> Vec<f32>,
    pub place: fn(&App, &Route) -> Vec<(usize, Route)>,
    pub frame: fn(&mut Cx, Vec<Node>) -> Node,
}

impl Panes {
    fn show(&mut self, cx: &mut Cx, route: Route, server: Option<String>) {
        let spots = (self.place)(cx, &route);
        if spots.is_empty() {
            return cx.app.on_server(server, |app| app.open(route));
        }
        for (i, to) in spots {
            let Some(pane) = self.panes.get_mut(i) else { continue };
            if pane.route.as_ref() == Some(&to) && pane.server == server {
                continue;
            }
            pane.with(cx, |s, cx| s.close(cx));
            *pane = Pane::at(to, server.clone());
            pane.with(cx, |s, cx| s.open(cx));
        }
        cx.dirty();
    }
}

impl Screen for Panes {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let widths = (self.widths)(cx);
        let mut kids = Vec::with_capacity(self.panes.len());
        for (i, pane) in self.panes.iter_mut().enumerate() {
            let w = widths.get(i).copied().unwrap_or(cx.room.w);
            if w <= 0. {
                kids.push(Node::from(""));
                continue;
            }
            let (was_w, was_pane) = (cx.room.w, cx.pane);
            (cx.room.w, cx.pane) = (w, true);
            let node = pane.with(cx, |s, cx| s.view(cx));
            (cx.room.w, cx.pane) = (was_w, was_pane);
            kids.push(wire(node, i));
        }
        (self.frame)(cx, kids)
    }

    fn open(&mut self, cx: &mut Cx) {
        self.panes.iter_mut().for_each(|p| p.with(cx, |s, cx| s.open(cx)));
    }

    fn close(&mut self, cx: &mut Cx) {
        self.panes.iter_mut().for_each(|p| p.with(cx, |s, cx| s.close(cx)));
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        self.panes.iter_mut().for_each(|p| p.with(cx, |s, cx| s.event(cx, event)));
    }

    fn part(&mut self, ty: TypeId) -> Option<&mut dyn Screen> {
        self.panes.iter_mut().map(|p| &mut *p.screen).find(|s| (&**s as &dyn Any).type_id() == ty)
    }
}

pub fn wire(mut node: Node, i: usize) -> Node {
    node.on = node.on.into_iter().map(|(on, a)| (on, through(a, i))).collect();
    node.inside = match node.inside {
        Inside::Later(l) => Inside::Later(late(l, i)),
        Inside::Stack(s) => Inside::Stack(Stack { gap: s.gap, rows: Arc::new(s.rows.iter().map(|(k, l)| (*k, late(l.clone(), i))).collect()) }),
        other => other,
    };
    node.kids = node.kids.into_iter().map(|k| wire(k, i)).collect();
    node
}

fn late(l: Later, i: usize) -> Later {
    let make = l.make;
    Later { rev: l.rev, make: Arc::new(move || wire(make(), i)) }
}

fn through(a: Act, i: usize) -> Act {
    Arc::new(move |any: &mut dyn Any, cx: &mut Cx, said: &Said| {
        let Some(p) = any.downcast_mut::<Panes>() else { return };
        let Some(pane) = p.panes.get_mut(i) else { return };
        let was = cx.app.catch.replace(Vec::new());
        pane.with(cx, |s, cx| {
            let any: &mut dyn Any = s;
            a(any, cx, said);
        });
        let got = std::mem::replace(&mut cx.app.catch, was).unwrap_or_default();
        for (route, server) in got {
            p.show(cx, route, server);
        }
    })
}

pub fn pick<S: Screen>(s: &mut dyn Screen) -> Option<&mut S> {
    if (&*s as &dyn Any).is::<S>() {
        return (s as &mut dyn Any).downcast_mut::<S>();
    }
    s.part(TypeId::of::<S>()).and_then(|p| (p as &mut dyn Any).downcast_mut::<S>())
}
