use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::json;

use super::chat::Chat;
use crate::app::{Cx, Route, Theme};
use crate::ui::{Node, Role, icon, image, row, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Got {
    data: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kept {
    #[default]
    Loading,
    Here(String),
    Gone,
}

pub fn kept(cx: &mut Cx, path: &str) -> Kept {
    let got = cx.get::<Got>("files.picture", json!({ "path": path }));
    match (&got.data, &got.error) {
        (Some(g), _) => save(&cx.cache, path, &g.data).map_or(Kept::Gone, Kept::Here),
        (None, Some(_)) => Kept::Gone,
        _ => Kept::Loading,
    }
}

fn save(cache: &Path, path: &str, data: &str) -> Option<String> {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).filter(|e| e.len() <= 4 && e.chars().all(|c| c.is_ascii_alphanumeric()))?;
    let id = crate::ui::hash((path, data.len(), data.get(..64), data.get(data.len().saturating_sub(64)..)));
    let file: PathBuf = cache.join(format!("made-{id:016x}.{ext}"));
    if !file.exists() {
        let bytes = STANDARD.decode(data.as_bytes()).ok()?;
        std::fs::create_dir_all(cache).ok()?;
        std::fs::write(&file, bytes).ok()?;
    }
    Some(file.display().to_string())
}

pub fn draw(t: &Theme, id: i64, path: &str, sound: bool, kept: &Kept, playing: bool, cwd: &str) -> Node {
    if sound {
        return listen(t, id, kept, playing);
    }
    let open = Route::File(cwd.to_string(), path.to_string());
    let shown = match kept {
        Kept::Here(file) => image(file.clone()).w_full().aspect(1.6).round(14.).bg(t.fill),
        _ => crate::ui::div().w_full().aspect(1.6).round(14.).bg(t.fill),
    };
    shown.say("Picture Vouy made").role(Role::Image).go(open)
}

fn listen(t: &Theme, id: i64, kept: &Kept, playing: bool) -> Node {
    let (words, said) = match (kept, playing) {
        (Kept::Here(_), true) => ("Playing", "Stop the sound"),
        (Kept::Here(_), false) => ("Sound Vouy made", "Play the sound Vouy made"),
        (Kept::Loading, _) => ("Getting the sound", "Getting the sound"),
        (Kept::Gone, _) => ("This sound is not there anymore", "This sound is not there anymore"),
    };
    let file = if let Kept::Here(f) = kept { Some(f.clone()) } else { None };
    row()
        .gap(12.)
        .h(54.)
        .px(16.)
        .round(16.)
        .bg(t.fill)
        .text_size(16.)
        .say(said)
        .role(Role::Button)
        .child(icon(if playing { "stop" } else { "speak" }, 19.).color(t.muted))
        .child(text(words).weight(500).flex1().one_line())
        .tap(move |c: &mut Chat, cx| {
            if let Some(f) = &file {
                c.play(cx, id, f);
            }
        })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::app::{App, Cmd, Did, Event, Host, Room, Route};

    struct Quiet;

    impl Host for Quiet {
        fn wake(&self) {}

        fn measure(&self, text: String, _: bool, size: f32) -> f32 {
            text.chars().count() as f32 * 0.6 * size
        }

        fn key_get(&self, _: String) -> Option<String> {
            None
        }

        fn key_set(&self, _: String, _: String) -> bool {
            true
        }

        fn key_remove(&self, _: String) {}
    }

    fn press(app: &mut App, label: &str) -> Vec<Cmd> {
        let surface = app.at_top().expect("a screen");
        let item = app.top_canvas().and_then(|c| c.list().into_iter().find(|i| i.label == label)).unwrap_or_else(|| panic!("no {label}")).id;
        let mut cmds = app.event(Event::Did { surface, item, what: Did::Tap });
        cmds.extend(app.settle(Duration::from_millis(300)));
        cmds
    }

    fn labels(app: &App) -> Vec<String> {
        app.top_canvas().map(|c| c.list().into_iter().map(|i| i.label.clone()).collect()).unwrap_or_default()
    }

    #[test]
    fn a_made_picture_and_sound_show_in_the_chat() {
        crate::demo::with_made_task(true);
        let data = std::env::temp_dir().join(format!("vouy-made-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let mut app = App::new(Arc::new(Quiet), &data.display().to_string(), &data.join("cache").display().to_string(), "Test").expect("app");
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XTasks".into()) });
        app.settle(Duration::from_secs(2));
        let task = app.task("demo/made").expect("the task with a picture");
        task.clone().watch();
        app.settle(Duration::from_secs(2));
        app.open(Route::Task("demo/made".into()));
        app.settle(Duration::from_secs(2));
        let seen = labels(&app);
        crate::demo::with_made_task(false);
        assert!(seen.iter().any(|l| l == "Picture Vouy made"), "{seen:?}");
        assert!(seen.iter().any(|l| l == "Play the sound Vouy made"), "{seen:?}");
        let canvas = app.top_canvas().expect("the chat");
        let pictures: Vec<String> = canvas.list().iter().filter_map(|i| if let crate::ui::Kind::Image { src, .. } = &i.kind { Some(src.clone()) } else { None }).collect();
        assert!(pictures.iter().any(|p| p.contains("made-") && p.ends_with(".png") && std::path::Path::new(p).exists()), "{pictures:?}");
        let cmds = press(&mut app, "Play the sound Vouy made");
        let played = cmds.iter().find_map(|c| if let Cmd::Play { path } = c { Some(path.clone()) } else { None }).expect("it plays");
        assert!(played.ends_with(".mp3") && std::path::Path::new(&played).exists(), "{played}");
        assert!(labels(&app).iter().any(|l| l == "Stop the sound"));
        let cmds = press(&mut app, "Stop the sound");
        assert!(cmds.iter().any(|c| matches!(c, Cmd::Hush)));
        app.event(Event::Spoke);
        press(&mut app, "Picture Vouy made");
        assert_eq!(app.top_route(), Some(Route::File("/work/aurora".into(), "/work/aurora/.vouy-media/a-red-fox-1.png".into())));
        let _ = std::fs::remove_dir_all(&data);
    }
}
