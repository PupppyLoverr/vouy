//! Answers about the film and the program, places in the speech, and wishes that name a feeling instead of an edit.

use super::edits::{ask, say};
use super::names;
use super::scope::{Did, Talk};
use super::words::{Kind, Phrase, Tok, raw};
use crate::Result;
use crate::planners;
use crate::planners::kit::{clock, place, plural};
use crate::planners::listen::music_clips;
use crate::planners::look::LOOKS;
use crate::planners::talk::list;
use crate::planners::text::{is_stop, sentences, shorten, stem, words_of};
use vv_core::*;

/// "Which transitions do you have?", "what does the glow effect do?", "what is in this project?"
pub(super) fn about(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let asks = p.has("which|what|list|show me all|show me the|name all|how many different");
    if asks && p.has("are there|there are|do you have|do you know|can i use|can i choose|can i add|available|exist|list|show me all|name all|to choose from") && !p.has("in this project|in the project|on the timeline|in this film|in the film|clips|files") {
        let all = |v: &[registry::Def]| v.iter().map(|d| d.name.to_lowercase()).collect::<Vec<_>>();
        let (what, names, example): (&str, Vec<String>, &str) = if p.has("transition|transitions") {
            ("transitions", all(&registry::TRANSITIONS), "Add a whip pan between all clips")
        } else if p.has("look|looks|filter|filters|grade|grades|color grades|style|styles") {
            ("looks", LOOKS.iter().map(|l| l.name.to_lowercase()).collect(), "Make it look cinematic")
        } else if p.has("sound effect|sound effects|audio effect|audio effects|voice effects") {
            ("effects for sound", all(&registry::AUDIO_EFFECTS), "Add reverb to the voice")
        } else if p.has("effect|effects") {
            ("effects", all(&registry::EFFECTS), "Add film grain")
        } else if p.has("font|fonts") {
            ("fonts", registry::FONTS.iter().map(|f| f.to_string()).collect(), "Set the title in Anton")
        } else if p.has("text animation|text animations|title animation|title animations|animation|animations") {
            ("text animations", registry::TEXT_ANIMATIONS.iter().filter(|a| **a != "none").map(|a| a.replace('_', " ")).collect(), "Make the title bounce in")
        } else if p.has("background|backgrounds|shape|shapes|generator|generators|particles") {
            ("shapes, backgrounds and particles", all(&registry::GENERATORS), "Add confetti at the end")
        } else if p.has("music|mood|moods|songs") {
            ("kinds of music", ["cinematic", "emotional", "uplifting", "tense", "calm", "electronic", "lofi", "corporate", "playful", "trailer"].map(String::from).to_vec(), "Add calm music")
        } else {
            return Ok(None);
        };
        return Ok(say(format!("There are {} {what}: {}. Say for example '{example}'.", names.len(), list(&names))));
    }
    if p.has("what does|what is a|what is an|what is the|explain|what do|meaning of") && !p.has("frame rate|resolution|length|duration|size|wrong|problem|format|aspect ratio") {
        let found = [names::effects(p), names::transitions(p), names::sound_effects(p), names::generators(p)].into_iter().flatten().next();
        if let Some(n) = found {
            let d = registry::effect(n.kind).or_else(|| registry::transition(n.kind)).or_else(|| registry::audio_effect(n.kind)).or_else(|| registry::generator(n.kind));
            if let Some(d) = d.filter(|d| !d.about.is_empty()) {
                return Ok(say(format!("{}: {}", d.name, d.about)));
            }
        }
    }
    if (p.has("how do i|how can i|how to|how would i|where do i|where can i") || p.has("where is the|where are the") && p.has("panel|button|menu|settings|setting|option|options|tool|tools|tab|window")) && !p.has("export|render|undo") {
        const TOPICS: &[(&str, &str)] = &[
            ("transition|transitions|dissolve", "Add a cross dissolve between all clips"),
            ("caption|captions|subtitles|subtitle", "Add captions"),
            ("title|titles|text|words", "Add a title saying \"The Coast\" at the start"),
            ("music|song", "Add calm piano music"),
            ("slow motion|speed|slower|faster", "Play this clip at half speed"),
            ("split|cut|blade|razor", "Split this clip in half"),
            ("trim|shorten", "Trim 2 seconds from the end of this clip"),
            ("zoom", "Zoom in slowly on the first clip"),
            ("color|colors|grade", "Make it warmer"),
            ("silence|silences|filler|fillers|pauses", "Remove the silences and filler words"),
            ("vertical|format|size|tiktok", "Make it vertical for TikTok"),
            ("noise|hum|hiss", "Remove the background noise"),
        ];
        // Otherwise the example that shares the most words with the question.
        let mine: Vec<String> = p.toks.iter().filter(|k| !is_stop(&k.low) && !k.is("add|make|put|do|get|use|set|clip|film|video|change")).map(|k| k.w.clone()).collect();
        let score = |e: &str| words_of(e).iter().filter(|w| mine.contains(&stem(w))).count();
        let topic = TOPICS.iter().find(|x| p.has(x.0)).map(|x| x.1);
        let best = topic.or_else(|| super::examples().iter().rev().max_by_key(|e| score(e)).filter(|e| score(e) > 0).copied()).or(Some("Remove the silences and add captions"));
        return Ok(best.and_then(|e| say(format!("Ask me here in your own words, for example: '{e}'. You see every step before anything changes."))));
    }
    if p.has("what is in|what is on|whats in|what do we have|what do i have|show me the files|list the files|list the clips|list all clips|which clips|which files|describe the") && p.has("project|timeline|film|browser|files|clips|movie|video") && !p.has("add|make|description") {
        let media = &t.d.project.media;
        let s = t.seq()?;
        let count = |k: MediaKind| media.iter().filter(|m| m.kind == k).count();
        let mut kinds = vec![];
        for (k, one, many) in [(MediaKind::Video, "video", "videos"), (MediaKind::Image, "picture", "pictures"), (MediaKind::Audio, "sound file", "sound files")] {
            if count(k) > 0 {
                kinds.push(plural(count(k), one, many));
            }
        }
        if media.is_empty() {
            return Ok(say("The project is empty. Import some files first."));
        }
        let mut text = format!("The project has {}.", list(&kinds));
        let names: Vec<String> = t.main().iter().take(12).enumerate().map(|(i, c)| format!("{}. {} at {}", i + 1, if c.name.is_empty() { "clip" } else { &c.name }, place(s.settings.rate, c.start))).collect();
        if names.is_empty() {
            text.push_str(" The timeline is empty.");
        } else {
            text.push_str(&format!(" The timeline is {} long:\n{}", clock(s.settings.rate.seconds(s.duration())), names.join("\n")));
            if t.main().len() > names.len() {
                text.push_str(&format!("\nAnd {} more.", t.main().len() - names.len()));
            }
        }
        return Ok(say(text));
    }
    if p.has("what is happening|what happens|what is at|what do we see|what can we see|what is shown|what is said|who is talking|who is speaking|what is she saying|what is he saying|describe") && (p.toks.iter().any(|k| matches!(k.kind, Kind::Clock(_))) || p.has("here|now")) && !p.has("cut|add|switch") {
        let s = t.seq()?;
        let rate = s.settings.rate;
        let f = t.point(p).unwrap_or(t.focus.playhead);
        let Some((i, c)) = t.main().into_iter().enumerate().find(|c| c.1.contains(f)) else { return Ok(say(format!("There is no clip at {}.", place(rate, f)))) };
        let mut text = format!("At {}: '{}', clip {} of the timeline, from {} to {}.", place(rate, f), c.name, i + 1, place(rate, c.start), place(rate, c.end()));
        let now = rate.seconds(f);
        let words = query::spoken_words(&t.d.project, &s);
        let lines = sentences(&words.iter().map(|w| (w.start_seconds, w.end_seconds, w.text.as_str(), w.speaker.as_str())).collect::<Vec<_>>(), 0.7);
        if let Some(l) = lines.into_iter().find(|l| words[l.start].start_seconds <= now + 0.2 && words[l.end - 1].end_seconds >= now - 0.2) {
            let who = if words[l.start].speaker.is_empty() { "Somebody".to_string() } else { words[l.start].speaker.clone() };
            text.push_str(&format!(" {who} says: \"{}\"", shorten(&words[l].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" "), 120)));
        }
        return Ok(say(text));
    }
    if p.has("is there|are there|do we have|do i have|does it have|has it got") && p.toks.len() < 12 {
        let s = t.seq()?;
        let (what, n) = if p.has("music|song") {
            ("music", music_clips(&t.d.project, &s).len())
        } else if p.has("caption|captions|subtitles") {
            ("captions", s.tracks_of(TrackKind::Caption).map(|x| x.clips.len()).sum())
        } else if p.has("title|titles") {
            ("titles", s.clips().filter(|(_, c)| super::scope::is_text(c)).count())
        } else {
            return Ok(None);
        };
        return Ok(say(if n == 0 { format!("No, there is no {what} on this timeline yet.") } else { format!("Yes, {} with {what} on this timeline.", plural(n, "clip", "clips")) }));
    }
    Ok(None)
}

/// "Where does she talk about the storm?"
pub(super) fn find_said(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let looks = p.has("find|where|when does|when do|when did|search|locate|show me|look for") && p.has("say|says|said|talk|talks|talking|mention|mentions|mentioned|part about|speak|speaks|word|words|sentence|quote");
    if !looks || p.has("cut|remove|delete|take out|get rid of|bleep|censor|mute|add|move|make|keep|best|filler|shorts|clips") {
        return Ok(None);
    }
    let s = t.seq()?;
    let all = query::spoken_words(&t.d.project, &s);
    if all.is_empty() {
        return Ok(say("There are no words on this timeline yet. Transcribe the clips first, then ask again."));
    }
    let after = p.find("about|mention|mentions|mentioned|say|says|said|word|words|sentence|quote").map_or(0, |r| r.end);
    let text = p.quotes().first().map_or_else(|| raw(&p.toks[after..].iter().filter(|k| !k.is("the|a|word|words|about")).cloned().collect::<Vec<Tok>>()), |q| q.to_string());
    let want: Vec<String> = words_of(&text).iter().filter(|w| !is_stop(w)).map(|w| stem(w)).collect();
    if want.is_empty() {
        return Ok(ask("Which words should I look for?", &["Remove the silences", "Add captions"]));
    }
    let lines = sentences(&all.iter().map(|w| (w.start_seconds, w.end_seconds, w.text.as_str(), w.speaker.as_str())).collect::<Vec<_>>(), 0.7);
    let least = want.len().div_ceil(2);
    let hits: Vec<_> = lines
        .into_iter()
        .filter(|r| {
            let have: Vec<String> = all[r.clone()].iter().flat_map(|w| words_of(&w.text)).map(|w| stem(&w)).collect();
            want.iter().filter(|w| have.contains(w)).count() >= least
        })
        .collect();
    if hits.is_empty() {
        return Ok(say(format!("Nobody says '{}' on this timeline.", shorten(&text, 50))));
    }
    let mut out = format!("Found {}.", plural(hits.len(), "place", "places"));
    for r in hits.iter().take(8) {
        let line = all[r.clone()].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
        out.push_str(&format!("\n{}: {}", place(s.settings.rate, s.settings.rate.frames(all[r.start].start_seconds)), shorten(&line, 90)));
    }
    if hits.len() > 8 {
        out.push_str(&format!("\nAnd {} more.", hits.len() - 8));
    }
    Ok(say(out))
}

/// Markers on the best moments of the timeline, without cutting anything.
pub(super) fn mark_best(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("mark|marker|markers|bookmark") || !p.has("best|highlight|highlights|good parts|key moments|interesting|important") || p.has("remove|delete|clear") {
        return Ok(None);
    }
    let s = t.seq()?;
    if s.duration() == 0 {
        return Ok(say("There is nothing on the timeline yet. Add some clips first."));
    }
    let n = p.number().map_or(5, |n| (n as usize).clamp(1, 50));
    let plan = planners::highlights(&t.d.project, s.id, n, [4.0, 25.0], t.tools)?;
    let mut found: Vec<(f64, i64, String, String)> = vec![];
    for x in &plan.steps {
        let mark = x.commands.iter().find_map(|c| if let Command::AddMarker { name, note, .. } = c { Some((name.clone(), note.clone())) } else { None });
        let clip = x.commands.iter().find_map(|c| if let Command::AddClip { clip, .. } = c { Some((clip.src_in, clip.duration.unwrap_or(1))) } else { None });
        if let (Some((name, note)), Some((from, len))) = (mark, clip) {
            found.push((from, len, name.replace("Clip score", "Best moment, score"), note));
        }
    }
    if found.is_empty() {
        return Ok(say("No moment stands out on this timeline. Analyse and transcribe the footage first for better results."));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    t.d.step(format!("Mark {}", plural(found.len(), "moment", "moments")), "Each marker says why. Nothing is cut.", 0.8);
    for (from, len, name, note) in found {
        t.d.run(Command::AddMarker { sequence: s.id, frame: s.settings.rate.frames(from), name, note, color: 3, duration: len })?;
    }
    t.done(&[])
}

/// Wishes without an edit in them. Tried last, and answered with edits that help.
pub(super) fn vague(_: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let on = |w: &str| p.has(w);
    let (text, options): (&str, &[&str]) = if on("podcast") {
        ("A podcast needs clean speech and an even level. Where should it start?", &["Remove the silences and filler words", "Set the loudness to -16 LUFS", "Make the voice clearer"])
    } else if on("more exciting|exciting|more energy|energetic|more dynamic|livelier|more fun|more interesting|less boring|boring|faster paced") {
        ("What would make it more exciting?", &["Cut to the beat", "Replace the music with upbeat music", "Add a whoosh at every cut", "Make the colours pop"])
    } else if on("cut faster|faster cuts|quicker cuts|more cuts|pacing|pace|cuts faster|drags|too slow") {
        ("The pace comes from the length of the clips. What should change?", &["Make all clips shorter", "Cut to the beat", "Remove the silences and filler words"])
    } else if on("slower cuts|cuts slower|longer cuts|cut slower") {
        ("Longer clips make the cuts slower. What should change?", &["Make all clips longer", "Make all transitions 2 seconds long"])
    } else if on("calmer|more relaxed|more peaceful|quieter mood|more gentle") {
        ("What would make it calmer?", &["Replace the music with calm music", "Add a cross dissolve between all clips", "Make it less saturated", "Zoom in slowly on this clip"])
    } else if on("ending|the end|outro") && on("better|nicer|boring|abrupt|improve|weak|sudden") {
        ("What should the ending get?", &["Fade out at the end", "Add an end card saying \"Thanks for watching\"", "Fade the music out over the last 5 seconds"])
    } else if on("intro|beginning|opening|start") && on("better|nicer|boring|improve|weak|stronger|slow") {
        ("What should the opening get?", &["Add a title saying \"My film\" at the start", "Remove the first 5 seconds", "Zoom in slowly on the first clip"])
    } else if on("smooth|smoother|soften|softer|less harsh|seamless|invisible") && on("cut|cuts|edits") {
        ("How should the cuts get smoother?", &["Add a cross dissolve between all clips", "Hide the jump cuts", "Fade the sound at every cut"])
    } else if on("edit this for me|edit this|edit it|edit my video|edit the video|make it good|make this good|make it better|make this better|make it nice|make it nicer|improve it|improve this|improve my video|improve my film|polish it|polish this|finish it|what should i do|what would you change|what can i improve|any ideas|suggestions|do something") {
        ("There is a lot that can help. Where should it start?", &["Make it look better", "Remove the silences and filler words", "Add sound design", "Set the loudness to -14 LUFS", "Make a new 1 minute film from my footage"])
    } else if on("sadder|sad|emotional|more emotion|touching|dramatic|more drama|epic|scary|scarier|romantic|happier|happy") && on("make|more|feel|give") {
        ("Mood comes from music, colour and pace. Where should it start?", &["Replace the music with emotional music", "Make it look moody", "Slow down this clip to 50%"])
    } else {
        return Ok(None);
    };
    Ok(ask(text, options))
}
