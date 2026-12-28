//! Speech in many languages, measured with real recordings. Set `VOUY_MODELS` to a folder with downloaded models and `VOUY_VOICES`
//! to a folder with one folder for each language code. It holds `texts.tsv` (file name, tab, what is said) and 16 kHz sound files
//! with 16-bit samples, and may hold `names.txt` with a name in each line. Without them only the short checks run.
//!
//! `VOUY_MODEL` takes models by id, `VOUY_LANGUAGES` codes, `VOUY_COUNT` the number of recordings, and `VOUY_SHOW` prints the texts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;
use vv_ai::speech;

const RATE: f64 = 16000.0;

fn folder(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_dir())
}

fn setting(name: &str, or: &str) -> String {
    std::env::var(name).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| or.into())
}

/// Samples of a plain wave file.
fn wave(path: &Path) -> Vec<f32> {
    let d = std::fs::read(path).unwrap();
    let at = d.windows(4).position(|w| w == b"data").expect("not a wave file") + 8;
    d[at..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.0).collect()
}

/// Letters that count when words are compared. Marks that are often left out in Arabic and Hebrew do not.
fn letter(c: char) -> Option<char> {
    match c {
        'أ' | 'إ' | 'آ' | 'ٱ' => Some('ا'),
        'ى' | 'ی' => Some('ي'),
        'ک' => Some('ك'),
        // Vowel signs of Indian scripts belong to the word.
        '\u{900}'..='\u{963}' => Some(c),
        c if c.is_alphanumeric() && !matches!(c, '\u{591}'..='\u{5c7}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{640}') => Some(c),
        _ => None,
    }
}

/// Words in small letters without punctuation. Chinese and Japanese are taken letter by letter.
fn plain(text: &str, letters: bool) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for w in text.split(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | '/' | '،' | '؛' | '۔' | '।' | '\u{200c}')) {
        let w: String = w.chars().flat_map(char::to_lowercase).filter_map(letter).collect();
        if letters {
            out.extend(w.chars().map(String::from));
        } else if !w.is_empty() {
            out.push(w);
        }
    }
    out
}

/// How many words are wrong, missing or extra, and how many there should be.
fn errors(want: &[String], got: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=got.len()).collect();
    for (i, x) in want.iter().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in got.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (last + usize::from(x != y)).min(here + 1).min(row[j] + 1);
            last = here;
        }
    }
    row[got.len()]
}

struct Clip {
    text: String,
    sound: Vec<f32>,
}

/// The recordings of each language, `VOUY_COUNT` of them at most.
fn voices() -> Option<BTreeMap<String, Vec<Clip>>> {
    let dir = folder("VOUY_VOICES")?;
    let count: usize = setting("VOUY_COUNT", "20").parse().unwrap();
    let only = setting("VOUY_LANGUAGES", "");
    let only: Vec<&str> = only.split(',').filter(|c| !c.is_empty()).collect();
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let code = e.file_name().to_string_lossy().into_owned();
        let Ok(texts) = std::fs::read_to_string(e.path().join("texts.tsv")) else { continue };
        if !only.is_empty() && !only.contains(&code.as_str()) {
            continue;
        }
        let clips = texts.lines().take(count).filter_map(|l| {
            let mut p = l.split('\t');
            let (file, text) = (p.next()?, p.next()?);
            Some(Clip { text: text.into(), sound: wave(&e.path().join(file)) })
        });
        out.insert(code, clips.collect());
    }
    Some(out)
}

fn models() -> Option<(PathBuf, Vec<String>)> {
    let dir = folder("VOUY_MODELS")?;
    let ids = setting("VOUY_MODEL", "whisper-base").split(',').map(String::from).collect();
    Some((dir, ids))
}

fn joined(words: &[vv_core::Word], letters: bool) -> String {
    words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(if letters { "" } else { " " })
}

/// Error rate and speed for each language and model, with the language named.
#[test]
fn counts_wrong_words() {
    let (Some((dir, ids)), Some(voices)) = (models(), voices()) else { return };
    let show = std::env::var_os("VOUY_SHOW").is_some();
    for id in ids.iter().filter(|id| vv_ai::models::installed(&dir, id)) {
        for (code, clips) in &voices {
            let letters = matches!(code.as_str(), "zh" | "ja");
            let (mut wrong, mut all, mut took, mut long) = (0, 0, 0.0, 0.0);
            for c in clips {
                let t = Instant::now();
                let r = speech::transcribe_with(&c.sound, &dir, id, Some(code), &|_, _| true).unwrap();
                took += t.elapsed().as_secs_f64();
                long += c.sound.len() as f64 / RATE;
                let got = joined(&r.words, letters);
                let (a, b) = (plain(&c.text, letters), plain(&got, letters));
                let e = errors(&a, &b);
                wrong += e;
                all += a.len();
                assert!(!got.contains('\u{fffd}'), "a broken letter: {got}");
                if show {
                    println!("  {e:3}/{:<3} {}\n          {got}", a.len(), c.text);
                }
            }
            println!(
                "{id} {code}: {:.1} % of {all} {} wrong, {long:.0} s of sound at {:.1} times real time",
                wrong as f64 * 100.0 / all as f64,
                if letters { "letters" } else { "words" },
                long / took
            );
        }
    }
}

/// The middle of a recording.
fn piece(sound: &[f32], seconds: f64) -> Option<&[f32]> {
    let n = (seconds * RATE) as usize;
    (sound.len() >= n).then(|| &sound[(sound.len() - n) / 2..][..n])
}

/// How often the built-in model finds the language, also in short pieces.
#[test]
fn finds_the_language() {
    let Some(voices) = voices() else { return };
    let lengths = [1.5, 3.0, 5.0, 10.0];
    let (mut right, mut all) = ([0; 4], [0; 4]);
    let (mut foreign, mut taken, mut lost, mut english) = ([0; 4], [0; 4], [0; 4], [0; 4]);
    let (mut took, mut heard) = (0.0, 0.0);
    for (code, clips) in &voices {
        let mut line = format!("{code}:");
        for (k, long) in lengths.iter().enumerate() {
            let (mut ok, mut n, mut sure) = (0, 0, vec![]);
            for c in clips {
                let Some(s) = piece(&c.sound, *long) else { continue };
                let t = Instant::now();
                let found = speech::find_language(s, &|_, _| true).unwrap();
                took += t.elapsed().as_secs_f64();
                heard += long;
                let Some(first) = found.first() else { continue };
                n += 1;
                ok += (first.code == code) as usize;
                sure.push(first.sure);
                let says = first.code == "en";
                if code == "en" {
                    english[k] += 1;
                    lost[k] += !says as usize;
                } else {
                    foreign[k] += 1;
                    taken[k] += (says && first.sure > 0.5) as usize;
                }
            }
            sure.sort_by(f32::total_cmp);
            right[k] += ok;
            all[k] += n;
            if n > 0 {
                line += &format!("  {long} s {ok}/{n} ({:.2})", sure[sure.len() / 2]);
            }
        }
        println!("{line}");
    }
    for (k, long) in lengths.iter().enumerate().filter(|(k, _)| all[*k] > 0) {
        println!(
            "{long} s: right in {} of {} ({:.1} %), other speech taken for English in {} of {}, English missed in {} of {}",
            right[k],
            all[k],
            right[k] as f64 * 100.0 / all[k] as f64,
            taken[k],
            foreign[k],
            lost[k],
            english[k]
        );
    }
    println!("{:.0} ms for a piece, {:.0} times real time", took * 1000.0 / all.iter().sum::<usize>() as f64, heard / took);
}

/// How many names are spelled right without a list, and with one. The list also goes through recordings that hold none of its names.
#[test]
fn spells_names() {
    let (Some((dir, ids)), Some(voices), Some(root)) = (models(), voices(), folder("VOUY_VOICES")) else { return };
    let show = std::env::var_os("VOUY_SHOW").is_some();
    let list = |code: &str| -> Vec<String> { std::fs::read_to_string(root.join(code).join("names.txt")).unwrap_or_default().lines().map(String::from).collect() };
    let same = |t: &str| t.replace(['’', '-'], " ").replace("  ", " ");
    for id in ids.iter().filter(|id| vv_ai::models::installed(&dir, id)) {
        for (code, clips) in &voices {
            let own = list(code);
            if own.is_empty() {
                continue;
            }
            let other: Vec<String> = voices.keys().filter(|c| *c != code).flat_map(|c| list(c)).filter(|n| !own.contains(n)).collect();
            let (mut names, mut right, mut wrong, mut all, mut changed) = (0, [0; 2], [0; 3], 0, 0);
            for c in clips {
                let want = plain(&c.text, false);
                all += want.len();
                for (k, names_now) in [&[][..], &own, &other].into_iter().enumerate() {
                    let ask = speech::Ask { language: Some(code), names: names_now, model: Some(id) };
                    let r = speech::write(&c.sound, &dir, &ask, &|_, _| true).unwrap();
                    let got = joined(&r.transcript.words, false);
                    wrong[k] += errors(&want, &plain(&got, false));
                    if k < 2 {
                        let there = |t: &str| own.iter().filter(|n| same(t).contains(&same(n))).count();
                        let hits = own.iter().filter(|n| same(&c.text).contains(&same(n)) && same(&got).contains(&same(n))).count();
                        right[k] += hits;
                        names += if k == 0 { there(&c.text) } else { 0 };
                    } else {
                        changed += r.fixed.len();
                    }
                    if show && k > 0 && (!r.fixed.is_empty()) {
                        println!("  {}: {:?}", if k == 1 { "own" } else { "other" }, r.fixed.iter().map(|f| format!("{} -> {}", f.was, f.now)).collect::<Vec<_>>());
                    }
                    if show && k == 1 && own.iter().any(|n| same(&c.text).contains(&same(n)) && !same(&got).contains(&same(n))) {
                        println!("  missed: {}\n          {got}", c.text);
                    }
                }
            }
            println!(
                "{id} {code}: {names} names, {} right without a list and {} with it. Wrong words of {all}: {} without, {} with, {} with {} names of others, which changed {changed} places",
                right[0], right[1], wrong[0], wrong[1], wrong[2], other.len()
            );
        }
    }
}

/// Seconds of processor time this program has used. Unlike the clock it does not depend on what else runs. Linux only.
fn worked() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after = stat.rsplit(')').next().unwrap_or_default();
    after.split_whitespace().skip(11).take(2).filter_map(|t| t.parse::<f64>().ok()).sum::<f64>() / 100.0
}

/// A line of /proc/self/status in GB, such as "VmRSS". Linux only.
fn memory(what: &str) -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix(what)).unwrap_or_default();
    line.split_whitespace().nth(1).and_then(|n| n.parse::<f64>().ok()).unwrap_or(0.0) / 1e6
}

/// Speed on one long sound, without the time it takes to open the model, and the memory it needs.
#[test]
fn keeps_pace() {
    let (Some((dir, ids)), Some(voices)) = (models(), voices()) else { return };
    let seconds: f64 = setting("VOUY_SECONDS", "100").parse().unwrap();
    for id in ids.iter().filter(|id| vv_ai::models::installed(&dir, id)) {
        for (code, clips) in &voices {
            let mut sound: Vec<f32> = vec![];
            for c in clips {
                sound.extend(&c.sound);
                sound.extend(vec![0.0; 8000]);
                if sound.len() as f64 > seconds * RATE {
                    break;
                }
            }
            let run = |s: &[f32]| {
                let (t, w) = (Instant::now(), worked());
                let r = speech::transcribe_with(s, &dir, id, Some(code), &|_, _| true).unwrap();
                (t.elapsed().as_secs_f64(), worked() - w, r.words.len())
            };
            let first = clips[0].sound.len();
            let (a, wa, _) = run(&sound[..first]);
            let (b, wb, words) = run(&sound);
            let more = (sound.len() - first) as f64 / RATE;
            println!(
                "{id} {code}: {:.0} s of sound, {words} words in {b:.1} s. {:.1} times real time, {:.2} s of processor time for a second of sound, {:.1} s to open the model, {:.1} GB of memory at most and {:.1} GB afterwards",
                sound.len() as f64 / RATE,
                more / (b - a),
                (wb - wa) / more,
                a - first as f64 / RATE * (b - a) / more,
                memory("VmHWM"),
                memory("VmRSS")
            );
        }
    }
}

/// Recordings one after the other with short pauses, and which language each stretch is in.
fn mixed(voices: &BTreeMap<String, Vec<Clip>>, order: &[(&str, usize)]) -> Option<(Vec<f32>, Vec<(f64, f64, String)>)> {
    let (mut sound, mut truth) = (vec![], vec![]);
    for (code, i) in order {
        let c = voices.get(*code)?.get(*i)?;
        let from = sound.len() as f64 / RATE;
        sound.extend(&c.sound);
        truth.push((from, sound.len() as f64 / RATE, code.to_string()));
        sound.extend(vec![0.0; 9600]);
    }
    Some((sound, truth))
}

/// Seconds of `truth` that were found right, and all of them.
fn agreed(found: &[speech::Tongue], truth: &[(f64, f64, String)]) -> (f64, f64) {
    let right = truth.iter().flat_map(|(a, b, code)| {
        found.iter().filter(move |f| f.code == code).flat_map(|f| &f.parts).map(move |p| (p[1].min(*b) - p[0].max(*a)).max(0.0))
    });
    (right.sum(), truth.iter().map(|(a, b, _)| b - a).sum())
}

/// Files in which the language changes.
#[test]
fn finds_a_change_of_language() {
    let Some(voices) = voices() else { return };
    let (mut right, mut all, mut kept, mut files) = (0.0, 0.0, 0, 0);
    for (a, b) in [("en", "de"), ("en", "ar"), ("en", "es"), ("fr", "en"), ("ar", "fr"), ("tr", "en"), ("en", "hi"), ("en", "ja"), ("it", "ru"), ("en", "he")] {
        for k in [0, 5] {
            // One language for long, a short answer in the other, and back.
            let Some((sound, truth)) = mixed(&voices, &[(a, k), (a, k + 1), (a, k + 2), (b, k), (b, k + 1), (a, k + 3), (a, k + 4)]) else { continue };
            let found = speech::find_language(&sound, &|_, _| true).unwrap();
            let (r, n) = agreed(&found, &truth);
            println!("{a} and {b}: {:.0} % of {n:.0} s right, {:?}", r * 100.0 / n, found.iter().map(|f| (f.code, f.sure, f.parts.len())).collect::<Vec<_>>());
            (right, all) = (right + r, all + n);
        }
    }
    // Files in one language must not fall apart.
    for code in voices.keys() {
        let Some((sound, truth)) = mixed(&voices, &(0..8).map(|i| (code.as_str(), i)).collect::<Vec<_>>()) else { continue };
        let found = speech::find_language(&sound, &|_, _| true).unwrap();
        files += 1;
        kept += (found.len() == 1 && found[0].code == code) as usize;
        if found.len() > 1 || found[0].code != code {
            println!("{code} alone: {:.0} s, {:?}", truth.last().unwrap().1, found.iter().map(|f| (f.code, f.sure, f.parts.len())).collect::<Vec<_>>());
        }
    }
    println!("two languages: {:.1} % of {all:.0} s right. One language: {kept} of {files} files right", right * 100.0 / all);
}

/// A folder that holds only one of the models.
fn only(dir: &Path, id: &str) -> PathBuf {
    let to = std::env::temp_dir().join(format!("vouy-only-{id}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(to.join(id)).unwrap();
    for f in std::fs::read_dir(dir.join(id)).unwrap().flatten() {
        let new = to.join(id).join(f.file_name());
        std::fs::hard_link(f.path(), &new).or_else(|_| std::fs::copy(f.path(), &new).map(|_| ())).unwrap();
    }
    to
}

/// With only an English model, other speech gives no text and says why. A named language wins.
#[test]
fn does_not_write_other_speech_as_english() {
    let (Some((dir, _)), Some(voices)) = (models(), voices()) else { return };
    let id = "whisper-tiny.en";
    if !vv_ai::models::installed(&dir, id) {
        return;
    }
    let dir = only(&dir, id);
    let hear = |s: &[f32], language| speech::write(s, &dir, &speech::Ask { language, ..Default::default() }, &|_, _| true).unwrap();
    for (code, clips) in &voices {
        let r = hear(&clips[0].sound, None);
        println!("{code}: {}", r.note);
        if code == "en" {
            assert!(r.note.is_empty() && r.offers.is_empty() && r.languages[0].written && r.transcript.words.len() > 3);
            continue;
        }
        assert!(r.transcript.words.is_empty() && !r.languages[0].written, "{code}: {:?}", r.transcript.words);
        assert!(r.note.contains("only knows English") && r.note.contains("MB") && !r.offers.is_empty(), "{}", r.note);
        assert!(speech::transcribe(&clips[0].sound, &dir, None, &|_, _| true).unwrap_err().to_string().contains("only knows English"));
        // A named language that no model here knows is a missing model, as before.
        assert!(speech::transcribe(&clips[0].sound, &dir, Some(code), &|_, _| true).is_err());
    }
    if let Some(de) = voices.get("de") {
        assert!(!hear(&de[0].sound, Some("English")).transcript.words.is_empty());
    }
    // The English part of a mixed file is written, the rest is named.
    if let Some((sound, truth)) = mixed(&voices, &[("en", 0), ("en", 1), ("de", 0), ("de", 1), ("en", 2)]) {
        let r = hear(&sound, None);
        println!("mixed: {}", r.note);
        assert!(r.note.starts_with("Part of this sounds like German (") && r.languages.len() == 2 && r.languages.iter().any(|l| l.code == "de" && !l.written));
        let (from, to) = (truth[2].0 + 1.0, truth[3].1 - 1.0);
        assert!(r.transcript.words.iter().all(|w| w.end < from || w.start > to) && r.transcript.words.iter().any(|w| w.start > to));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Where the small model for many languages writes nonsense, nothing is written unless the person names the language.
#[test]
fn says_when_the_small_model_is_too_weak() {
    let (Some((dir, _)), Some(voices)) = (models(), voices()) else { return };
    let id = "whisper-base";
    if !vv_ai::models::installed(&dir, id) {
        return;
    }
    let dir = only(&dir, id);
    let hear = |s: &[f32], language| speech::write(s, &dir, &speech::Ask { language, ..Default::default() }, &|_, _| true).unwrap();
    for (code, text) in [("hi", false), ("ar", true), ("de", true)] {
        let Some(c) = voices.get(code).and_then(|v| v.first()) else { continue };
        let r = hear(&c.sound, None);
        println!("{code}: {}", r.note);
        assert!(r.languages[0].code == code && r.languages[0].written == text && r.transcript.words.is_empty() != text);
        assert_eq!(r.offers.first().map(|o| o.id), (code != "de").then_some("whisper-turbo"));
        assert!(!hear(&c.sound, Some(code)).transcript.words.is_empty());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Text that runs from right to left keeps its order, its marks and its joins, from the words to the captions.
#[test]
fn right_to_left_text_stays_whole() {
    use vv_core::captions::{LineRules, lines};
    let check = |t: &vv_core::Transcript, text: Option<&str>| {
        let whole = joined(&t.words, false);
        if let Some(text) = text {
            assert_eq!(whole, text.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        assert!(!whole.contains(['\u{fffd}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{200e}', '\u{200f}']), "{whole}");
        for rules in [LineRules::default(), LineRules::social()] {
            let l = lines(&t.words, &rules);
            assert_eq!(l.iter().map(|l| l.text()).collect::<Vec<_>>().join(" "), whole);
            assert!(l.windows(2).all(|p| p[0].end <= p[1].start + 1e-9));
        }
    };
    // A script lined up with its recording needs no model. A tone stands for the voice.
    let sound: Vec<f32> = (0..160_000).map(|i| (i as f32 * 0.1).sin() * 0.3 * ((i / 4000) % 4 != 0) as u8 as f32).collect();
    for text in [
        "مرحبًا بكم في الفيلم، كيف حالكم اليوم؟ هذا مُحمَّدٌ مع كاميرا Canon EOS 5D من عام 2024.",
        "שָׁלוֹם לְכֻלָּם, זהו סרט על צה״ל ועל \"בית ספר\" בתל אביב. מה שלומך?",
        "می‌خواهم این فیلم را ببینم؛ کتاب‌ها روی میز است.",
        "یہ فلم بہت اچھی ہے۔ کیا آپ نے دیکھی؟",
    ] {
        check(&speech::align(&sound, text), Some(text));
    }
    let (Some((dir, ids)), Some(voices)) = (models(), voices()) else { return };
    for id in ids.iter().filter(|id| vv_ai::models::installed(&dir, id)) {
        for (code, clips) in voices.iter().filter(|(c, _)| ["ar", "he", "fa", "ur"].contains(&c.as_str())) {
            for c in clips.iter().take(5) {
                check(&speech::transcribe_with(&c.sound, &dir, id, Some(code), &|_, _| true).unwrap(), None);
            }
        }
    }
}
