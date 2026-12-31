use std::io::Read;

use super::{lined, long, nav};
use crate::app::{Cx, How, Screen};
use crate::kit;
use crate::ui::{Node, col, div, one, scroll, text};

static PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/licences.z"));

const RULE: &str = "\n========================================================================\n";

fn parts() -> Vec<(String, String)> {
    let mut all = String::new();
    if flate2::read::ZlibDecoder::new(PACK).read_to_string(&mut all).is_err() {
        return Vec::new();
    }
    let mut pieces = all.split(RULE).skip(1).map(str::trim);
    let mut out = Vec::new();
    while let (Some(name), Some(words)) = (pieces.next(), pieces.next()) {
        out.push((name.to_string(), words.to_string()));
    }
    out
}

fn flow(words: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in words.split("\n\n") {
        let (mut so_far, mut last) = (String::new(), 0);
        for line in part.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let item = line.starts_with(['*', '-', '(', '"']) || line.split_once(['.', ')']).is_some_and(|(n, _)| n.len() < 3 && !n.is_empty());
            if !so_far.is_empty() {
                so_far.push(if last > 48 && !item { ' ' } else { '\n' });
            }
            so_far.push_str(line);
            last = line.len();
        }
        if !so_far.is_empty() {
            out.push(so_far);
        }
    }
    out
}

#[derive(Default)]
pub struct Licences {
    parts: Vec<(String, String)>,
}

struct One {
    name: String,
    words: Vec<String>,
}

impl Screen for Licences {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        if self.parts.is_empty() {
            self.parts = parts();
        }
        let head = text("Vouy is open source under the GNU Affero General Public Licence. It is built with the work of others, listed here. Brand marks belong to their owners.");
        let rows = self
            .parts
            .iter()
            .enumerate()
            .map(|(i, (name, _))| {
                let name = name.clone();
                one(i, 0, move || {
                    let row = nav(&t, &name, "").tap(move |s: &mut Licences, cx| {
                        let (name, words) = s.parts[i].clone();
                        cx.present(One { name, words: flow(&words) }, How::Sheet);
                    });
                    lined(&t, i == 0, row)
                })
            })
            .collect();
        let body = col().child(div().px(18.).pb(14.).child(head.font(16., 23.).color(t.muted))).child(long(&t, rows));
        kit::sheet(cx, "Open source licences", None, [scroll().h((cx.room.h * 0.72).max(240.)).child(body)])
    }
}

impl Screen for One {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let body = col().gap(12.).px(18.).kids(self.words.iter().map(|w| text(w.clone()).font(14., 20.).color(t.soft).can_pick()));
        kit::sheet(cx, &self.name, None, [scroll().h((cx.room.h * 0.72).max(240.)).child(body)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_licence_that_ships_is_in_the_app() {
        let all = parts();
        let has = |name: &str| all.iter().any(|(n, w)| n.contains(name) && w.len() > 200);
        for name in ["Vouy", "Geist", "Tabler", "Hugeicons", "Lobe Icons", "Simple Icons", "Material Icon Theme", "Mozilla Public License", "tokio 1", "ring 0", "serde 1"] {
            assert!(has(name), "{name}");
        }
        assert!(all.len() > 90 && all.iter().all(|(n, _)| !n.contains("====") && n.lines().count() < 12), "{}", all.len());
        assert_eq!(flow("one line that is long enough to be wrapped by hand\nand goes on\n\nMIT\nCopyright me"), ["one line that is long enough to be wrapped by hand and goes on", "MIT\nCopyright me"]);
        assert!(PACK.len() < 80_000, "{}", PACK.len());
    }
}
