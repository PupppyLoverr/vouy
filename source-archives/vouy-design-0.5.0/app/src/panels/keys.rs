//! What Enter, the arrows and Escape do in the fields of variables, search and comments.

use gpui::{Context, Window};

use crate::panels::left::LeftTab;
use crate::panels::right::Key;
use crate::ui::field::FieldEvent;
use crate::workspace::Workspace;

impl Key {
    /// Fields whose text only counts once a button or Enter takes it.
    pub fn drafts(self) -> bool {
        use Key::*;
        matches!(
            self,
            VarSearch
                | BindSearch
                | FindText
                | FindWith
                | RenameFind
                | RenameTo
                | RenameStart
                | VersionName
                | LiveCode
                | Reply
                | EditComment
                | AiText
                | AiTitle
                | ModelSearch
        )
    }
}

impl Workspace {
    /// Handles a key in one of these fields. `false` leaves it to the workspace.
    pub fn own_key(&mut self, key: Key, event: &FieldEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match (key, event) {
            (Key::BindSearch, FieldEvent::Submit) => self.take_listed(cx),
            (Key::BindSearch, FieldEvent::Step(by)) => self.move_listed(*by),
            (Key::BindSearch, FieldEvent::Cancel) => {
                self.menu = None;
                window.focus(&self.focus, cx);
            }
            (Key::VarValue | Key::VarName, FieldEvent::Submit) => {
                self.finish_field(cx);
                self.leave_table_field(key, cx);
                self.focus_table(window, cx);
            }
            (Key::VarValue, FieldEvent::Step(by)) => self.step_value(*by, cx),
            (Key::VarName, FieldEvent::Step(_)) => {}
            (Key::VarValue | Key::VarName, FieldEvent::Cancel) => {
                self.vars.forget_field();
                self.fields.remove(&key);
                self.focus_table(window, cx);
            }
            (Key::FindText, FieldEvent::Submit) => self.next_match(1, cx),
            (Key::FindText | Key::FindWith, FieldEvent::Step(by)) => self.next_match(if *by > 0. { -1 } else { 1 }, cx),
            (Key::FindWith, FieldEvent::Submit) => self.replace_match(cx),
            (Key::FindText | Key::FindWith, FieldEvent::Cancel) => window.focus(&self.focus, cx),
            (Key::VersionName, FieldEvent::Submit) => self.name_version(cx),
            (Key::VersionName, FieldEvent::Cancel) => self.close_dialog(window, cx),
            (Key::LiveCode, FieldEvent::Submit) => self.join_typed(window, cx),
            (Key::LiveCode, FieldEvent::Cancel) => self.close_dialog(window, cx),
            (Key::RenameFind | Key::RenameTo | Key::RenameStart, FieldEvent::Submit) => self.confirm(window, cx),
            (Key::RenameFind | Key::RenameTo | Key::RenameStart, FieldEvent::Cancel) => self.close_dialog(window, cx),
            (Key::RenameStart, FieldEvent::Step(by)) => self.step_start(*by, cx),
            (Key::Reply, FieldEvent::Submit) => self.send_comment(window, cx),
            (Key::EditComment, FieldEvent::Submit) => self.save_comment(window, cx),
            (Key::EditComment, FieldEvent::Cancel) => self.talk.editing = None,
            (Key::Reply, FieldEvent::Cancel) => {
                self.close_talk(cx);
                window.focus(&self.focus, cx);
            }
            (Key::AiText, FieldEvent::Submit) => self.ai_send(window, cx),
            (Key::AiText, FieldEvent::Cancel) => self.ai_back(window, cx),
            (Key::AiTitle, FieldEvent::Submit) => self.ai_rename(window, cx),
            (Key::AiTitle, FieldEvent::Cancel) => self.ai_name_left(window, cx),
            (Key::ModelSearch, FieldEvent::Submit) => self.take_model(window, cx),
            (Key::ModelSearch, FieldEvent::Cancel) => self.run(crate::commands::Cmd::Escape, window, cx),
            (Key::AiText | Key::AiTitle | Key::ModelSearch, FieldEvent::Step(_)) => {}
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Puts the keyboard where a tab needs it.
    pub fn enter_tab(&mut self, tab: LeftTab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            LeftTab::Find => self.focus_find(window, cx),
            LeftTab::Variables => self.focus_table(window, cx),
            _ => {}
        }
    }
}
