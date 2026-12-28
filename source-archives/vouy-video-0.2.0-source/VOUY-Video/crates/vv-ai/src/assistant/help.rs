//! Answers that need no edit: how long the film is, export settings, what can be asked.

use super::edits::{ask, say};
use super::film::{long, rate_name};
use super::scope::{Did, Talk};
use super::words::Phrase;
use crate::Result;
use crate::planners::kit::{clock, plural};
use vv_core::*;

const EXPORT: &[(&str, &str, &str)] = &[
    ("tiktok|reels|reel|shorts|story|stories|snapchat", "TikTok, Reels and Shorts", "1080 by 1920, H.264, 30 or 60 frames a second, 10 to 15 megabits, AAC sound, -14 LUFS. Keep text away from the bottom fifth, where the buttons are."),
    ("youtube|yt", "YouTube", "Your own frame rate, H.264 or AV1. 1080p at 10 to 12 megabits, 4K at 35 to 45 megabits. AAC sound at 48 kHz, -14 LUFS. Uploading in 4K gives a better picture after YouTube has processed it."),
    ("instagram|feed", "the Instagram feed", "1080 by 1350 (4:5), H.264, 30 frames a second, about 8 megabits, AAC sound."),
    ("twitter|x com|bluesky|mastodon", "X, Bluesky and Mastodon", "1280 by 720 or 1920 by 1080, H.264, up to 60 frames a second, about 8 megabits, AAC sound."),
    ("whatsapp|email|mail|discord|small file|small|messenger|telegram", "sending by message", "1280 by 720, H.265 or AV1, 2 to 3 megabits. Set a size limit in the export panel when there is one."),
    ("editing|another editor|premiere|resolve|final cut|archive|master|lossless|best quality|highest quality|prores", "editing or an archive", "ProRes 422 HQ or DNxHR HQ in the size and frame rate of the timeline, with uncompressed PCM sound. For another editor, export the timeline as FCPXML or EDL as well."),
    ("tv|television|broadcast|cinema|festival", "television and festivals", "ProRes 422 HQ in the size and frame rate of the timeline, PCM sound at 48 kHz. Television in Europe wants -23 LUFS, in America -24."),
    ("website|web|web page", "a website", "1920 by 1080, H.264 with fast start for all browsers, about 6 megabits, or AV1 at half the size."),
    ("gif", "an animated picture", "GIF or animated WebP, up to 640 pixels wide, 12 to 15 frames a second and under 10 seconds."),
    ("podcast|audio only|only the audio|only audio|just the audio|mp3|wav", "sound only", "Choose WAV for more editing, or AAC or MP3 at 192 kilobits to share it. Podcasts want -16 LUFS."),
];

pub(super) fn answer(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let n = p.toks.len();
    if p.has("undo|undo that|go back|revert") && n <= 5 && !p.has("effect|color|look|clip|transition") {
        return Ok(say("Press Ctrl+Z, or Cmd+Z on a Mac, to undo the last change. A plan is undone in one go."));
    }
    if p.has("redo") && n <= 4 {
        return Ok(say("Press Ctrl+Shift+Z, or Cmd+Shift+Z on a Mac, to redo."));
    }
    if n <= 8 && p.has("something cool|something nice|something special|something good|something creative|do something|surprise me|anything you want|whatever you want|whatever you like|do your magic|work your magic|be creative|impress me") && !p.has("add|say|remove|about|with") {
        return Ok(ask("Gladly. What kind of change?", &["Make it look cinematic", "Add sound design", "Zoom in slowly on this clip", "Add a light leak transition here"]));
    }
    if p.has("translate|translation|translated") {
        return Ok(say("Translating needs a language model, and this assistant works without one. Connect a model in the settings, or export the captions as an SRT file, translate it and import it again."));
    }
    if p.has("write|create|generate|make|draft|suggest|come up with") && p.has("script|description|hashtags|blog post|title ideas|video ideas") && p.quotes().is_empty() && !p.has("from|storyboard|read|voice|voiceover|narration|film|movie|trailer|documentary|vlog|this script|the script|my script") && n <= 12 {
        return Ok(say("Writing new text needs a language model, and this assistant works without one. Connect a model in the settings. With a finished script I can make a storyboard, a narration or a whole film: 'Make a film from this script: \"...\"'."));
    }
    if p.has("screenshot|screen shot|snapshot|thumbnail|thumbnails|save the frame|save this frame|save the current frame|export the frame|export this frame|export a frame|save a frame|frame as a picture|frame as an image") && !p.has("add|insert|remove") {
        return Ok(say("Move the playhead to the picture you want and choose 'Save the current frame' in the File menu. A sharp frame with a face or a clear shape works best as a thumbnail."));
    }
    if n <= 4 && p.has("thanks|thank you|great|perfect|awesome|nice|cool|good job|well done") && !p.has("make|look|add|music|video|it|do|something") {
        return Ok(say("Glad that helped. What should be next?"));
    }
    if n <= 3 && p.has("hello|hi|hey") {
        return Ok(say("Hello. Say what should happen to the film, for example 'Remove the silences and add captions'."));
    }
    if p.has("help|what can you do|what can i say|what can i ask|what do you do|how does this work|commands|examples") && n <= 9 && !p.has("help me make|add|remove") {
        return Ok(say(
            "Say what you want in plain words. I can cut a whole film from your footage, remove silences and filler words, cut to the beat, find highlights, add music, narration, titles, captions, transitions, effects and sounds, and change colour, speed, volume, size and shape. \
             You can say several things at once and name clips by number, by name or as 'this clip'. Times such as 0:10 or 'the last 5 seconds' work too. You see every step before anything changes.",
        ));
    }
    if p.has("gif|animated gif") && p.has("make|create|export|save|turn|convert|as") && !p.has("add|put|insert|clip") {
        return Ok(say("Open the export panel and choose GIF. A GIF has no sound and grows quickly, so keep it under 10 seconds and about 640 pixels wide. Mark the part you want first."));
    }
    let question = p.has("how|what|which|when|where|is|are|does|should|best|recommended|settings|tell me|show me|why");
    let file = p.has("save|store|get|give me|write|output") && p.has("mp4|mov|webm|mkv|avi|gif|file|computer|disk") && !p.has("captions|subtitles|frame|still");
    if (file || p.has("export|render|upload|publish|bitrate|codec|format for|export settings|settings for|save as|save it|save this|save the video|save the film|download")) && !p.has("add|make it|vertical|check|problems|remove|ready to") {
        let hit = EXPORT.iter().find(|e| p.has(e.0));
        let s = t.seq()?;
        let shape = if s.settings.height > s.settings.width && hit.is_some_and(|h| h.1 == "YouTube") { " This film is vertical, so YouTube shows it as a Short when it is up to 3 minutes long." } else { "" };
        return Ok(say(match hit {
            Some((_, name, text)) => format!("For {name}: {text}{shape} Open the export panel to start."),
            None => format!("Open the export panel and choose where the film goes. This one is {} by {} at {} frames a second. For most uses H.264 at that size works everywhere. Ask for 'export settings for YouTube' or another place for exact numbers.", s.settings.width, s.settings.height, rate_name(s.settings.rate)),
        }));
    }
    if !question && !p.has("count") {
        return Ok(None);
    }
    let s = t.seq()?;
    if p.has("how long|what is the length|what is the duration|how many minutes|how many seconds|total length|total duration") && !p.has("make|should") {
        let text = if p.has("clip|shot") {
            let f = t.clips(p, super::scope::Want::Any);
            f.ids.first().copied().or_else(|| t.here()).and_then(|i| t.clip(i)).map(|c| format!("{} is {} long.", t.label(&[c.id]), clock(s.settings.rate.seconds(c.duration))))
        } else {
            None
        };
        return Ok(say(text.unwrap_or_else(|| format!("The film is {} long.", long(t)))));
    }
    if p.has("how many") {
        let count = |f: &dyn Fn(&Track, &Clip) -> bool| s.clips().filter(|(t, c)| f(t, c)).count();
        let text = if p.has("caption|captions|subtitles") {
            plural(count(&|t, _| t.kind == TrackKind::Caption), "caption", "captions")
        } else if p.has("title|titles|texts") {
            plural(count(&|_, c| super::scope::is_text(c)), "title", "titles")
        } else if p.has("word|words") {
            plural(query::spoken_words(&t.d.project, &s).len(), "spoken word", "spoken words")
        } else if p.has("track|tracks") {
            plural(s.tracks.len(), "track", "tracks")
        } else if p.has("transition|transitions") {
            plural(s.tracks.iter().map(|t| t.transitions.len()).sum(), "transition", "transitions")
        } else if p.has("file|files|media|videos|photos") {
            plural(t.d.project.media.len(), "file", "files")
        } else if p.has("marker|markers") {
            plural(s.markers.len(), "marker", "markers")
        } else if p.has("clip|clips|shot|shots|cut|cuts") {
            plural(t.main().len(), "clip", "clips")
        } else {
            return Ok(None);
        };
        return Ok(say(format!("There {} {text}.", if text.starts_with("1 ") { "is" } else { "are" })));
    }
    if p.has("what resolution|which resolution|what size|what frame rate|which frame rate|what fps|what aspect ratio|what format|what is the resolution|what is the frame rate|what is the aspect ratio|what is the size") && !p.has("change|make|set") {
        return Ok(say(format!("The film is {} by {} at {} frames a second.", s.settings.width, s.settings.height, rate_name(s.settings.rate))));
    }
    Ok(None)
}
