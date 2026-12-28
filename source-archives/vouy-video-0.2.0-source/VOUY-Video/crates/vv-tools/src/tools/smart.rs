use super::look::missing_asset;
use crate::args::round;
use crate::{Cx, Kind, Out, Stop, ToolDef, said};
use serde_json::json;
use std::sync::Arc;
use vv_ai::assistant::Reply;
use vv_ai::planners::cards::{self, CardBrief};
use vv_ai::planners::{self, Brief};
use vv_ai::{AssetRequest, Focus, Plan};
use vv_core::edit::NewClip;
use vv_core::{Command, Content, Id, Project, TrackKind};
use vv_library::Kind as AssetKind;
use vv_library::recipes::Way;

mod film_check;
mod variants;

pub(super) const APPLY: crate::args::Spec = ("apply?", "flag", "False: a plan for plan_apply.");

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "ask_editor",
            title: "Edit in plain words",
            about: "Gives a request to the editor's own rules, which run here without any AI service, such as \"cut the silences and add captions\" or \"make a 30 second trailer\". It answers with a plan, an answer or a question.",
            kind: Kind::Edit,
            args: &[("request", "text", ""), ("clips?", "ids", "What \"this\" means."), ("time?", "time", "What \"here\" means."), APPLY],
            run: |cx| {
                let p = cx.project();
                let focus = focus(cx, &p)?;
                match vv_ai::assistant::ask_with(&p, &focus, cx.args.need_text("request")?, cx.session().toolbox(), true, &crate::host::own_recipes(&cx.session().folders().data))? {
                    Reply::Plan { plan } => offer_made(cx, plan),
                    Reply::Answer { text } => said(json!({ "applied": false, "answer": text })),
                    Reply::Question { text, options } => said(json!({ "applied": false, "question": text, "try": options })),
                }
            },
        },
        ToolDef {
            name: "film_make",
            title: "Make a first cut",
            about: "Makes a finished film in a new sequence. From footage: the best moments cut to music, with titles, sound design and a grade. Without, or with cards: each sentence of the script is a drawn card in time with the voice.",
            kind: Kind::Edit,
            args: &[
                ("style?", "documentary|trailer|vlog|music_video|social|montage|interview|product", "Default montage."),
                ("seconds?", "number", "Default: 60, as the words need, or as usual for the recipe."),
                ("title?", "text", ""),
                ("script?", "text", "Narration, a paragraph for each idea. For cards: # starts a scene, - a point, 1. a step, > a quote, 'Picture: ...' or 'Map: A, B' before its sentence. For a recipe also 'Headline: ...'."),
                ("cards?", "flag", "Drawn cards although there is footage. Without a script: the scene cards in the papers."),
                ("recipe?", "text", "A kind of film from recipe_list, in place of style."),
                ("language?", "text", "Of the script, such as es. Default: seen from the words."),
                ("voice?", "text", "For cards. Default: the best one installed."),
                ("shapes?", "texts", "For cards: a sequence for each, such as 9:16."),
                ("mood?", "cinematic|emotional|uplifting|tense|calm|electronic|lo_fi|trailer|corporate|playful", ""),
                ("media?", "ids", "Default: all."),
                ("music?", "id", "A media item."),
                ("without?", "texts", "music, sound_design, grade, titles, transitions, voice."),
                ("captions?", "flag", ""),
                ("seed?", "integer", "Another gives another cut."),
                APPLY,
            ],
            run: film_make,
        },
        ToolDef {
            name: "film_check",
            title: "Check the film",
            about: film_check::ABOUT,
            kind: Kind::Read,
            args: film_check::ARGS,
            run: film_check::run,
        },
        ToolDef {
            name: "cut_to_beat",
            title: "Cut to the beat",
            about: "Moves the cuts of the main video track onto beats of the music in the timeline.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", ""), APPLY],
            run: |cx| with_sequence(cx, |p, s| planners::cut_to_beat(p, s, cx.session().toolbox())),
        },
        ToolDef {
            name: "music_duck",
            title: "Lower music under speech",
            about: "Writes volume keyframes so that music steps back while someone speaks.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", ""), ("amount?", "number", "dB, default -12."), APPLY],
            run: |cx| {
                let amount = -cx.args.num("amount").unwrap_or(-12.0).abs();
                with_sequence(cx, |p, s| planners::duck_music(p, s, amount, cx.session().toolbox()))
            },
        },
        ToolDef {
            name: "sound_design",
            title: "Sound design",
            about: "Adds whooshes on transitions, impacts on titles and quiet ambience from the built-in library.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", ""), APPLY],
            run: |cx| with_sequence(cx, |p, s| planners::sound_design(p, s, cx.session().toolbox())),
        },
        ToolDef {
            name: "b_roll",
            title: "Add cutaways",
            about: "Places footage over speech where the words match what a shot shows.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", ""), APPLY],
            run: |cx| with_sequence(cx, |p, s| planners::b_roll(p, s, cx.session().toolbox())),
        },
        ToolDef {
            name: "highlights",
            title: "Find highlights",
            about: "Finds the strongest moments of a long recording and makes one sequence for each.",
            kind: Kind::Edit,
            args: &[("source", "id", "A media item or a sequence."), ("count?", "integer", "Default 3."), ("min_seconds?", "number", "Default 15."), ("max_seconds?", "number", "Default 60."), APPLY],
            run: |cx| {
                let source = cx.args.id("source")?;
                let p = cx.project();
                if p.media(source).is_some() {
                    cx.study(&[source], 0.7)?;
                }
                let p = cx.project();
                let range = [cx.args.num("min_seconds").unwrap_or(15.0), cx.args.num("max_seconds").unwrap_or(60.0)];
                cx.offer(planners::highlights(&p, source, cx.args.int("count").unwrap_or(3).clamp(1, 50) as usize, range, cx.session().toolbox())?)
            },
        },
        ToolDef {
            name: "reframe",
            title: "Reframe for another format",
            about: "Copies a film in other shapes, always from the main film. Keeps people and movement in view and draws titles again.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", ""), ("format?", "vertical|square|portrait|landscape", "Default vertical."), ("formats?", "texts", "Several, such as 9:16 and 4:5."), ("width?", "integer", ""), ("height?", "integer", ""), APPLY, crate::long::ARG],
            run: reframe,
        },
        variants::tool(),
        ToolDef {
            name: "color_match",
            title: "Match colours",
            about: "Adjusts clips so that their light and colour fit a reference clip.",
            kind: Kind::Edit,
            args: &[("reference", "id", "Clip with the right look."), ("clips", "ids", ""), APPLY],
            run: |cx| {
                let p = cx.project();
                cx.offer(planners::match_color(&p, cx.args.id("reference")?, &cx.args.need_ids("clips")?)?)
            },
        },
        ToolDef {
            name: "speakers_switch",
            title: "Switch to who speaks",
            about: "Cuts a multicam clip to the camera of whoever is speaking.",
            kind: Kind::Edit,
            args: &[("clip", "id", ""), APPLY],
            run: |cx| {
                let p = cx.project();
                cx.offer(planners::switch_speakers(&p, cx.args.id("clip")?, cx.session().toolbox())?)
            },
        },
        ToolDef {
            name: "storyboard",
            title: "Plan shots",
            about: "Turns a script or idea into a shot list with sizes, camera moves, lengths and prompts. Footage is suggested only where it shows what a line names, with the reason. place lays the board on the timeline, with a card for each empty shot.",
            kind: Kind::Edit,
            args: &[("script", "text", ""), ("seconds?", "number", "Length, default 60."), ("place?", "flag", "Default false.")],
            run: |cx| {
                let p = cx.project();
                let board = planners::storyboard(&p, cx.args.need_text("script")?, cx.args.num("seconds").unwrap_or(60.0).clamp(1.0, 36000.0));
                // Shots without fitting footage stay empty, and the count says how many.
                let (with_footage, empty) = planners::board_counts(&board);
                if !cx.args.is("place") {
                    return said(json!({ "with_footage": with_footage, "empty": empty, "shots": board }));
                }
                let mut r = cx.offer(planners::storyboard_plan(&p, &focus(cx, &p)?, &board)?)?;
                if let Some(v) = r.structured.as_mut() {
                    v["with_footage"] = with_footage.into();
                    v["empty"] = empty.into();
                    v["shots"] = json!(board);
                }
                Ok(r)
            },
        },
        ToolDef {
            name: "template_use",
            title: "Use a film template",
            about: "Builds a new sequence from a template of library_search with your media and texts, sounds included.",
            kind: Kind::Edit,
            args: &[("id", "text", ""), ("media?", "ids", "In the order they should appear."), ("fields?", "map", "")],
            run: |cx| {
                let id = cx.args.need_text("id")?;
                let mut d = cx.draft()?;
                let cs = vv_library::template(id, d.project(), &cx.args.ids("media"), &cx.args.fields("fields")).ok_or_else(|| missing_asset(id, AssetKind::Template))?;
                for c in cs {
                    d.run(c)?;
                }
                let sounds = template_sounds(cx, &mut d)?;
                let s = d.project().active();
                let mut v = json!({ "sequence": s.id, "name": s.name, "seconds": round(s.settings.rate.seconds(s.duration())), "sounds": sounds });
                if let Some(note) = super::look::still_examples(id, &cx.args.fields("fields")) {
                    v["note"] = json!(note);
                }
                cx.finish("Use template", d, v)
            },
        },
        ToolDef {
            name: "plan_apply",
            title: "Apply a plan",
            about: "Applies a plan from an earlier call, as one undo step. A plan expires when the project changes. Its music is composed now, which takes a while for a long film.",
            kind: Kind::Edit,
            args: &[("plan", "text", "Plan id."), ("keep?", "numbers", "Only these steps, by index.")],
            run: |cx| {
                let id = cx.args.need_text("plan")?;
                let (mut plan, made_for) = cx.app.plan(id).ok_or("That plan is no longer known. Make it again.")?;
                if !crate::same_cut(&cx.project(), &made_for) {
                    return Err("The project changed since this plan was made. Make the plan again.".into());
                }
                let keep: Option<Vec<usize>> = cx.args.read("keep")?;
                if cx.args.is("dry_run") {
                    let kept = plan.steps.iter().enumerate().filter(|(i, s)| s.required || keep.as_ref().is_none_or(|k| k.contains(i)));
                    let after = cx.session().preview(&kept.flat_map(|(_, s)| s.commands.clone()).collect::<Vec<_>>())?;
                    return said(json!({ "applied": false, "seconds": round(after.0.active().settings.rate.seconds(after.0.active().duration())) }));
                }
                if !plan.later.is_empty() {
                    cx.call.long_running("Applying a plan");
                    vv_ai::finish(&cx.project(), &mut plan, keep.as_deref(), cx.session().toolbox(), &|part, note| cx.progress(part * 0.95, note))?;
                }
                let o = cx.session().apply_plan(cx.who, &plan, keep.as_deref())?;
                said(json!({ "applied": true, "created": o.created.len(), "revision": cx.session().revision() }))
            },
        },
        ToolDef {
            name: "model_install",
            title: "Install a model",
            about: "Downloads a speech or voice model once and keeps it on this machine. See catalog models for sizes and licences.",
            kind: Kind::Remote,
            args: &[("id", "text", ""), ("wait?", "flag", "Default true.")],
            run: |cx| {
                let id = cx.args.need_text("id")?;
                let m = vv_ai::models::catalog().iter().find(|m| m.id == id).ok_or_else(|| format!("There is no model '{id}'. There are: {}.", vv_ai::models::catalog().iter().filter(|m| !m.bundled).map(|m| m.id).collect::<Vec<_>>().join(", ")))?;
                if m.bundled || vv_ai::models::installed(&cx.session().folders().models(), id) {
                    return said(json!({ "installed": true }));
                }
                cx.allow(vv_connect::permissions::Scope::Network, &format!("Download {} ({:.0} MB)", m.name, m.megabytes), &format!("From {}. Licence: {}.", m.url, m.license), None)?;
                cx.call.long_running("Downloading a model");
                cx.follow(cx.session().install_model(id))
            },
        },
    ]
}

/// Puts the sounds of a template where its markers ask for them, and counts them. One that cannot be made stays a marker.
fn template_sounds(cx: &Cx, d: &mut crate::Draft) -> Result<usize, Stop> {
    let s = d.project().active();
    let (sequence, rate) = (s.id, s.settings.rate);
    let cues: Vec<(Id, i64, String)> = s.markers.iter().filter(|m| m.name.starts_with("Sound: ")).map(|m| (m.id, m.frame, m.note.clone())).collect();
    if cx.args.is("dry_run") {
        return Ok(cues.len());
    }
    let mut n = 0;
    for (marker, frame, id) in cues {
        let Some(hit) = vv_library::asset(&id).map(|a| rate.frames(a.hit)) else { continue };
        let Ok(m) = cx.session().toolbox().asset(&AssetRequest::Library { id }) else { continue };
        let (start, src_in) = ((frame - hit).max(0), rate.seconds((hit - frame).max(0)));
        let long = rate.frames(m.info.duration - src_in).max(1);
        let media = super::sound::take_in(d, m)?;
        let track = super::timeline::free_track(d, sequence, TrackKind::Audio, start, start + long, 0)?;
        d.run(Command::AddClip { track, clip: Box::new(NewClip { src_in, duration: Some(long), ..NewClip::new(Content::Media { media }, start) }), placement: Default::default() })?;
        d.run(Command::RemoveMarker { id: marker })?;
        n += 1;
    }
    Ok(n)
}

fn focus(cx: &Cx, p: &Project) -> Result<Focus, Stop> {
    let s = p.active();
    Ok(Focus {
        sequence: s.id,
        playhead: cx.time(s, "time")?.unwrap_or_else(|| cx.session().player().state().frame),
        clips: cx.args.ids("clips"),
        media: vec![],
        range: s.mark_in.zip(s.mark_out).map(|(a, b)| [a, b]),
    })
}

/// Offers a plan of a film. Planning only describes the music. A plan that is applied at once gets its music composed and its mix
/// measured first, with progress; one that is only shown says what is left for `plan_apply`.
fn offer_made(cx: &Cx, mut plan: Plan) -> Out {
    let apply = cx.args.flag("apply").unwrap_or(true) && !cx.args.is("dry_run");
    let waits = !plan.later.is_empty();
    if apply && waits {
        vv_ai::finish(&cx.project(), &mut plan, None, cx.session().toolbox(), &|part, note| cx.progress(0.8 + part * 0.19, note))?;
    }
    let mut r = cx.offer(plan)?;
    if waits
        && !apply
        && let Some(v) = r.structured.as_mut()
    {
        v["later"] = "The music is composed and the loudness is measured when the plan is applied.".into();
    }
    Ok(r)
}

fn with_sequence(cx: &Cx, make: impl Fn(&Project, Id) -> vv_ai::Result<Plan>) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?.id;
    cx.progress(0.1, "Planning");
    cx.offer(make(&p, s)?)
}

fn film_make(cx: &Cx) -> Out {
    let without = cx.args.texts("without");
    let on = |k: &str| !without.iter().any(|w| w == k);
    let mut brief = Brief::default();
    brief.style = cx.args.text("style").unwrap_or("montage").into();
    brief.seconds = cx.args.num("seconds").unwrap_or(60.0).clamp(3.0, 7200.0);
    brief.title = cx.args.text("title").unwrap_or("").into();
    brief.script = cx.args.text("script").unwrap_or("").into();
    brief.mood = cx.args.read("mood")?;
    brief.media = cx.args.ids("media");
    brief.music = cx.args.maybe_id("music");
    brief.add_music = on("music");
    brief.sound_design = on("sound_design");
    brief.grade = on("grade");
    brief.titles = on("titles");
    brief.transitions = on("transitions");
    brief.captions = cx.args.is("captions");
    brief.seed = cx.args.int("seed").unwrap_or(1).unsigned_abs();
    brief.sketch = true;
    let p = cx.project();
    let used: Vec<Id> = if brief.media.is_empty() { p.media.iter().map(|m| m.id).collect() } else { brief.media.clone() };
    let pictures = used.iter().filter_map(|id| p.media(*id)).any(|m| m.info.has_video || m.info.width > 0);
    let mut drawn = cx.args.is("cards") || !pictures;
    if let Some(id) = cx.args.text("recipe").filter(|id| !id.trim().is_empty()) {
        let book = crate::host::own_recipes(&cx.session().folders().data);
        let r = book.get(id).ok_or_else(|| format!("There is no recipe '{id}'. The nearest are {}.", book.nearest(id).join(", ")))?;
        let by_hand = !on("voice") || !cx.args.texts("shapes").is_empty() || ["language", "voice"].iter().any(|k| cx.args.text(k).is_some_and(|t| !t.trim().is_empty()));
        match r.way() {
            // A script that is asked for as cards stays one, whatever the recipe cuts.
            _ if cx.args.is("cards") => {}
            Way::Cards if by_hand && r.needs.iter().any(|n| n == "table") => return Err("A film from a table takes the shape of the open sequence and is not spoken. Leave out shapes, language and voice.".into()),
            // What only the card planner knows, such as several shapes. The recipe is written into the papers.
            Way::Cards if by_hand => drawn = true,
            Way::Cut if !pictures && !brief.script.trim().is_empty() => {}
            _ => {
                // Without a length the recipe takes its usual one.
                brief.seconds = cx.args.num("seconds").map_or(0.0, |s| s.clamp(3.0, 7200.0));
                let words = std::mem::take(&mut brief.script);
                cx.call.long_running("Making a first cut");
                if r.way() != Way::Cards {
                    cx.study(&used, 0.7)?;
                }
                cx.progress(0.75, "Cutting");
                return offer_made(cx, vv_ai::assistant::make(&cx.project(), r, &brief, &words, cx.session().toolbox())?);
            }
        }
    }
    if drawn {
        return film_of_cards(cx, &p, brief, on("voice"));
    }
    cx.call.long_running("Making a first cut");
    // Too little footage for the length is said before the long work, not after it.
    if let Some(note) = planners::footage_note(&p, &brief) {
        cx.progress(0.0, &note);
    }
    cx.study(&used, 0.7)?;
    cx.progress(0.75, "Cutting");
    let p = cx.project();
    offer_made(cx, planners::rough_cut(&p, &brief, cx.session().toolbox())?)
}

/// The size of a shape such as 9:16 or square whose short side has `side` pixels.
fn shape_of(text: &str, side: f64) -> Result<[u32; 2], Stop> {
    let known = [("vertical", "9:16"), ("square", "1:1"), ("portrait", "4:5"), ("landscape", "16:9")];
    let t = known.iter().find(|k| k.0 == text.trim().to_lowercase()).map_or(text, |k| k.1);
    let Some((a, b)) = t.split_once(':').and_then(|(a, b)| Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))).filter(|(a, b)| *a > 0.0 && *b > 0.0 && (0.2..=5.0).contains(&(a / b))) else {
        return Err(format!("'{text}' is not a shape. Use one such as 16:9 or 9:16.").into());
    };
    let even = |v: f64| ((v / 2.0).round() * 2.0) as u32;
    Ok(if a >= b { [even(side * a / b), even(side)] } else { [even(side), even(side * b / a)] })
}

fn reframe(cx: &Cx) -> Out {
    let p = cx.project();
    let id = cx.sequence(&p)?.id;
    let main = p.sequence(vv_ai::reframe::source(&p, id)).ok_or("That sequence does not exist.")?;
    let side = main.settings.width.min(main.settings.height) as f64;
    let mut sizes = cx.args.texts("formats").iter().map(|t| shape_of(t, side)).collect::<Result<Vec<_>, _>>()?;
    if let (Some(a), Some(b)) = (cx.args.int("width"), cx.args.int("height")) {
        sizes.push([a.clamp(16, 16384) as u32, b.clamp(16, 16384) as u32]);
    } else if sizes.is_empty() || cx.args.text("format").is_some() {
        sizes.push(match cx.args.text("format") {
            Some("square") => [1080, 1080],
            Some("portrait") => [1080, 1350],
            Some("landscape") => [1920, 1080],
            _ => [1080, 1920],
        });
    }
    cx.call.long_running("Reframing");
    seen(cx, id, &sizes)?;
    with_sequence(cx, |p, s| vv_ai::reframe::plan_shapes(p, s, &sizes, cx.session().toolbox(), &|part, note| cx.progress(part, note)))
}

/// Looks at the footage before a film gets other shapes. What is seen is kept, so a later call and another shape go on from there.
fn seen(cx: &Cx, id: Id, sizes: &[[u32; 2]]) -> Result<(), Stop> {
    let p = cx.project();
    let id = vv_ai::reframe::source(&p, id);
    cx.study(&vv_ai::reframe::footage_for(&p, id, sizes)?, 0.3)?;
    let p = cx.project();
    if vv_ai::reframe::unseen(&p, id, sizes, cx.session().toolbox())? > 0.0 {
        let (film, me, wanted) = (p.clone(), Arc::downgrade(&cx.app.session), sizes.to_vec());
        let look = move |job: &vv_engine::JobHandle| {
            let s = me.upgrade().ok_or("The project was closed.")?;
            vv_ai::reframe::look(&film, id, &wanted, s.toolbox(), &|part, note| job.progress(part, note)).map_err(|e| e.to_string())?;
            Ok(json!({ "sequence": id }))
        };
        let job = cx.session().long_job("Look for people and movement", "look", &format!("{id} {sizes:?}"), &p, &|old| crate::same_cut(old, &p), look);
        cx.collect(job, 0.3)?;
    }
    Ok(())
}

/// A film without footage, from a script or from the scene cards in the papers.
fn film_of_cards(cx: &Cx, p: &Project, brief: Brief, speak: bool) -> Out {
    let (scenes, notes) = if !brief.script.trim().is_empty() {
        cards::write_cards(p, &brief.title, &brief.script)?
    } else {
        let there: Vec<_> = p.papers.iter().flat_map(|x| &x.scenes).filter(|s| !s.shots.is_empty()).map(|s| (**s).clone()).collect();
        if there.is_empty() {
            return Err(if cx.args.is("cards") || !brief.title.trim().is_empty() {
                "I need the words. Paste a script or a few points, or connect an AI that can write them."
            } else {
                "There is no footage in the project. Use media_import first, or give a script to make a film of drawn cards."
            }
            .into());
        }
        (there, vec![])
    };
    let base = &p.active().settings;
    let side = base.width.min(base.height).max(2) as f64;
    let shapes = cx.args.texts("shapes").iter().map(|t| shape_of(t, side)).collect::<Result<Vec<_>, _>>()?;
    cx.call.long_running("Making a film from your words");
    cx.progress(0.1, if speak { "Speaking the words" } else { "Setting the cards" });
    let brief = CardBrief {
        title: brief.title,
        recipe: cx.args.text("recipe").unwrap_or("").into(),
        language: cx.args.text("language").unwrap_or("").into(),
        scenes,
        seconds: cx.args.num("seconds").map(|s| s.clamp(3.0, 7200.0)),
        usual: cx.args.text("recipe").and_then(|id| Some(crate::host::own_recipes(&cx.session().folders().data).get(id)?.seconds[1])),
        voice: cx.args.text("voice").unwrap_or("").into(),
        speak,
        add_music: brief.add_music,
        sound_design: brief.sound_design,
        mood: brief.mood,
        shapes,
        seed: brief.seed,
        sketch: true,
    };
    let mut plan = cards::card_film(p, &brief, cx.session().toolbox())?;
    plan.warnings.extend(notes);
    offer_made(cx, plan)
}
