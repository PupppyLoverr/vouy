use serde::Deserialize;
use serde_json::json;

use super::look::{self, Name};
use crate::app::{Cx, How, Route, Screen};
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, col, div, one, rich, row, span, stack, text};

#[derive(Clone, Debug, Default, Deserialize, Hash)]
#[serde(default)]
pub struct Item {
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub count: u32,
    pub changed: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Listing {
    pub path: String,
    pub project: String,
    pub root: String,
    pub crumbs: Vec<String>,
    pub git: bool,
    pub items: Vec<Item>,
    pub cut: bool,
}

pub struct Files {
    pub root: String,
    pub sub: String,
}

impl Files {
    fn full(&self) -> String {
        look::join(&self.root, &self.sub)
    }

    fn row(t: &crate::app::Theme, root: &str, sub: &str, it: &Item, last: bool) -> Node {
        let dir = it.kind == "dir";
        let right = if it.changed {
            text("Changed").color(t.good)
        } else if dir {
            text(it.count.to_string())
        } else {
            text(look::size_words(it.size))
        };
        let inside = row()
            .min_h(54.)
            .px(24.)
            .child(look::file_icon(&it.name, dir))
            .child(div().w(16.).shrink0())
            .child(text(it.name.clone()).font(17., 24.).one_line().flex1())
            .child(row().ml(12.).shrink0().text_size(15.).color(t.muted).child(right.mr(4.)).child(kit::chev(t)));
        let rel = look::join(sub, &it.name);
        let to = if dir { Route::Files(root.into(), rel.clone()) } else { Route::File(root.into(), rel.clone()) };
        let (root, name) = (root.to_string(), it.name.clone());
        div().child(inside).when(!last, |n| n.child(kit::hair(t, 64., 24.))).go(to).swipe("Rename", "edit", t.info, move |_: &mut Self, cx| {
            let (root, rel) = (root.clone(), rel.clone());
            Name::ask(cx, "Rename", "New name", &name, "Rename", move |cx, new| {
                let path = look::join(&root, &rel);
                cx.under::<Self>(move |_, cx| {
                    cx.post::<Self>("files.rename", json!({"path": path, "name": new}), |_, cx, got| {
                        if let Err(why) = got {
                            cx.sorry(why);
                        }
                    });
                });
            });
        })
    }
}

impl Screen for Files {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Listing>("files.list", json!({"path": self.full()}));
        let title = got.data.as_ref().map(|d| d.project.clone()).filter(|p| !p.is_empty()).unwrap_or_else(|| look::base(&self.root).into());
        let mut kids = Vec::new();
        let crumbs: Vec<String> = if self.sub.is_empty() { vec![] } else { self.sub.split('/').filter(|c| !c.is_empty()).map(String::from).collect() };
        if !crumbs.is_empty() {
            let mut spans = Vec::new();
            for (i, c) in crumbs.iter().enumerate() {
                if i > 0 {
                    spans.push(span(" / "));
                }
                spans.push(span(c.clone()));
            }
            let up = crumbs[..crumbs.len() - 1].join("/");
            let root = self.root.clone();
            kids.push(
                rich(spans).text_size(16.).color(t.muted).one_line().pad(8., 24., 10., 24.).does(move |cx| cx.swap(Route::Files(root.clone(), up.clone()))),
            );
        } else {
            kids.push(div().h(18.));
        }
        match &got.data {
            Some(d) if d.items.is_empty() => kids.push(kit::empty(&t, Mood::Idle, "Empty folder", "Nothing in here yet.")),
            Some(d) => {
                let n = d.items.len();
                let (root, sub) = (self.root.clone(), self.sub.clone());
                let rows = d.items.iter().enumerate().map(|(i, it)| {
                    let (it, root, sub) = (it.clone(), root.clone(), sub.clone());
                    let rev = crate::ui::hash((&it, i + 1 == n, t.dark));
                    one(it.name.clone(), rev, move || Self::row(&t, &root, &sub, &it, i + 1 == n))
                });
                kids.push(stack(0., rows.collect::<Vec<_>>()));
                if d.cut {
                    kids.push(kit::note(&t, "Only the first 500 are shown. Search to find the rest."));
                }
            }
            None => match &got.error {
                Some(why) => kids.push(kit::failed(&t, why).does(|cx| cx.forget("files"))),
                None => kids.push(kit::loading(&t)),
            },
        }
        let list = kit::list(cx, &title, 200., [col().kids(kids)]);
        let tools = kit::clus(
            &t,
            [
                kit::part("folder-plus", "New folder").tap(|s: &mut Self, cx| {
                    let path = s.full();
                    Name::ask(cx, "New folder", "Folder name", "", "Make it", move |cx, name| {
                        let path = path.clone();
                        cx.under::<Self>(move |_, cx| {
                            cx.post::<Self>("files.mkdir", json!({"path": path, "name": name}), |_, cx, got| {
                                if let Err(why) = got {
                                    cx.sorry(why);
                                }
                            });
                        });
                    });
                }),
                kit::part("more", "More").tap(|s: &mut Self, cx| cx.present(Extra { root: s.root.clone(), path: s.full() }, How::Sheet)),
            ],
        );
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(tools)), kit::dock_search(cx, Tab::More, "Search files")])
    }
}

struct Extra {
    root: String,
    path: String,
}

impl Screen for Extra {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let copy = self.path.clone();
        let p = self.path.clone();
        kit::sheet(
            cx,
            "",
            None,
            [
                kit::menu_row(&t, "diff", "Changes", false).tap(|s: &mut Self, cx| cx.swap(Route::Changes(s.root.clone()))),
                kit::menu_row(&t, "search", "Search files", false).does(|cx| cx.swap(Route::Search)),
                kit::menu_row(&t, "plus", "Start a task here", false).does(move |cx| {
                    cx.back();
                    look::start(cx, &p, "", vec![]);
                }),
                kit::menu_row(&t, "copy", "Copy path", false).does(move |cx| {
                    cx.back();
                    cx.copy(copy.clone());
                }),
            ],
        )
    }
}
