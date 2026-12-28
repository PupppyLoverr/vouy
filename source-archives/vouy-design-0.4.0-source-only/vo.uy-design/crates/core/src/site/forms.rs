//! Forms: frames that send what people fill in, and the layers that are their fields.

use vds_doc::{Document, Node, NodeId, NodeKind, SiteField, SiteFieldKind, SiteForm};

use super::edit::{contact, layer, link_of, props_of, put, short};
use super::html::{El, Kid, escape};
use super::plan::Problem;
use super::{MAX_TITLE, clean_slug};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::prototype::{screen_of, web_address};

pub const MAX_OPTIONS: usize = 100;
const MAX_FIELDS: usize = 100;

/// Where a form may send to: `https` or a mail address.
pub fn send_to(to: &str) -> EditResult<String> {
    let to = to.trim();
    if to.is_empty() {
        return Ok(String::new());
    }
    let web = web_address(to).filter(|u| origin(u).is_some());
    let mail = contact(to).filter(|c| c.starts_with("mailto:"));
    web.map(String::from).or(mail).ok_or_else(|| EditError::invalid("A form sends to an address that begins with https:// or mailto:."))
}

/// What a page has to allow so that a form on it can send. The words go into a policy, so only plain hosts pass.
pub(super) fn origin(to: &str) -> Option<String> {
    if to.starts_with("mailto:") {
        return Some("mailto:".into());
    }
    let (scheme, rest) = to.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let (name, port) = host.split_once(':').unwrap_or((host, "443"));
    let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) && port.parse::<u16>().is_ok();
    (scheme.eq_ignore_ascii_case("https") && plain).then(|| format!("https://{}", host.to_ascii_lowercase()))
}

/// The text next to a field that names it: in front of it, or behind it for a checkbox.
pub(super) fn label_layer(doc: &Document, id: NodeId) -> Option<NodeId> {
    let p = props_of(doc, id);
    let f = p.field.as_ref()?;
    let to = beside(doc, id, f.kind)?;
    let words = &doc.get(to)?.kind.any_text()?.content;
    let plain = |s: &str| s.trim().trim_end_matches([':', '*', ' ']).to_lowercase();
    (f.label.is_empty() || plain(&f.label) == plain(words)).then_some(to)
}

fn beside(doc: &Document, id: NodeId, kind: SiteFieldKind) -> Option<NodeId> {
    let kids = &doc.get(doc.get(id)?.parent?)?.children;
    let at = kids.iter().position(|k| *k == id)?;
    let to = if kind == SiteFieldKind::Checkbox { kids.get(at + 1) } else { kids.get(at.checked_sub(1)?) }?;
    let n = doc.get(*to)?;
    (n.visible && matches!(&n.kind, NodeKind::Text(t) if !t.content.trim().is_empty())).then_some(*to)
}

/// The first text in a layer.
pub(super) fn words_in(doc: &Document, id: NodeId) -> Option<&Node> {
    let mut found = None;
    doc.walk(id, |n, _| {
        if found.is_none() && n.id != id && n.visible && matches!(n.kind, NodeKind::Text(_)) {
            found = Some(n.id);
        }
    });
    doc.get(found?)
}

/// What people read next to a field.
pub fn label_of(doc: &Document, id: NodeId) -> String {
    let p = props_of(doc, id);
    let own = p.field.as_ref().map(|f| f.label.clone()).unwrap_or_default();
    if !own.is_empty() {
        return own;
    }
    label_layer(doc, id)
        .and_then(|l| doc.get(l))
        .and_then(|n| n.kind.any_text())
        .map(|t| short(t.content.trim_end_matches([':', '*', ' ']), MAX_TITLE))
        .unwrap_or_default()
}

/// The form a layer is in.
pub fn form_of(doc: &Document, id: NodeId) -> Option<NodeId> {
    std::iter::successors(doc.get(id)?.parent, |p| doc.get(*p)?.parent).find(|p| props_of(doc, *p).form.is_some())
}

/// The fields of a form in their order.
pub fn fields_of(doc: &Document, form: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    doc.walk(form, |n, _| {
        if n.visible && out.len() < MAX_FIELDS && props_of(doc, n.id).field.is_some() {
            out.push(n.id);
        }
    });
    out
}

/// The layer that sends the form: the first button in it that leads nowhere else.
pub(super) fn button_of(doc: &Document, form: NodeId) -> Option<NodeId> {
    let mut found = None;
    doc.walk(form, |n, _| {
        let is_button =
            props_of(doc, n.id).tag == vds_doc::SiteTag::Button || (n.kind.frame_props().is_some() && super::build::looks_like_button(doc, n, &n.children));
        if found.is_none() && n.id != form && n.visible && is_button && link_of(doc, n.id).is_none() && props_of(doc, n.id).field.is_none() {
            found = Some(n.id);
        }
    });
    found
}

/// The control of a field.
pub(super) fn element(f: &SiteField, id: &str, name: &str, label: &str, has_label: bool) -> El {
    let mut el = El::new(match f.kind {
        SiteFieldKind::Long => "textarea",
        SiteFieldKind::Choice => "select",
        _ => "input",
    });
    match f.kind {
        SiteFieldKind::Text => el.attr("type", "text"),
        SiteFieldKind::Email => {
            el.attr("type", "email");
            el.attr("autocomplete", "email");
        }
        SiteFieldKind::Checkbox => {
            el.attr("type", "checkbox");
            el.attr("value", "yes");
        }
        _ => {}
    }
    el.attr("id", id);
    el.attr("name", name);
    if !has_label {
        el.attr("aria-label", if label.is_empty() { name } else { label });
    }
    if matches!(f.kind, SiteFieldKind::Text | SiteFieldKind::Email | SiteFieldKind::Long) && !f.placeholder.is_empty() {
        el.attr("placeholder", f.placeholder.clone());
    }
    if f.required {
        el.attr("required", "");
    }
    if f.kind == SiteFieldKind::Choice {
        let mut first = El::new("option");
        first.attr("value", "");
        first.kids = vec![Kid::Text(escape(if f.placeholder.is_empty() { "Choose" } else { &f.placeholder }))];
        el.kids.push(Kid::El(first));
        for o in &f.options {
            let mut e = El::new("option");
            e.kids = vec![Kid::Text(escape(o))];
            el.kids.push(Kid::El(e));
        }
    }
    el
}

/// Turns the element of a frame into a form.
pub(super) fn open(el: &mut El, f: &SiteForm) {
    el.tag = "form";
    if f.action.is_empty() {
        return;
    }
    el.attr("action", f.action.clone());
    let mail = f.action.starts_with("mailto:");
    el.attr("method", if f.get && !mail { "get" } else { "post" });
    if mail {
        el.attr("enctype", "text/plain");
    }
}

fn tidy(f: SiteField) -> SiteField {
    let mut options: Vec<String> = f.options.iter().map(|o| short(o, MAX_TITLE)).filter(|o| !o.is_empty()).collect();
    options.truncate(MAX_OPTIONS);
    SiteField { label: short(&f.label, MAX_TITLE), placeholder: short(&f.placeholder, MAX_TITLE), options, ..f }
}

pub(super) fn keep_limits(form: &mut Option<SiteForm>, field: &mut Option<SiteField>) {
    if let Some(f) = form {
        f.action = send_to(&f.action).unwrap_or_default();
    }
    *field = field.take().map(tidy);
}

impl Editor {
    /// Makes a frame a form, changes where it sends to, or makes it a plain frame again.
    pub fn set_site_form(&mut self, id: NodeId, form: Option<SiteForm>) -> EditResult {
        let n = layer(&self.doc, id)?;
        let form = form.map(|f| Ok::<_, EditError>(SiteForm { action: send_to(&f.action)?, ..f })).transpose()?;
        if form.is_some() {
            if n.kind.frame_props().is_none() || screen_of(&self.doc, id) == Some(id) {
                return Err(EditError::invalid("A form is a frame inside a page."));
            }
            let mut inner = false;
            self.doc.walk(id, |k, _| inner |= k.id != id && props_of(&self.doc, k.id).form.is_some());
            if inner || form_of(&self.doc, id).is_some() {
                return Err(EditError::invalid("A form can not be inside another one."));
            }
        }
        self.transact(|doc, tx| {
            let mut now = own(doc, id);
            now.form = form;
            put(doc, tx, id, |s| *s = now);
            Ok(())
        })?;
        Ok(())
    }

    /// Makes a layer a field of a form, changes it, or makes it a plain layer again.
    pub fn set_site_field(&mut self, id: NodeId, field: Option<SiteField>) -> EditResult {
        let n = layer(&self.doc, id)?;
        if let Some(f) = &field {
            let boxed = matches!(n.kind, NodeKind::Rectangle) || n.kind.frame_props().is_some();
            if !boxed || screen_of(&self.doc, id) == Some(id) || props_of(&self.doc, id).form.is_some() {
                return Err(EditError::invalid("A field is a rectangle or a frame inside a form."));
            }
            if f.options.len() > MAX_OPTIONS {
                return Err(EditError::invalid(format!("A choice can have at most {MAX_OPTIONS} options.")));
            }
        }
        let field = field.map(tidy);
        self.transact(|doc, tx| {
            let mut now = own(doc, id);
            now.field = field;
            put(doc, tx, id, |s| *s = now);
            Ok(())
        })?;
        Ok(())
    }

    /// What a drawn box is likely to be as a field, from its words and those beside it.
    pub fn guess_site_field(&self, id: NodeId) -> SiteField {
        let words = words_in(&self.doc, id).and_then(|n| n.kind.any_text()).map(|t| short(&t.content, MAX_TITLE)).unwrap_or_default();
        let size = self.doc.get(id).map(|n| n.size).unwrap_or_default();
        let near = beside(&self.doc, id, SiteFieldKind::Text)
            .and_then(|b| self.doc.get(b))
            .and_then(|n| n.kind.any_text())
            .map(|t| t.content.to_lowercase())
            .unwrap_or_default();
        let kind = match () {
            _ if size.x <= 40. && size.y <= 40. => SiteFieldKind::Checkbox,
            _ if words.contains('@') || near.contains("mail") => SiteFieldKind::Email,
            _ if size.y >= 80. => SiteFieldKind::Long,
            _ => SiteFieldKind::Text,
        };
        SiteField { kind, placeholder: words, ..Default::default() }
    }
}

/// The properties of a layer as far as they are its own, with those of its main component.
fn own(doc: &Document, id: NodeId) -> vds_doc::SiteProps {
    let mut now = props_of(doc, id).into_owned();
    now.page = doc.get(id).and_then(|n| n.site.as_ref()).and_then(|s| s.page.clone());
    now
}

/// Names for the fields of one form, each once.
pub(super) fn names(doc: &Document, fields: &[NodeId]) -> Vec<String> {
    let mut used: Vec<String> = Vec::new();
    for id in fields {
        let base = clean_slug(&super::plan::kebab(&label_of(doc, *id))).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "field".into());
        let name = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base}-{i}"))).find(|n| !used.contains(n)).unwrap_or_default();
        used.push(name);
    }
    used
}

/// What is wrong with the forms on a page.
pub(super) fn problems(doc: &Document, page: NodeId, out: &mut Vec<Problem>) {
    doc.walk(page, |n, _| {
        if !n.visible {
            return;
        }
        let p = props_of(doc, n.id);
        let name = short(&n.name, 60);
        let mut say = |text: String| out.push(Problem { layer: Some(n.id), text });
        if let Some(f) = &p.form {
            if f.action.is_empty() {
                say(format!("The form \"{name}\" has no address to send to."));
            }
            if button_of(doc, n.id).is_none() {
                say(format!("The form \"{name}\" has no button."));
            }
        }
        if let Some(f) = &p.field {
            if label_of(doc, n.id).is_empty() {
                say(format!("The field \"{name}\" has no label."));
            }
            if form_of(doc, n.id).is_none() {
                say(format!("The field \"{name}\" is in no form."));
            }
            if f.kind == SiteFieldKind::Choice && f.options.is_empty() {
                say(format!("The choice \"{name}\" has no options."));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_send_only_to_safe_places() {
        for bad in [
            "javascript:alert(1)",
            "http://a.com",
            "https://a.com;script-src",
            "//a.com",
            "data:x",
            "tel:123",
            "https://a b",
            "https://a.com:x/",
            "/send",
            "https://u@a.com/",
            "https://é.com/",
        ] {
            assert!(send_to(bad).is_err(), "{bad}");
        }
        assert_eq!(send_to(" https://a.com:8443/x?y=1 ").unwrap(), "https://a.com:8443/x?y=1");
        assert_eq!(origin("https://A.com:8443/x;y").unwrap(), "https://a.com:8443");
        assert_eq!(origin(&send_to("mailto:a@b.c").unwrap()).unwrap(), "mailto:");
    }
}
