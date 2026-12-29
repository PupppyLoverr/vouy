//! Draws a site's pictures on this computer, in a page out of sight, with
//! `assets/kit/atelier.js`. Each one ends as a normal picture file, so the
//! finished site has nothing heavy to run.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

/// One picture to draw. `out` has no ending: `.jpg` is the picture and
/// `-cut.png` the outline of what stands in front.
#[derive(Clone, Debug)]
pub struct Job {
    pub ask: Value,
    pub out: PathBuf,
}

const MOST: Duration = Duration::from_secs(150);
const LARGEST: usize = 24 << 20;

fn page(jobs: &[Job], fonts: &[String]) -> String {
    let asks: Vec<&Value> = jobs.iter().map(|j| &j.ask).collect();
    let script = crate::assets::Assets::get("kit/atelier.js").map(|f| String::from_utf8_lossy(&f.data).into_owned()).unwrap_or_default();
    let list = serde_json::to_string(&asks).unwrap_or_default().replace('<', "\\u003c");
    let fonts: String = fonts.iter().map(|f| format!("<link rel=\"stylesheet\" href=\"{}\">", f.replace('&', "&amp;").replace('"', "&quot;"))).collect();
    format!(
        r#"<!doctype html><meta charset="utf-8">{fonts}<script>{script}</script><script>
const jobs = {list}, send = (path, body) => fetch(path, {{ method: 'POST', body }});
const near = (what, ms) => Promise.race([what, new Promise(r => setTimeout(r, ms))]);
addEventListener('load', async () => {{
  for (let i = 0; i < jobs.length; i++) {{
    try {{
      if (jobs[i].font) await near(document.fonts.load(jobs[i].font.replace('SIZE', '80px'), jobs[i].words), 6000);
      const made = await draw(jobs[i]);
      if (made.cut) await send(i + '/cut', made.cut);
      await send(i + '/picture', made.picture);
    }} catch (e) {{ await send(i + '/error', String(e && e.message || e).slice(0, 600)); }}
  }}
  await send('done', ''); document.documentElement.dataset.done = 1;
}});
</script>"#
    )
}

struct Asked {
    path: String,
    post: bool,
    body: Vec<u8>,
}

fn read(stream: &mut TcpStream) -> Option<Asked> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let (mut head, mut chunk) = (Vec::new(), [0u8; 16 << 10]);
    let at = loop {
        let n = stream.read(&mut chunk).ok().filter(|n| *n > 0)?;
        head.extend_from_slice(&chunk[..n]);
        if let Some(at) = head.windows(4).position(|w| w == b"\r\n\r\n") { break at }
        if head.len() > 64 << 10 { return None }
    };
    let text = String::from_utf8_lossy(&head[..at]).into_owned();
    let mut first = text.lines().next()?.split_whitespace();
    let (method, path) = (first.next()?.to_string(), first.next()?.to_string());
    let size: usize = text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok())).unwrap_or(0);
    if size > LARGEST { return None }
    let mut body = head[at + 4..].to_vec();
    while body.len() < size {
        let n = stream.read(&mut chunk).ok().filter(|n| *n > 0)?;
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(size);
    Some(Asked { path, post: method == "POST", body })
}

fn answer(stream: &mut TcpStream, code: &str, body: &str) {
    let _ = write!(stream, "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}", body.len());
}

/// Opens the page out of sight. It ends by itself when the page says it is done.
fn open(url: &str) {
    #[cfg(test)]
    if let Ok(queue) = std::env::var("VOUY_DRAW_QUEUE") {
        let _ = std::fs::write(std::path::Path::new(&queue).join(format!("{}.url", url.rsplit('/').nth(1).unwrap_or("x"))), url);
        return;
    }
    let url = url.to_string();
    std::thread::spawn(move || {
        let png = std::env::temp_dir().join(format!("vouy-atelier-{}.png", std::process::id()));
        let _ = crate::preview::audit_viewport(&url, 640, 400, MOST.as_millis() as u32, &png);
        let _ = std::fs::remove_file(png);
    });
}

/// Draws every job and says what went wrong with the ones that did not work.
pub fn draw(jobs: &[Job], fonts: &[String]) -> Vec<String> {
    if jobs.is_empty() { return vec![] }
    match run(jobs, fonts, MOST, open) { Ok(notes) => notes, Err(e) => vec![e] }
}

static BUSY: AtomicUsize = AtomicUsize::new(0);

fn named(j: &Job, end: &str) -> std::path::PathBuf {
    j.out.with_file_name(format!("{}{end}", j.out.file_name().unwrap_or_default().to_string_lossy()))
}

/// The picture's own ground colour, there at once, so no page ever shows a missing image.
fn stand_in(j: &Job) {
    let c = [0, 1, 2].map(|i| (j.ask["hue"][0][i].as_f64().unwrap_or(0.9) * 255.) as u8);
    let mut jpg = vec![];
    let flat = image::RgbImage::from_pixel(48, 48, image::Rgb(c));
    if flat.write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg).is_ok() { let _ = save(&named(j, ".jpg"), &jpg); }
    if j.ask["cut"].as_bool() == Some(true) {
        let mut png = vec![];
        let clear = image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 0]));
        if clear.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok() { let _ = save(&named(j, "-cut.png"), &png); }
    }
}

/// Draws beside the work, so the page's words are there at once.
pub fn draw_later(mut jobs: Vec<Job>, fonts: Vec<String>) {
    // A stand-in is tiny, so one left by an app that closed too early is drawn again.
    jobs.retain(|j| std::fs::metadata(named(j, ".jpg")).map_or(true, |m| m.len() < 2500));
    if jobs.is_empty() { return }
    for j in &jobs { stand_in(j); }
    #[cfg(test)]
    if std::env::var("VOUY_DRAW_QUEUE").is_err() { return }
    BUSY.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        // One page at a time: they share the graphics chip.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock();
        for note in draw(&jobs, &fonts) { eprintln!("pictures: {note}"); }
        BUSY.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Waits until every picture is there, so a check never sees half a page.
pub fn settle() {
    let end = Instant::now() + MOST;
    while BUSY.load(Ordering::SeqCst) > 0 && Instant::now() < end { std::thread::sleep(Duration::from_millis(60)); }
}

fn run(jobs: &[Job], fonts: &[String], most: Duration, open: impl FnOnce(&str)) -> Result<Vec<String>, String> {
    let door = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = door.local_addr().map_err(|e| e.to_string())?.port();
    door.set_nonblocking(true).map_err(|e| e.to_string())?;
    // Only the page this opened knows the way in.
    let mut key = [0u8; 16];
    getrandom::fill(&mut key).map_err(|e| e.to_string())?;
    let key: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let html = page(jobs, fonts);
    open(&format!("http://127.0.0.1:{port}/{key}/"));
    let (tx, rx) = mpsc::channel::<Asked>();
    let (mut notes, mut made, end) = (vec![], vec![false; jobs.len()], Instant::now() + most);
    let mut seen = false;
    loop {
        while let Ok((mut stream, _)) = door.accept() {
            let (tx, key, html) = (tx.clone(), format!("/{key}/"), html.clone());
            std::thread::spawn(move || {
                let _ = stream.set_nonblocking(false);
                let Some(mut asked) = read(&mut stream) else { return };
                let Some(path) = asked.path.strip_prefix(&key).map(str::to_string) else { return answer(&mut stream, "404 Not Found", "") };
                asked.path = path;
                // Kept before it is answered, so the last word never comes before a picture.
                let page = !asked.post && asked.path.is_empty();
                let _ = tx.send(asked);
                answer(&mut stream, "200 OK", if page { &html } else { "" });
            });
        }
        while let Ok(asked) = rx.try_recv() {
            seen = true;
            if !asked.post { continue }
            if asked.path == "done" {
                for (job, made) in jobs.iter().zip(&made) { if !made && notes.is_empty() { notes.push(format!("{} was not drawn.", job.ask["art"].as_str().unwrap_or("A picture"))) } }
                return Ok(notes);
            }
            let Some((i, what)) = asked.path.split_once('/').and_then(|(i, w)| Some((i.parse::<usize>().ok().filter(|i| *i < jobs.len())?, w))) else { continue };
            let out = &jobs[i].out;
            let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let kept = match what {
                "picture" if asked.body.starts_with(&[0xff, 0xd8]) => { made[i] = true; save(&out.with_file_name(format!("{name}.jpg")), &asked.body) }
                "cut" if asked.body.starts_with(b"\x89PNG") => save(&out.with_file_name(format!("{name}-cut.png")), &asked.body),
                "error" => Err(String::from_utf8_lossy(&asked.body).into_owned()),
                _ => Ok(()),
            };
            if let Err(e) = kept { notes.push(e) }
        }
        let now = Instant::now();
        if now > end { return Err("The pictures took too long to draw, so the page has plain colour in their place.".into()) }
        if !seen && now + most > end + Duration::from_secs(20) { return Err("Pictures cannot be drawn on this computer, so the page has plain colour in their place.".into()) }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn save(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn say(url: &str, method: &str, path: &str, body: &[u8]) -> String {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, base) = rest.split_once('/').unwrap();
        let mut s = TcpStream::connect(host).unwrap();
        write!(s, "{method} /{base}{path} HTTP/1.1\r\nHost: x\r\ncontent-length: {}\r\n\r\n", body.len()).unwrap();
        s.write_all(body).unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    #[test]
    fn a_stand_in_is_there_at_once_and_small() {
        let dir = std::env::temp_dir().join(format!("vouy-standin-{}", std::process::id()));
        let j = Job { ask: serde_json::json!({"hue": [[1.0, 0.5, 0.0]], "cut": true}), out: dir.join("art/one") };
        stand_in(&j);
        let jpg = std::fs::read(dir.join("art/one.jpg")).unwrap();
        assert!(jpg.len() < 2500 && image::load_from_memory(&jpg).is_ok(), "{}", jpg.len());
        assert!(dir.join("art/one-cut.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pictures_come_back_as_files() {
        let dir = std::env::temp_dir().join(format!("vouy-atelier-{}", std::process::id()));
        let jobs = vec![Job { ask: json!({"art": "jelly", "words": "</script>"}), out: dir.join("art/one") }, Job { ask: json!({"art": "nope"}), out: dir.join("art/two") }];
        let notes = run(&jobs, &["https://fonts.example/a?b&c".to_string()], Duration::from_secs(20), |url| {
            let url = url.to_string();
            std::thread::spawn(move || {
                let html = say(&url, "GET", "", b"");
                assert!(html.contains("async function draw") && html.contains("a?b&amp;c") && !html.contains("\"words\":\"</script>"));
                let other = url.replace(url.rsplit('/').nth(1).unwrap(), "guess");
                assert!(say(&other, "GET", "", b"").contains("404"));
                say(&url, "POST", "0/cut", b"\x89PNG...");
                say(&url, "POST", "0/picture", &[&[0xff, 0xd8][..], &[7u8; 90_000]].concat());
                say(&url, "POST", "9/picture", &[0xff, 0xd8]);
                say(&url, "POST", "1/error", b"No picture called nope");
                say(&url, "POST", "done", b"");
            });
        }).unwrap();
        assert_eq!(std::fs::read(dir.join("art/one.jpg")).unwrap().len(), 90_002);
        assert!(dir.join("art/one-cut.png").exists() && !dir.join("art/two.jpg").exists());
        assert_eq!(notes, ["No picture called nope"]);
        assert!(run(&jobs, &[], Duration::from_millis(60), |_| {}).unwrap_err().contains("too long"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
