//! The things that stay in the sidebar, in the order the person gave them. A
//! page is one while it is pinned, so the list only gives its place.

use crate::shell::Shell;
use core_model::{Ref, RefKind};

impl Shell {
    fn favorites_kept(&self) -> Vec<Ref> {
        let saved = self.ws.state("favorites").cloned().unwrap_or_default();
        serde_json::from_value(saved).unwrap_or_default()
    }

    fn is_pinned(&self, target: &Ref) -> bool {
        self.ws.pages.get(&target.id).is_some_and(|page| page.pinned)
    }

    /// All of them, also those in the trash, which come back to their place.
    fn favorites_all(&self) -> Vec<Ref> {
        let mut list = self.favorites_kept();
        list.retain(|one| match one.kind {
            RefKind::Note | RefKind::Document => self.ws.pages.get(&one.id).is_none_or(|page| page.pinned),
            _ => true,
        });
        let mut pinned: Vec<_> = self.ws.pages.iter().filter(|page| page.pinned).collect();
        pinned.retain(|page| list.iter().all(|one| one.id != page.id));
        pinned.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        list.extend(pinned.into_iter().map(|page| Ref::new(page.shelf.kind(), page.id.clone())));
        list
    }

    /// What the sidebar shows.
    pub fn favorites(&self) -> Vec<Ref> {
        let mut list = self.favorites_all();
        list.retain(|one| self.ws.title_of(one).is_some());
        list
    }

    pub fn is_favorite(&self, target: &Ref) -> bool {
        match target.kind {
            RefKind::Note | RefKind::Document => self.is_pinned(target),
            _ => self.favorites_kept().contains(target),
        }
    }

    pub fn set_favorite(&mut self, target: &Ref, on: bool) {
        if on == self.is_favorite(target) {
            return;
        }
        let mut list = self.favorites_all();
        list.retain(|one| one.id != target.id);
        if on {
            list.push(target.clone());
        }
        if matches!(target.kind, RefKind::Note | RefKind::Document) {
            let label = if on { "Add to favorites" } else { "Remove from favorites" };
            let icon = self.ws.pages.get(&target.id).and_then(|page| page.icon.clone());
            self.ws.mark_page(label, &target.id, icon, on);
        }
        self.keep_favorites(&list);
    }

    /// Puts one before another, or at the end.
    pub fn move_favorite(&mut self, target: &Ref, before: Option<&Ref>) {
        if before == Some(target) {
            return;
        }
        let mut list = self.favorites_all();
        list.retain(|one| one != target);
        let at = before.and_then(|before| list.iter().position(|one| one == before)).unwrap_or(list.len());
        list.insert(at, target.clone());
        self.keep_favorites(&list);
    }

    fn keep_favorites(&mut self, list: &[Ref]) {
        if let Ok(value) = serde_json::to_value(list) {
            self.ws.set_state("favorites", value);
        }
    }
}
