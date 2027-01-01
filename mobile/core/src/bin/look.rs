use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use vouy_mobile::app::{App, Cmd, Event, Host, Room};
use vouy_mobile::ui::html;

struct Quiet;

impl Host for Quiet {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().map(|c| if c as u32 >= 0x2e80 { 1. } else { 0.6 }).sum::<f32>() * size
    }

    fn key_get(&self, _: String) -> Option<String> {
        None
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, names @ ..] = args.as_slice() else {
        eprintln!("look <folder> <Screen[@WxH]> [press ...]");
        std::process::exit(2);
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |name: &str| std::fs::read_to_string(root.join("../preview").join(name)).unwrap_or_default();
    let (status, keyboard) = (read("status.html"), read("keyboard.html"));
    let assets = root.join("../assets/pictures").canonicalize().expect("pictures").display().to_string();
    let fonts = root.join("../../app/assets/fonts").canonicalize().expect("fonts").display().to_string();
    std::fs::create_dir_all(out).expect("folder");
    for full in names {
        let mut parts = full.split('+');
        let head = parts.next().unwrap_or_default();
        let (name, size) = head.split_once('@').unwrap_or((head, "390x844"));
        let (w, h) = size.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))).unwrap_or((390., 844.));
        let data = Path::new(out).join("data").join(head);
        let _ = std::fs::remove_dir_all(&data);
        let mut app = App::new(Arc::new(Quiet), &data.display().to_string(), &std::env::temp_dir().join(format!("vouy-look-cache-{head}")).display().to_string(), "Preview").expect("app");
        let phone = w < 500.;
        let (top, bottom) = std::env::var("LOOK_INSETS")
            .ok()
            .and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
            .unwrap_or(if phone { (47., 34.) } else { (24., 20.) });
        let text = std::env::var("LOOK_TEXT").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.);
        let room = Room { w, h, top, bottom, text, bold: std::env::var("LOOK_BOLD").is_ok(), ..Default::default() };
        if std::env::var("LOOK_LIGHT").is_ok() {
            app.set_style(|s| s.mode = vouy_mobile::app::Mode::Light);
        }
        if let Some(k) = std::env::var("LOOK_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
            app.set_style(|s| s.scale = k);
        }
        let began = Instant::now();
        app.event(Event::Start { room, dark: true, still: true, tablet: !phone, zone: 0, screen: Some(name.into()) });
        let first = began.elapsed();
        app.settle(Duration::from_secs(3));
        for words in parts {
            if !app.press(words) {
                eprintln!("{name}: nothing to press named {words}");
            }
            if app.settle(Duration::from_secs(2)).iter().any(|c| matches!(c, Cmd::Blur)) {
                app.event(Event::Keyboard { h: 0. });
                app.settle(Duration::from_secs(1));
            }
        }
        let mut layers = app.layers(&assets);
        if app.keyboard > 0. {
            layers.push(keyboard.clone());
        }
        if phone {
            let ink = if app.top_dark() { vouy_mobile::app::DARK.text } else { vouy_mobile::app::LIGHT.text }.css();
            layers.push(format!("<div style=\"--ink:{ink};color:{ink}\">{status}</div>"));
        }
        let page = html::page(&layers, w, h, &fonts);
        std::fs::write(Path::new(out).join(format!("{full}.html")), page).expect("write");
        let count = app.top_canvas().map_or(0, |c| c.list().len());
        println!("{full} {count} items, first frame {:.1} ms", first.as_secs_f32() * 1000.);
    }
}
