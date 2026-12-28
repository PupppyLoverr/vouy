use crate::args::round;
use crate::{Cx, Kind, Out, Stop, ToolDef, said};
use serde_json::{Value, json};
use vv_core::captions::LineRules;
use vv_core::edit::CaptionLine;
use vv_core::query::SpokenWord;
use vv_core::{Command, Id, Sequence, TrackKind, TrackRole};

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "words_get",
            title: "Read what is said",
            about: "The words heard in the timeline, with numbers, times and speakers. The media must be transcribed.",
            kind: Kind::Read,
            args: &[("sequence?", "id", ""), ("from?", "time", ""), ("to?", "time", ""), ("style?", "text|words", "text (default): numbered sentences. words: every word with times.")],
            run: words_get,
        },
        ToolDef {
            name: "words_cut",
            title: "Cut words",
            about: "Removes spoken words and closes the gaps, with short crossfades. Name them as text, or by number with the revision of that words_get. All cuts in one call.",
            kind: Kind::Edit,
            args: &[
                ("sequence?", "id", ""),
                ("text?", "text or texts", "As heard, once between from and to."),
                ("from?", "time", ""),
                ("to?", "time", ""),
                ("words?", r#"[{"type":"integer","minimum":0}]"#, "Numbers of words."),
                ("ranges?", r#"[{"type":"array","items":{"type":"integer","minimum":0},"minItems":2,"maxItems":2}]"#, "First and last number, both included."),
                ("apply?", "flag", "False returns a plan."),
            ],
            run: words_cut,
        },
        ToolDef {
            name: "words_move",
            title: "Move words",
            about: "Moves a spoken passage, by text and before_text, or by number with the revision of that words_get.",
            kind: Kind::Edit,
            args: &[
                ("sequence?", "id", ""),
                ("text?", "text", "The passage as it is heard."),
                ("from?", "time", "With to: where text is heard, if more than once."),
                ("to?", "time", ""),
                ("before_text?", "text", "The words it comes before."),
                ("first?", "integer", "Number of its first word."),
                ("last?", "integer", "Included."),
                ("before?", "integer", "Number of the word it comes before."),
                ("apply?", "flag", ""),
            ],
            run: words_move,
        },
        ToolDef {
            name: "speech_clean",
            title: "Clean up speech",
            about: "Cuts out pauses, filler words (um, uh, you know) and repeated takes. Answers with every cut and its reason.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", ""), ("silences?", "flag", "Default true."), ("fillers?", "flag", "Default true. Needs a transcript."), ("retakes?", "flag", "Keeps the last take of a repeated sentence. Default false."), ("min_pause?", "number", "Seconds. Shorter pauses stay."), ("apply?", "flag", "")],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let mut o = vv_ai::planners::CleanSpeech::default();
                o.silences = cx.args.flag("silences").unwrap_or(o.silences);
                o.fillers = cx.args.flag("fillers").unwrap_or(o.fillers);
                o.retakes = cx.args.flag("retakes").unwrap_or(o.retakes);
                if let Some(x) = cx.args.num("min_pause") {
                    o.rules.min_silence = x.clamp(0.05, 30.0);
                }
                cx.progress(0.1, "Listening for pauses");
                cx.offer(vv_ai::planners::clean_speech(&p, s.id, &o, cx.session().toolbox())?)
            },
        },
        ToolDef {
            name: "captions_make",
            title: "Make captions",
            about: "Makes a caption track from what is said, timed by word. social: short lines with the spoken word lit. lines: your own, such as a translation.",
            kind: Kind::Edit,
            args: &[
                ("sequence?", "id", ""),
                ("style?", "standard|social", "Default standard."),
                ("look?", "map", "Settings of catalog generators kind caption."),
                ("lines?", r#"[{"type":"object","properties":{"start":{"type":["number","string"]},"end":{"type":["number","string"]},"text":{"type":"string"}},"required":["start","end","text"]}]"#, "Your own lines."),
                ("max_chars?", "integer", ""),
                ("max_words?", "integer", ""),
                ("track?", "id", "Caption track to replace."),
                ("name?", "text", "Such as the language."),
            ],
            run: captions_make,
        },
        ToolDef {
            name: "captions_get",
            title: "Read captions",
            about: "Lines of the caption tracks with id, time and text, to translate or correct them. Read a long film in stretches.",
            kind: Kind::Read,
            args: &[("sequence?", "id", ""), ("track?", "id", ""), ("from?", "time", ""), ("to?", "time", "")],
            run: |cx| {
                let (p, revision) = cx.now();
                let s = cx.sequence(&p)?;
                let clock = cx.clock(s);
                let (from, to) = (cx.time(s, "from")?.unwrap_or(0), cx.time(s, "to")?.unwrap_or(i64::MAX));
                let tracks: Vec<Value> = s
                    .tracks_of(TrackKind::Caption)
                    .filter(|t| cx.args.maybe_id("track").is_none_or(|id| id == t.id))
                    .map(|t| {
                        let lines: Vec<Value> = t.clips.iter().filter(|c| c.end() > from && c.start < to).map(|c| json!({ "id": c.id, "start": clock.seconds(c.start), "end": clock.seconds(c.end()), "text": c.params.get("text").map(|p| p.value.text()) })).collect();
                        json!({ "track": t.id, "name": t.name, "count": t.clips.len(), "lines": lines })
                    })
                    .collect();
                said(json!({ "tracks": tracks, "revision": revision }))
            },
        },
        ToolDef {
            name: "captions_edit",
            title: "Correct captions",
            about: "Changes the text of caption lines and keeps their timing.",
            kind: Kind::Edit,
            args: &[("lines", r#"[{"type":"object","properties":{"id":{"type":"integer"},"text":{"type":"string"}},"required":["id","text"]}]"#, "")],
            run: |cx| {
                let mut d = cx.draft()?;
                for l in cx.args.list("lines") {
                    d.run(Command::SetCaptionText { clip: l["id"].as_u64().unwrap_or(0), text: l["text"].as_str().unwrap_or("").into() })?;
                }
                cx.finish("Correct captions", d, json!({}))
            },
        },
        ToolDef {
            name: "captions_file",
            title: "Read or write a caption file",
            about: "Imports captions from an .srt, .vtt or .ass file, or writes them to one.",
            kind: Kind::Work,
            args: &[("action", "import|export", ""), ("path", "text", ""), ("sequence?", "id", ""), ("track?", "id", "For export. Default is the first caption track.")],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let path = cx.args.need_text("path")?;
                if cx.args.text("action") == Some("import") {
                    cx.still_wanted()?;
                    let o = cx.session().import_captions(cx.who, s.id, &cx.read_path(path)?)?;
                    let p = cx.project();
                    // A new track, or the one that was there and got the lines.
                    let to = cx.sequence(&p)?.tracks_of(TrackKind::Caption).find(|t| o.created.contains(&t.id) || t.clips.iter().any(|c| o.created.contains(&c.id)));
                    return said(json!({ "track": to.map(|t| t.id), "lines": to.map_or(0, |t| t.clips.len()) }));
                }
                let track = match cx.args.maybe_id("track") {
                    Some(t) => t,
                    None => s.tracks_of(TrackKind::Caption).next().map(|t| t.id).ok_or("There is no caption track yet. Use captions_make.")?,
                };
                let path = cx.write_path(path, "Write captions", true)?;
                cx.session().export_captions(s.id, track, &path)?;
                said(json!({ "path": path }))
            },
        },
    ]
}

fn words_get(cx: &Cx) -> Out {
    let (p, revision) = cx.now();
    let s = cx.sequence(&p)?;
    let all = vv_core::query::spoken_words(&p, s);
    // Music is not missed. Films and files on a track for voices are.
    let mut need: Vec<Value> = vec![];
    for (t, c) in s.clips() {
        if let vv_core::Content::Media { media } = &c.content
            && let Some(m) = p.media(*media)
            && m.info.has_audio
            && m.transcript.is_none()
            && (all.is_empty() || m.kind != vv_core::MediaKind::Audio || t.group() == TrackRole::Voice)
            && !need.iter().any(|n| n["media"] == m.id)
        {
            need.push(json!({ "media": m.id, "name": m.name }));
        }
    }
    let missing = need.len();
    need.truncate(20);
    if all.is_empty() {
        return said(json!({ "count": 0, "not_transcribed": need, "revision": revision, "next": "Use media_transcribe on the media with speech." }));
    }
    cx.app.remember_words(cx.who, s.id, revision, numbering(&all));
    let (a, b) = (cx.time(s, "from")?.unwrap_or(0), cx.time(s, "to")?.unwrap_or(i64::MAX));
    let some: Vec<(usize, &vv_core::query::SpokenWord)> = all.iter().enumerate().filter(|(_, w)| w.end > a && w.start < b).collect();
    let mut v = json!({ "revision": revision, "count": all.len() });
    if some.len() < all.len() {
        v["outside_the_stretch"] = (all.len() - some.len()).into();
    }
    if missing > 0 {
        v["not_transcribed"] = json!(need);
        v["note"] = format!("{missing} file{} in this film {} no transcript, so what is said there is not in this list. Use media_transcribe.", if missing == 1 { "" } else { "s" }, if missing == 1 { "has" } else { "have" }).into();
    }
    if cx.args.text("style") == Some("words") {
        v["columns"] = json!(["index", "start", "end", "text"]);
        v["words"] = some.iter().map(|(i, w)| json!([i, round(w.start_seconds), round(w.end_seconds), w.text])).collect();
        return said(v);
    }
    let mut lines: Vec<Value> = vec![];
    let mut from = 0;
    for i in 0..some.len() {
        let (_, w) = some[i];
        let ends = i + 1 == some.len() || w.text.trim_end().ends_with(['.', '!', '?', '…', '。', '！', '？', '؟', '۔', '।', '॥']) || some[i + 1].1.start_seconds - w.end_seconds > 0.8 || some[i + 1].1.speaker != w.speaker || i - from > 40;
        if ends {
            let part = &some[from..=i];
            let mut v = json!({ "words": [part[0].0, w_index(part)], "start": round(part[0].1.start_seconds), "end": round(w.end_seconds), "text": part.iter().map(|x| x.1.text.as_str()).collect::<Vec<_>>().join(" ") });
            if !w.speaker.is_empty() {
                v["speaker"] = w.speaker.clone().into();
            }
            lines.push(v);
            from = i + 1;
        }
    }
    v["lines"] = lines.into();
    said(v)
}

/// Names the order of the words: as long as it is the same, a number means the same word.
fn numbering(all: &[SpokenWord]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    for w in all {
        (w.media, w.index, &w.text).hash(&mut h);
    }
    h.finish()
}

/// Numbers of words are good for the reading they come from. An old list would name other words, so it is refused.
fn check_numbers(cx: &Cx, s: &Sequence, all: &[SpokenWord]) -> Result<(), Stop> {
    let again = "Call words_get again and use its numbers and its revision, or give the words themselves as text.";
    let Some(r) = cx.args.int("revision") else {
        return Err("Numbers of words need the revision of the words_get answer they come from. Nothing was changed. Pass that revision, or give the words themselves as text.".into());
    };
    match cx.app.words_as_read(cx.who, s.id, r as u64) {
        Some(read) if read == numbering(all) => Ok(()),
        Some(_) => Err(format!("The words of the film changed after you read them at revision {r}, so these numbers can mean other words now. Nothing was changed. {again}").into()),
        // A person at the command line reads in one run of the program and cuts in the next.
        None if cx.who == crate::PERSON && r as u64 == cx.session().revision() => Ok(()),
        None => Err(format!("You have not read the words at revision {r}. Nothing was changed. {again}").into()),
    }
}

fn plain(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The words that say `text`, wherever they are heard between `from` and `to`. Capitals and punctuation do not count.
fn heard(all: &[SpokenWord], text: &str, from: i64, to: i64) -> Vec<std::ops::Range<usize>> {
    let want = plain(text);
    let parts: Vec<String> = all.iter().map(|w| plain(&w.text)).collect();
    let mut found: Vec<std::ops::Range<usize>> = vec![];
    for i in 0..all.len() {
        if want.is_empty() || parts[i].is_empty() || all[i].start < from || found.last().is_some_and(|r| i < r.end) {
            continue;
        }
        let mut rest = want.as_str();
        for j in i..all.len() {
            let Some(left) = rest.strip_prefix(parts[j].as_str()) else { break };
            rest = left;
            if rest.is_empty() {
                if all[j].end <= to {
                    found.push(i..j + 1);
                }
                break;
            }
        }
    }
    found
}

/// The one place where a passage is heard, or why it is not clear which one is meant.
fn passage(cx: &Cx, s: &Sequence, all: &[SpokenWord], text: &str, anywhere: bool) -> Result<std::ops::Range<usize>, Stop> {
    let (from, to) = if anywhere { (0, i64::MAX) } else { (cx.time(s, "from")?.unwrap_or(0), cx.time(s, "to")?.unwrap_or(i64::MAX)) };
    let found = heard(all, text, from, to);
    let shown = crate::describe::clip_text(text, 80);
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!("'{shown}' is not heard in this film{}. Nothing was changed. Use words_get to see how the words are written.", if from > 0 || to < i64::MAX { " between these times" } else { "" }).into()),
        many => {
            let at: Vec<String> = many.iter().take(12).map(|r| format!("{}", round(all[r.start].start_seconds))).collect();
            Err(format!("'{shown}' is heard {} times, at {}{} s. Nothing was changed. Give more of the words around it{}.", many.len(), at.join(", "), if many.len() > 12 { " and later" } else { "" }, if anywhere { "" } else { ", or from and to for the one you mean" }).into())
        }
    }
}

/// True when the picked words say what the texts say, so that the numbers need no other proof.
fn says(all: &[SpokenWord], picked: &[usize], texts: &[String]) -> bool {
    picked.iter().filter_map(|i| all.get(*i)).map(|w| plain(&w.text)).collect::<String>() == texts.iter().map(|t| plain(t)).collect::<String>()
}

fn words_cut(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let all = vv_core::query::spoken_words(&p, s);
    let texts = cx.args.texts("text");
    let mut picked: Vec<usize> = cx.args.list("words").iter().filter_map(|v| v.as_u64().map(|n| n as usize)).collect();
    for r in cx.args.read::<Vec<[usize; 2]>>("ranges")?.unwrap_or_default() {
        // A wrong number is refused by the planner. It need not be counted up to.
        picked.extend(r[0]..=r[1].max(r[0]).min(all.len().max(r[0])));
    }
    picked.sort_unstable();
    picked.dedup();
    if picked.is_empty() {
        for t in &texts {
            picked.extend(passage(cx, s, &all, t, false)?);
        }
        if picked.is_empty() {
            return Err("Say which words: text, or words or ranges with the revision of words_get.".into());
        }
    } else if texts.is_empty() {
        check_numbers(cx, s, &all)?;
    } else if !says(&all, &picked, &texts) {
        let there: Vec<&str> = picked.iter().filter_map(|i| all.get(*i)).map(|w| w.text.as_str()).collect();
        return Err(format!("These numbers say '{}' and not the text you gave. Nothing was changed. Leave the numbers out to cut the words by their text, or call words_get again.", crate::describe::clip_text(&there.join(" "), 200)).into());
    }
    let r = cx.offer(vv_ai::planners::delete_words(&p, s.id, &picked)?)?;
    Ok(renumbered(r))
}

fn words_move(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let all = vv_core::query::spoken_words(&p, s);
    let n = |k: &str| cx.args.int(k).filter(|n| *n >= 0).map(|n| n as usize);
    let numbers = n("first").zip(n("last")).map(|(a, b)| a..b.max(a).min(all.len()) + 1);
    let mut open = false;
    let what = match (cx.args.text("text"), numbers) {
        (Some(t), Some(r)) if says(&all, &r.clone().collect::<Vec<_>>(), &[t.to_string()]) => r,
        (Some(_), Some(_)) => return Err("These numbers do not say the text you gave. Nothing was changed. Leave the numbers out to find the words by their text, or call words_get again.".into()),
        (Some(t), None) => passage(cx, s, &all, t, false)?,
        (None, Some(r)) => {
            open = true;
            r
        }
        (None, None) => return Err("Say what to move: text, or first and last with the revision of words_get.".into()),
    };
    let to = match (cx.args.text("before_text"), n("before")) {
        (Some(t), _) => passage(cx, s, &all, t, true)?.start,
        (None, Some(to)) => {
            open = true;
            to
        }
        (None, None) => return Err("Say where to: before_text, or before with the revision of words_get.".into()),
    };
    if open {
        check_numbers(cx, s, &all)?;
    }
    let r = cx.offer(vv_ai::planners::move_words(&p, s.id, what, to)?)?;
    Ok(renumbered(r))
}

/// After a cut the numbers of an earlier reading mean other words.
fn renumbered(mut r: vv_mcp::ToolResult) -> vv_mcp::ToolResult {
    if let Some(v) = r.structured.as_mut().filter(|v| v["applied"] == true) {
        v["next"] = "The numbers of the words changed with this. Give the next words as text, or call words_get for new numbers.".into();
    }
    r
}

fn w_index(part: &[(usize, &vv_core::query::SpokenWord)]) -> usize {
    part.last().map_or(0, |x| x.0)
}

fn captions_make(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let clock = cx.clock(s);
    let own = cx.args.list("lines");
    let social = cx.args.text("style") == Some("social");
    let lines: Vec<CaptionLine> = if own.is_empty() {
        let mut rules = if social { LineRules::social() } else { LineRules::default() };
        if let Some(n) = cx.args.int("max_chars") {
            rules.max_chars = n.clamp(4, 200) as usize;
        }
        if let Some(n) = cx.args.int("max_words") {
            rules.max_words = n.clamp(1, 40) as usize;
        }
        vv_core::query::caption_lines(&p, s, &rules)
    } else {
        own.iter()
            .map(|l| {
                let (a, b) = (clock.frames(&l["start"])?, clock.frames(&l["end"])?);
                Ok(CaptionLine { start: a, duration: (b - a).max(1), text: l["text"].as_str().unwrap_or("").into(), words: vec![] })
            })
            .collect::<Result<_, Stop>>()?
    };
    if lines.is_empty() {
        return Err("No speech was found in the timeline. Transcribe the media first with media_transcribe, or give lines.".into());
    }
    let mut style = vv_core::captions::style(social);
    style.extend(cx.params("look")?);
    let n = lines.len();
    let mut d = cx.draft()?;
    let track: Id = d.run(Command::SetCaptions { sequence: s.id, track: cx.args.maybe_id("track"), name: cx.args.text("name").map(String::from), lines, style })?.first();
    let first = d.project().sequence(s.id).and_then(|s| s.track(track).or_else(|| s.tracks_of(TrackKind::Caption).next())).map(|t| t.id);
    cx.finish("Make captions", d, json!({ "track": first, "lines": n }))
}
