use crate::args::round;
use crate::pictures::{self, Grid, Tile};
use crate::{Cx, Kind, Out, Stop, ToolDef, describe, said};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};
use vv_ai::search::{Moment, MomentKind};
use vv_ai::shots::Sight;
use vv_core::edit::MediaPatch;
use vv_core::{ColorMode, Command, Id, MediaItem, MediaKind, Rate, Transcript};
use vv_engine::moments::Coming;
use vv_mcp::{Content, ToolResult};

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "media_import",
            title: "Import media",
            about: "Adds video, sound and picture files, or whole folders, to the project. Files stay where they are. clip_add places them.",
            kind: Kind::Work,
            args: &[("paths", "texts", "Files or folders."), ("bin?", "id", "Bin to put them in."), ("analyse?", "flag", "Also find shots, faces and beats, and wait for it. Default false.")],
            run: import,
        },
        ToolDef {
            name: "media_list",
            title: "List media",
            about: "Media in the project, with id, length, size, start timecode, date, reel and whether it was analysed.",
            kind: Kind::Read,
            args: &[("kind?", "video|audio|image", ""), ("query?", "text", "Part of a name or tag."), ("unused?", "flag", "Only items that no clip uses.")],
            run: |cx| {
                let p = cx.project();
                let unused = vv_core::query::unused_media(&p);
                let q = cx.args.text("query").unwrap_or("").to_lowercase();
                let list: Vec<Value> = p
                    .media
                    .iter()
                    .filter(|m| cx.args.text("kind").is_none_or(|k| k == describe::media_kind(m.kind)))
                    .filter(|m| !cx.args.is("unused") || unused.contains(&m.id))
                    .filter(|m| q.is_empty() || m.name.to_lowercase().contains(&q) || m.tags.iter().any(|t| t.to_lowercase().contains(&q)))
                    .map(|m| recorded(m, describe::media(m, cx.session().is_offline(m.id)), p.active().settings.rate))
                    .collect();
                said(json!({ "count": list.len(), "media": list }))
            },
        },
        ToolDef {
            name: "media_get",
            title: "Media details",
            about: "Everything known about media items: file details, start timecode, date and reel, shots with scores and tags, loudness, beats and transcript text.",
            kind: Kind::Read,
            args: &[("media", "any", "One id, or a list of ids.")],
            run: |cx| {
                let p = cx.project();
                let full = |m: &MediaItem| recorded(m, describe::media_full(m, cx.session().is_offline(m.id)), p.active().settings.rate);
                if cx.args.get("media").is_some_and(Value::is_array) {
                    let mut all = vec![];
                    for id in cx.args.need_ids("media")? {
                        let m = p.media(id).ok_or_else(|| Stop::Said(format!("There is no media item {id}. Use media_list to see them.")))?;
                        all.push(full(m));
                    }
                    return said(json!({ "media": all }));
                }
                let m = item(cx, &p, "media")?;
                said(full(m))
            },
        },
        ToolDef {
            name: "media_update",
            title: "Change media details",
            about: "Changes name, tags, rating, label colour or bin of media items.",
            kind: Kind::Edit,
            args: &[("media", "ids", ""), ("name?", "text", ""), ("tags?", "texts", "Replaces all tags."), ("rating?", "integer", "0 to 5."), ("label?", "integer", "Colour 0 to 8."), ("bin?", "integer", "Bin id. 0 takes it out of its bin.")],
            run: |cx| {
                let mut d = cx.draft()?;
                for id in cx.args.need_ids("media")? {
                    let patch = MediaPatch {
                        name: cx.args.text("name").map(String::from),
                        tags: cx.args.get("tags").map(|_| cx.args.texts("tags")),
                        rating: cx.args.int("rating").map(|n| n.clamp(0, 5) as u8),
                        label: cx.args.int("label").map(|n| n.clamp(0, 8) as u8),
                        bin: cx.args.maybe_id("bin"),
                        ..Default::default()
                    };
                    d.run(Command::UpdateMedia { id, patch: Box::new(patch) })?;
                }
                cx.finish("Change media details", d, json!({}))
            },
        },
        ToolDef {
            name: "media_remove",
            title: "Remove media",
            about: "Takes media out of the project, with every clip that uses it. Files on disk stay.",
            kind: Kind::Edit,
            args: &[("media", "ids", "")],
            run: |cx| {
                let mut d = cx.draft()?;
                for id in cx.args.need_ids("media")? {
                    d.run(Command::RemoveMedia { id })?;
                }
                cx.finish("Remove media", d, json!({}))
            },
        },
        ToolDef {
            name: "media_relink",
            title: "Relink media",
            about: "Finds offline media again. Give a folder to search for all missing files, or a media id with its new file.",
            kind: Kind::Work,
            args: &[("path", "text", "Folder or file."), ("media?", "id", "")],
            run: |cx| {
                let path = cx.read_path(cx.args.need_text("path")?)?;
                let n = cx.session().relink_as(cx.who, cx.args.maybe_id("media"), &path)?;
                said(json!({ "found": n }))
            },
        },
        ToolDef {
            name: "bin_edit",
            title: "Change bins",
            about: "Adds, renames or removes a bin (folder) in the media browser.",
            kind: Kind::Edit,
            args: &[("action", "add|rename|remove", ""), ("bin?", "id", "For rename and remove."), ("name?", "text", ""), ("parent?", "id", "")],
            run: |cx| {
                let mut d = cx.draft()?;
                let out = match cx.args.need_text("action")? {
                    "add" => d.run(Command::AddBin { name: cx.args.need_text("name")?.into(), parent: cx.args.maybe_id("parent") })?,
                    "rename" => d.run(Command::RenameBin { id: cx.args.id("bin")?, name: cx.args.need_text("name")?.into() })?,
                    _ => d.run(Command::RemoveBin { id: cx.args.id("bin")? })?,
                };
                cx.finish("Change bins", d, json!({ "bin": out.created.first() }))
            },
        },
        ToolDef {
            name: "media_analyse",
            title: "Analyse media",
            about: "Finds shots with scores, faces, camera moves and tags, loudness, pauses and beats, on this machine. Searching and automatic edits need it.",
            kind: Kind::Work,
            args: &[("media?", "ids", "Default is everything not analysed yet."), ("wait?", "flag", "Default true.")],
            run: |cx| {
                let p = cx.project();
                let mut ids = cx.args.ids("media");
                if ids.is_empty() {
                    ids = p.media.iter().filter(|m| m.analysis.is_none()).map(|m| m.id).collect();
                }
                let jobs: Vec<u64> = ids.iter().map(|id| cx.session().analyse(*id)).collect();
                if cx.args.flag("wait") == Some(false) {
                    return said(json!({ "jobs": jobs }));
                }
                cx.call.long_running("Analysing media");
                let mut failed = vec![];
                for (i, j) in jobs.iter().enumerate() {
                    let r = cx.session().wait_job(*j, &|x| cx.progress((i as f64 + x.progress) / jobs.len() as f64, &x.title));
                    if cx.cancelled() {
                        jobs.iter().for_each(|j| cx.session().cancel_job(*j));
                        return Err("Cancelled.".into());
                    }
                    if let Some(e) = r.and_then(|r| r.error) {
                        failed.push(json!({ "media": ids[i], "reason": e }));
                    }
                }
                let p = cx.project();
                let done: Vec<Value> = ids.iter().filter_map(|id| p.media(*id)).filter_map(|m| m.analysis.as_ref().map(|a| json!({ "media": m.id, "name": m.name, "shots": a.shots.len(), "bpm": a.bpm, "loudness_lufs": a.loudness.map(round) }))).collect();
                said(json!({ "analysed": done, "failed": failed }))
            },
        },
        ToolDef {
            name: "media_transcribe",
            title: "Transcribe",
            about: "Writes down what is said, with a time for every word, using a speech model on this machine, installed once with model_install. When no installed model knows the language, the answer names one that does. With service, a connected service does it: the sound is sent there and it may cost money.",
            kind: Kind::Work,
            args: &[("media", "id", ""), ("language?", "text", "Such as en or de. Default: found by listening."), ("wait?", "flag", "Default true."), ("service?", "text", "A provider with transcribes in connections_list. Always waits.")],
            run: |cx| {
                if let Some(service) = cx.args.text("service") {
                    return heard_elsewhere(cx, service);
                }
                cx.call.long_running("Transcribing");
                let media = item(cx, &cx.project(), "media")?.id;
                cx.follow(cx.session().transcribe(media, cx.args.text("language").map(String::from)))
            },
        },
        ToolDef {
            name: "media_transcript",
            title: "Read or set a transcript",
            about: "The words of a media item with times. Give text or words to store a transcript you have.",
            kind: Kind::Work,
            args: &[
                ("media", "id", ""),
                ("from?", "number", "Seconds in the media."),
                ("to?", "number", ""),
                ("text?", "text", "The exact words. Times are found by listening."),
                ("words?", r#"[{"type":"object","properties":{"text":{"type":"string"},"start":{"type":"number"},"end":{"type":"number"},"speaker":{"type":"string"}},"required":["text","start","end"]}]"#, "Times in seconds."),
                ("language?", "text", ""),
            ],
            run: transcript,
        },
        ToolDef {
            name: "media_proxy",
            title: "Make proxies",
            about: "Makes small copies of heavy video for smooth editing. Exports always use the originals.",
            kind: Kind::Work,
            args: &[("media", "ids", ""), ("wait?", "flag", "Default false.")],
            run: |cx| {
                let (p, ids) = (cx.project(), cx.args.need_ids("media")?);
                if let Some(id) = ids.iter().find(|id| p.media(**id).is_none()) {
                    return Err(format!("There is no media item {id}. Use media_list to see them.").into());
                }
                let jobs: Vec<u64> = ids.into_iter().map(|id| cx.session().make_proxy(id)).collect();
                if cx.args.is("wait") {
                    for j in &jobs {
                        cx.wait_for(*j)?;
                    }
                }
                said(json!({ "jobs": jobs }))
            },
        },
        ToolDef {
            name: "media_search",
            title: "Search footage",
            about: "Finds moments by meaning, best first: what is said, what a shot shows (tags, colours, light, movement, faces, camera moves) and names, such as \"wide shot of the sea at sunset\". A hit has its seconds, the reason, a score, the best second for media_view, where the film shows it already, and clip, ready for clip_add. Matching titles, captions and markers are under film.",
            kind: Kind::Read,
            args: &[("query", "text", ""), ("limit?", "integer", "Default 20.")],
            run: search,
        },
        ToolDef {
            name: "media_similar",
            title: "Find similar shots",
            about: "Finds shots that look like one moment of a media item.",
            kind: Kind::Read,
            args: &[("media", "id", ""), ("seconds", "number", "Moment in the media."), ("limit?", "integer", "Default 10.")],
            run: |cx| {
                let p = cx.project();
                let hits = vv_ai::search::similar(&p, cx.args.id("media")?, cx.args.num("seconds").unwrap_or(0.0), cx.args.int("limit").unwrap_or(10).clamp(1, 100) as usize);
                said(json!({ "hits": hits }))
            },
        },
        ToolDef {
            name: "media_view",
            title: "See media",
            about: "Shows footage before you cut it: a sheet with a picture, time and file for each different shot, or one moment. Several ids share a sheet. grid and cells work as in view_frame.",
            kind: Kind::Read,
            args: &[
                ("media", "any", "One id, or a list of ids."),
                ("seconds?", "number", "One moment, not a sheet."),
                ("from?", "number", ""),
                ("to?", "number", ""),
                ("count?", "integer", "Pictures on the sheet, default 12, at most 48."),
                ("size?", "integer", "Longest side in pixels, at most 1536."),
                ("grid?", "flag", GRID),
                ("cells?", "any", CELLS),
                ("area?", "numbers", AREA),
            ],
            run: view,
        },
    ]
}

pub const GRID: &str = "Lays numbered squares over the picture.";
pub const CELLS: &str = "Numbers of the squares that hold the thing, such as [34, 35], from grid in the same area.";
pub const AREA: &str = "Shows only this part, larger: [left, top, right, bottom] from 0 to 1.";

/// The start timecode, the date and the reel of a recording. A sound file counts its timecode at the rate of the film.
fn recorded(m: &MediaItem, mut v: Value, film: Rate) -> Value {
    if let Some(s) = &m.info.start {
        v["start_timecode"] = s.text(if m.info.has_video { m.info.rate } else { film }).into();
    }
    if let Some(d) = &m.info.recorded {
        v["recorded"] = d.clone().into();
    }
    if let Some(r) = &m.info.reel {
        v["reel"] = r.clone().into();
    }
    v
}

pub fn item<'p>(cx: &Cx, p: &'p vv_core::Project, key: &str) -> Result<&'p std::sync::Arc<MediaItem>, Stop> {
    let id = cx.args.id(key)?;
    p.media(id).ok_or_else(|| format!("There is no media item {id}. Use media_list to see them.").into())
}

fn import(cx: &Cx) -> Out {
    let mut paths = vec![];
    for t in cx.args.texts("paths") {
        paths.push(cx.read_path(&t)?);
    }
    if paths.is_empty() {
        return Err("'paths' needs at least one file or folder.".into());
    }
    cx.still_wanted()?;
    let o = cx.session().import(cx.who, &paths, cx.args.maybe_id("bin"));
    if cx.args.is("analyse") {
        cx.call.long_running("Analysing media");
        let all: Vec<Id> = o.added.iter().chain(&o.existing).copied().collect();
        if !cx.session().ensure_analysis(&all, &|p, n| cx.progress(p, n)) {
            return Err("Stopped. The files are imported.".into());
        }
    }
    let p = cx.project();
    let show = |ids: &[Id]| -> Vec<Value> { ids.iter().filter_map(|id| p.media(*id)).map(|m| describe::media(m, false)).collect() };
    let failed: Vec<Value> = o.failed.iter().map(|(p, e)| json!({ "path": p, "reason": e })).collect();
    if o.added.is_empty() && o.existing.is_empty() {
        let why = o.failed.first().map_or("No media files were found there.".into(), |f| format!("{}: {}", f.0.display(), f.1));
        return Err(why.into());
    }
    said(json!({ "added": show(&o.added), "already_there": show(&o.existing), "failed": failed, "revision": cx.session().revision() }))
}

/// A copy of the sound, gone again when the service has answered.
struct Sent(std::path::PathBuf);

impl Drop for Sent {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn heard_elsewhere(cx: &Cx, service: &str) -> Out {
    let p = cx.project();
    let m = item(cx, &p, "media")?;
    if !m.info.has_audio {
        return Err(format!("'{}' has no sound.", m.name).into());
    }
    let hearing = || cx.app.providers.iter().filter(|p| p.hears().is_some());
    let provider = hearing().find(|p| p.info().id == service).ok_or_else(|| {
        format!("'{service}' does not write down speech. These do: {}.", hearing().map(|p| p.info().id).collect::<Vec<_>>().join(", "))
    })?;
    let (info, hears) = (provider.info(), provider.hears().ok_or("This service does not write down speech.")?);
    if !cx.app.credentials.names().contains(&info.credential) {
        return Err(format!("{} is not connected. The user can add a key in Connections. Get one at {}.", info.name, info.key_url).into());
    }
    let long = m.info.duration;
    if let Some(most) = hears.longest.filter(|most| long > *most) {
        return Err(format!("{} takes recordings of up to {} minutes. '{}' has {}. Nothing was sent.", info.name, (most / 60.0).round(), m.name, (long / 60.0).ceil()).into());
    }
    let language = cx.args.text("language").map(str::trim).filter(|l| !l.eq_ignore_ascii_case("auto")).unwrap_or("");
    let minutes = format!("{}:{:02} minutes", long as u64 / 60, long as u64 % 60);
    let cost = format!("{minutes} of sound with {}. {}", hears.model, info.pricing);
    let need = crate::start::Need::Spend { cost: Some(cost.clone()), sends_to: Some(info.name.to_string()) };
    cx.allow_for(need, vv_connect::permissions::Scope::Spend, &format!("Write down speech with {}", info.name), &format!("Sends the whole sound of '{}'.", m.name), Some(&cost))?;
    cx.call.long_running("Transcribing");
    let sound = vv_engine::media::mono(Path::new(&m.path), 16_000, &|part| cx.progress(part * 0.1, "Reading sound"))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos());
    let file = Sent(cx.session().folders().cache.join(format!("sound-{}-{stamp}.wav", m.id)));
    vv_engine::write_wav(&file.0, &sound, 1, 16_000).map_err(|e| e.to_string())?;
    drop(sound);
    let heard = provider.hear(&file.0, language, &|part, note| cx.progress(0.1 + part * 0.9, note))?;
    drop(file);
    if heard.words.is_empty() {
        return Err(format!("{} heard no words in '{}'.", info.name, m.name).into());
    }
    let words: Vec<vv_core::Word> = heard.words.into_iter().map(|w| vv_core::Word { text: w.text, start: w.start, end: w.end, confidence: 1.0, speaker: w.speaker }).collect();
    let mut speakers: Vec<&str> = words.iter().map(|w| w.speaker.as_str()).filter(|s| !s.is_empty()).collect();
    speakers.sort_unstable();
    speakers.dedup();
    let said = json!({ "media": m.id, "words": words.len(), "language": heard.language, "speakers": speakers.len(), "service": info.name, "model": heard.model });
    let t = Transcript { language: heard.language, words, engine: format!("{} {}", info.id, heard.model) };
    let mut d = cx.draft()?;
    d.run(Command::UpdateMedia { id: m.id, patch: Box::new(MediaPatch { transcript: Some(t.into()), ..Default::default() }) })?;
    cx.finish("Transcribe", d, said)
}

fn transcript(cx: &Cx) -> Out {
    let p = cx.project();
    let m = item(cx, &p, "media")?;
    let new: Option<Transcript> = if let Some(words) = cx.args.read::<Vec<vv_core::Word>>("words")? {
        Some(Transcript { language: cx.args.text("language").unwrap_or("").into(), words, engine: "imported".into() })
    } else if let Some(text) = cx.args.text("text") {
        let mono = cx.session().toolbox().sound(m)?;
        let mut t = vv_ai::speech::align(&mono, text);
        t.engine = "aligned".into();
        t.language = cx.args.text("language").unwrap_or("").into();
        Some(t)
    } else {
        None
    };
    if let Some(t) = new {
        let n = t.words.len();
        let mut d = cx.draft()?;
        d.run(Command::UpdateMedia { id: m.id, patch: Box::new(MediaPatch { transcript: Some(t.into()), ..Default::default() }) })?;
        return cx.finish("Set transcript", d, json!({ "words": n }));
    }
    let t = m.transcript.as_ref().ok_or_else(|| format!("'{}' has no transcript yet. Use media_transcribe.", m.name))?;
    let (a, b) = (cx.args.num("from").unwrap_or(0.0), cx.args.num("to").unwrap_or(f64::MAX));
    let words: Vec<Value> = t.words.iter().filter(|w| w.end > a && w.start < b).map(|w| json!([round(w.start), round(w.end), w.text])).collect();
    said(json!({ "language": t.language, "engine": t.engine, "count": t.words.len(), "words": words, "columns": ["start", "end", "text"] }))
}

/// A moment as an item for clip_add.
fn as_clip(m: &MediaItem, h: &Moment) -> Value {
    if m.kind == MediaKind::Image { json!({ "media": m.id }) } else { json!({ "media": m.id, "in": round(h.from), "out": round(h.to) }) }
}

fn search(cx: &Cx) -> Out {
    let p = cx.project();
    let query = cx.args.need_text("query")?;
    let limit = cx.args.int("limit").unwrap_or(20).clamp(1, 200) as usize;
    // Words and shots that are known already are ready in a moment. It is better to wait than to give half an answer.
    let began = Instant::now();
    let look = |query: &str| {
        let mut found = cx.session().moments(query, limit);
        while found.coming.reading > 0 && began.elapsed() < Duration::from_secs(4) && !cx.cancelled() {
            std::thread::sleep(Duration::from_millis(40));
            found = cx.session().moments(query, limit);
        }
        found
    };
    let mut found = look(query);
    let parts: Vec<&str> = query.split([',', ';', '/', '\n']).map(str::trim).filter(|w| !w.is_empty()).collect();
    let apart = found.moments.is_empty() && parts.len() > 1;
    if apart {
        // A list of wishes is seldom all in one shot.
        for part in parts.iter().take(12) {
            let one = look(part);
            found.counts.said += one.counts.said;
            found.counts.seen += one.counts.seen;
            found.counts.named += one.counts.named;
            found.counts.film += one.counts.film;
            for m in one.moments {
                match found.moments.iter_mut().find(|o| o.kind == m.kind && o.media == m.media && o.from < m.to && m.from < o.to) {
                    Some(o) if o.score >= m.score => {}
                    Some(o) => *o = m,
                    None => found.moments.push(m),
                }
            }
        }
        found.moments.sort_by(|a, b| b.score.total_cmp(&a.score));
    }
    let place = |h: &Moment| -> Option<Value> {
        let at = h.place?;
        let rate = p.sequence(at.sequence)?.settings.rate;
        let mut v = json!({ "sequence": at.sequence, "from": round(rate.seconds(at.start)), "to": round(rate.seconds(at.end)) });
        if let Some(c) = at.clip {
            v["clip"] = c.into();
        }
        Some(v)
    };
    let (mut hits, mut film) = (vec![], vec![]);
    for h in &found.moments {
        let Some(m) = h.media.and_then(|id| p.media(id)) else {
            if film.len() < limit {
                film.push(json!({ "at": place(h), "reason": h.why, "text": h.text, "score": round(h.score as f64) }));
            }
            continue;
        };
        if hits.len() == limit {
            continue;
        }
        let kind = match h.kind {
            MomentKind::Said => "said",
            MomentKind::Named => "named",
            _ => "seen",
        };
        let mut v = json!({ "media": m.id, "name": m.name, "kind": kind, "start": round(h.from), "end": round(h.to), "score": round(h.score as f64), "reason": h.why, "clip": as_clip(m, h) });
        if h.kind == MomentKind::Said {
            v["text"] = h.text.clone().into();
        }
        if m.kind == MediaKind::Video {
            v["look_at"] = round(h.still).into();
        }
        if let Some(at) = place(h) {
            v["in_film"] = at;
        }
        hits.push(v);
    }
    let blind = p.media.iter().filter(|m| m.analysis.is_none() && m.transcript.is_none()).count();
    let nothing = hits.is_empty() && film.is_empty();
    let mut out = json!({ "hits": hits, "found": found.counts, "not_analysed": blind });
    if !film.is_empty() {
        out["film"] = film.into();
    }
    if nothing {
        out["next"] = "The search knows words that are said, names, tags, colours, light, movement, faces and camera moves, not what happens in a shot. Ask in such words, such as fast movement, warm or crowd, or look at the footage with media_view and note what you see as tags with media_update.".into();
    } else if apart {
        out["note"] = "Nothing matches all of it, so each part was looked for by itself.".into();
    }
    if let Some(words) = coming(&found.coming) {
        out["still_to_come"] = json!({ "being_measured": found.coming.measuring, "done": round(found.coming.part), "never_looked_at": found.coming.unseen, "words_not_written_down": found.coming.unheard, "means": words });
    }
    said(out)
}

/// What a search could not know, and what can be done about it.
fn coming(c: &Coming) -> Option<String> {
    let files = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{n} files") };
    let mut s = vec![];
    if c.reading > 0 {
        s.push(format!("{} {} still being read into the search. Ask again in a few seconds.", files(c.reading), if c.reading == 1 { "is" } else { "are" }));
    }
    if c.measuring > 0 {
        s.push(format!("{} {} being looked at or listened to now. Ask again later, or follow it with job_status.", files(c.measuring), if c.measuring == 1 { "is" } else { "are" }));
    }
    if c.unseen > 0 {
        s.push(format!("Nobody looked at {} yet, so shots in {} are missing here. media_analyse does that.", files(c.unseen), if c.unseen == 1 { "it" } else { "them" }));
    }
    if c.unheard > 0 {
        s.push(format!("What is said in {} is not written down, so it cannot be found. media_transcribe does that.", files(c.unheard)));
    }
    (!s.is_empty()).then(|| s.join(" "))
}

/// A part of a picture from its argument.
pub fn area(cx: &Cx) -> Result<Option<[f64; 4]>, Stop> {
    let Some(a) = cx.args.read::<[f64; 4]>("area")? else { return Ok(None) };
    let a = a.map(|v| v.clamp(0.0, 1.0));
    if a[2] - a[0] < 0.005 || a[3] - a[1] < 0.005 {
        return Err("'area' needs [left, top, right, bottom] from 0 to 1, with right after left and bottom below top.".into());
    }
    Ok(Some(a))
}

/// The place that some squares cover, as a part of the whole picture. `area` is the part that the squares are laid over.
pub fn pointed(cx: &Cx, grid: Grid, area: [f64; 4]) -> Result<Option<([f64; 4], [f64; 4])>, Stop> {
    let cells: Vec<usize> = cx.args.ids("cells").into_iter().map(|c| c as usize).collect();
    if cx.args.get("cells").is_none() {
        return Ok(None);
    }
    let here = grid.area(&cells).ok_or_else(|| format!("'cells' needs numbers from 1 to {}. This picture has {} squares in a row and {} rows.", grid.count(), grid.columns, grid.rows))?;
    let (w, h) = (area[2] - area[0], area[3] - area[1]);
    Ok(Some((here, [area[0] + here[0] * w, area[1] + here[1] * h, area[0] + here[2] * w, area[1] + here[3] * h])))
}

/// A place on a picture as masks, tracking and crops take it.
pub fn fractions(a: [f64; 4]) -> Value {
    let part = |v: f64| (v * 1e4).round() / 1e4;
    let percent = |v: f64| (v * 1e3).round() / 10.0;
    json!({
        "center": [part((a[0] + a[2]) / 2.0), part((a[1] + a[3]) / 2.0)],
        "size": [part(a[2] - a[0]), part(a[3] - a[1])],
        "crop": { "transform.crop_left": percent(a[0]), "transform.crop_top": percent(a[1]), "transform.crop_right": percent(1.0 - a[2]), "transform.crop_bottom": percent(1.0 - a[3]) },
    })
}

/// How the squares are numbered.
pub fn about_grid(g: Grid) -> Value {
    json!({ "columns": g.columns, "rows": g.rows })
}

fn view(cx: &Cx) -> Out {
    let p = cx.project();
    let ids = cx.args.ids("media");
    let mut items = vec![];
    for id in &ids {
        items.push(p.media(*id).ok_or_else(|| format!("There is no media item {id}. Use media_list to see them."))?);
    }
    let several = items.len() > 1;
    let sounds = items.iter().filter(|m| m.kind == MediaKind::Audio).count();
    items.retain(|m| m.kind != MediaKind::Audio);
    if items.is_empty() {
        return Err(if ids.is_empty() { Stop::Said("'media' needs an id, a whole number from an earlier result.".into()) } else { "This is a sound file. Use media_get for its details.".into() });
    }
    let at = cx.args.num("seconds").filter(|_| !several);
    let most = cx.args.int("count").unwrap_or(12).clamp(1, 48) as usize;
    let left_out = items.len().saturating_sub(48);
    items.truncate(48);
    let each = if at.is_some() { 1 } else { (most / items.len()).max(1) };
    let wanted = if at.is_some() { 1 } else { each * items.len() };
    let part = area(cx)?;
    let shape = |m: &MediaItem| {
        let (w, h) = (m.info.width.max(1) as f64, m.info.height.max(1) as f64);
        part.map_or((w, h), |a| (w * (a[2] - a[0]), h * (a[3] - a[1])))
    };
    let (w, h) = shape(items[0]);
    let side = pictures::longest(cx.args.int("size"));
    let room = pictures::plan(wanted, w.round() as usize, h.round() as usize, side).cell;
    // A part of a picture is read larger, so that it stays sharp. A sheet may turn out to hold fewer and larger pictures.
    let zoom = part.map_or(1.0, |a| 1.0 / (a[2] - a[0]).max(a[3] - a[1])).min(4.0);
    let size = if wanted == 1 { 1024.0 } else { (room.0.max(room.1) as f64 * 1.4).clamp(320.0, 768.0) } * zoom;
    let size = (size as usize, size as usize);

    let mut seen: Vec<(&MediaItem, Sight, vv_frame::Frame)> = vec![];
    let mut missing: Vec<Value> = vec![];
    for (i, m) in items.iter().enumerate() {
        let tell = |x: f64, note: &str| cx.progress((i as f64 + x) / items.len() as f64, note);
        match look(cx, m, at, each, size, &tell) {
            Ok(list) => seen.extend(list.into_iter().map(|(s, f)| (&***m, s, f))),
            Err(e) if several && !cx.cancelled() => missing.push(json!({ "media": m.id, "name": m.name, "reason": e })),
            Err(e) => return Err(e.into()),
        }
    }
    if seen.is_empty() {
        return Err("No picture of these files could be read.".into());
    }
    let grids: Vec<Grid> = items.iter().map(|m| shape(m)).map(|(w, h)| Grid::of(w, h)).collect();
    if cx.args.get("cells").is_some() && grids.iter().any(|g| *g != grids[0]) {
        return Err("These files have different shapes, so the squares are not the same. Point at a place in one file at a time.".into());
    }
    let whole = part.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let place = pointed(cx, grids[0], whole)?;
    let (w, h) = shape(items[0]);
    let plan = pictures::plan(seen.len(), w.round() as usize, h.round() as usize, side);
    let (mut list, mut tiles) = (vec![], vec![]);
    for (i, (m, s, f)) in seen.into_iter().enumerate() {
        let f = part.map_or_else(|| f.clone(), |a| pictures::part(&f, a));
        // The squares are drawn at the size at which the picture is shown. A small part is shown larger than it is.
        let k = (plan.cell.0 as f64 / f.width() as f64).min(plan.cell.1 as f64 / f.height() as f64).min(if part.is_some() { 4.0 } else { 1.0 });
        let mut f = f.resized(((f.width() as f64 * k).round() as usize).max(1), ((f.height() as f64 * k).round() as usize).max(1));
        if cx.args.is("grid") {
            let (w, h) = shape(m);
            Grid::of(w, h).draw(&mut f);
        }
        if let Some((here, _)) = place {
            pictures::outline(&mut f, here);
        }
        let mut v = json!({ "picture": i + 1, "media": m.id, "name": m.name });
        let mut head = (i + 1).to_string();
        if m.kind == MediaKind::Video {
            head.push_str(&format!("   {}", clock(s.at)));
            v["seconds"] = round(s.at).into();
            if s.end > s.start {
                v["from"] = round(s.start).into();
                v["to"] = round(s.end).into();
            }
            if !s.also.is_empty() {
                v["also"] = json!(s.also.iter().take(20).map(|a| a.map(round)).collect::<Vec<_>>());
            }
        }
        list.push(v);
        tiles.push(Tile { frame: f, head, name: m.name.clone() });
    }
    // One moment has nothing beside it to be told apart from.
    if at.is_some() || wanted == 1 && items[0].kind == MediaKind::Image {
        tiles[0].head = tiles[0].head.split_once("   ").map_or(String::new(), |t| t.1.into());
    }
    let picture = pictures::jpeg(&pictures::tiles(&tiles, &plan))?;
    let mut info = json!({ "pictures": list });
    let words = if at.is_some() {
        "One moment.".to_string()
    } else {
        let shots = if several { format!("{} pictures of {} files", tiles.len(), items.len()) } else { format!("{} different shots of this file", tiles.len()) };
        if wanted == 1 { "One picture of this file.".into() } else if tiles.len() == 1 { "It looks the same from beginning to end, so one picture shows it.".into() } else { format!("{shots}, in rows from left to right. Shots that look the same are shown once, with their other places under also.") }
    };
    if cx.args.is("grid") {
        info["grid"] = about_grid(grids[0]);
    }
    if let Some((_, a)) = place {
        let mut v = fractions(a);
        v["area"] = json!(a.map(|v| (v * 1e4).round() / 1e4));
        info["place"] = v;
    }
    if !missing.is_empty() {
        info["not_read"] = missing.into();
    }
    if sounds > 0 {
        info["sound_files"] = sounds.into();
    }
    if left_out > 0 {
        info["files_left_out"] = left_out.into();
    }
    Ok(ToolResult { content: vec![picture, Content::Text(words)], structured: Some(info), is_error: false, ..Default::default() })
}

/// The pictures of one file: one moment, or one for each different shot.
fn look(cx: &Cx, m: &MediaItem, at: Option<f64>, most: usize, size: (usize, usize), tell: vv_ai::Progress) -> Result<Vec<(Sight, vv_frame::Frame)>, String> {
    let path = Path::new(&m.path);
    let still = |t: f64| Sight { at: t, start: t, end: t, also: vec![] };
    if m.kind == MediaKind::Image {
        let f = vv_media::read_image(path, Some(size), ColorMode::Rec709).map_err(|e| e.to_string())?;
        return Ok(vec![(still(0.0), f)]);
    }
    if let Some(t) = at {
        let mut r = vv_media::VideoReader::open(path, Default::default()).map_err(|e| e.to_string())?;
        let f = r.frame(t, Some(size), ColorMode::Rec709).map_err(|e| e.to_string())?;
        return Ok(vec![(still(t), (*f).clone())]);
    }
    let shots = m.analysis.as_ref().map_or(&[][..], |a| &a.shots);
    let long = m.info.duration;
    let range = (cx.args.get("from").is_some() || cx.args.get("to").is_some()).then(|| {
        let a = cx.args.num("from").unwrap_or(0.0).clamp(0.0, long);
        [a, cx.args.num("to").unwrap_or(long).clamp(a, long)]
    });
    let list = vv_ai::shots::overview(path, shots, range, most, size, tell).map_err(|e| e.to_string())?;
    Ok(list.into_iter().map(|(s, f)| (s, (*f).clone())).collect())
}

pub fn clock(t: f64) -> String {
    let m = (t / 60.0).floor();
    format!("{}:{:04.1}", m as i64, t - m * 60.0)
}
