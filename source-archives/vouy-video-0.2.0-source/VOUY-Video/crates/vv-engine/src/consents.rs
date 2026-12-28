//! The list of people who allowed a copy of their voice or face, on this computer.
//!
//! The copy of a yes in a film opens nothing, because anybody can write a project file. Only this list counts, together with the
//! recording that lies beside it. It is written for the person at the window and by nobody else: no tool and no command leads here.

use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use vv_core::Id;
use vv_core::consent::Consent;

/// The voice of a service that a yes is for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceOf {
    pub service: String,
    pub id: String,
}

/// A yes with what it opens. Somebody's yes to one voice is none to another.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub consent: Consent,
    pub voices: Vec<VoiceOf>,
    /// Finger prints of files that show this person.
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    records: Vec<Record>,
    /// Finger prints of files that show nobody real, as the person said.
    drawn: Vec<String>,
}

/// What a request would copy.
#[derive(Clone, Copy, Debug)]
pub enum Wish<'a> {
    Voice { service: &'a str, id: &'a str },
    File(&'a Path),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Yes,
    /// Nobody has said anything about it.
    Unasked,
    /// There is a yes and it does not hold. The reason, for the person.
    No(String),
}

pub struct Consents {
    list: PathBuf,
    recordings: PathBuf,
}

impl Consents {
    /// `data` is the data folder of this computer.
    pub fn new(data: &Path) -> Consents {
        Consents { list: data.join("consents.json"), recordings: data.join("consent-recordings") }
    }

    fn read(&self) -> Result<Book, String> {
        match std::fs::read(&self.list) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("The list of recorded yeses on this computer cannot be read ({e}). Nothing copied is sent until it can.")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Book::default()),
            Err(e) => Err(format!("The list of recorded yeses on this computer cannot be read ({e}). Nothing copied is sent until it can.")),
        }
    }

    fn write(&self, book: &Book) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(book).map_err(|e| e.to_string())?;
        let next = self.list.with_extension("json.new");
        self.list.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&next, text)).and_then(|()| std::fs::rename(&next, &self.list)).map_err(|e| format!("The yes could not be kept: {e}."))
    }

    pub fn list(&self) -> Result<Vec<Record>, String> {
        Ok(self.read()?.records)
    }

    /// Keeps a yes with its recording, which is copied beside the list. For the window alone. Gives the number of the yes.
    pub fn record(&self, mut record: Record, recording: &Path) -> Result<Id, String> {
        let mut book = self.read()?;
        let c = &mut record.consent;
        if c.person.trim().is_empty() || c.given.is_empty() {
            return Err("A yes needs the name of the person and the day.".into());
        }
        c.id = book.records.iter().map(|r| r.consent.id).max().unwrap_or(0) + 1;
        c.withdrawn = None;
        std::fs::create_dir_all(&self.recordings).map_err(|e| e.to_string())?;
        let ending = recording.extension().and_then(|e| e.to_str()).unwrap_or("wav");
        // With a dot in front, importing a folder passes it by.
        c.recording = self.recordings.join(format!(".{}.{ending}", c.id));
        std::fs::copy(recording, &c.recording).map_err(|e| format!("The recording could not be kept: {e}."))?;
        c.recording_print = file_print(&c.recording).map_err(|e| e.to_string())?;
        let id = c.id;
        book.records.push(record);
        self.write(&book)?;
        Ok(id)
    }

    /// Withdrawing only adds a day. The yes and its recording stay, to show what was allowed until then.
    pub fn withdraw(&self, id: Id, day: &str) -> Result<(), String> {
        let mut book = self.read()?;
        let r = book.records.iter_mut().find(|r| r.consent.id == id).ok_or("There is no such yes.")?;
        r.consent.withdrawn.get_or_insert_with(|| day.to_owned());
        self.write(&book)
    }

    /// The person's answer that a file shows nobody real. For the window alone.
    pub fn say_drawn(&self, file: &Path) -> Result<(), String> {
        let (mut book, print) = (self.read()?, file_print(file).map_err(|e| e.to_string())?);
        if !book.drawn.contains(&print) {
            book.drawn.push(print);
            self.write(&book)?;
        }
        Ok(())
    }

    /// Whether a request may copy this on a day. `language` is the language that the service is told, if any.
    pub fn allows(&self, wish: Wish, day: &str, language: Option<&str>) -> Verdict {
        let book = match self.read() {
            Ok(b) if b == Book::default() => return Verdict::Unasked,
            Ok(b) => b,
            Err(e) => return Verdict::No(e),
        };
        let print = match wish {
            Wish::File(f) => match file_print(f) {
                Ok(p) => p,
                Err(e) => return Verdict::No(format!("{} cannot be read: {e}. Nothing was sent.", f.display())),
            },
            Wish::Voice { .. } => String::new(),
        };
        if !print.is_empty() && book.drawn.contains(&print) {
            return Verdict::Yes;
        }
        let about = |r: &&Record| match wish {
            Wish::Voice { service, id } => r.voices.iter().any(|v| v.service == service && v.id == id && !id.is_empty()),
            Wish::File(_) => r.files.contains(&print),
        };
        let mut why = None;
        // The newest first: after a withdrawal the person can give a new yes.
        for r in book.records.iter().rev().filter(about) {
            match fault(&r.consent, day, language) {
                None => return Verdict::Yes,
                Some(f) => _ = why.get_or_insert(f),
            }
        }
        why.map_or(Verdict::Unasked, Verdict::No)
    }
}

fn fault(c: &Consent, day: &str, language: Option<&str>) -> Option<String> {
    let who = &c.person;
    if let Some(on) = &c.withdrawn {
        return Some(format!("{who} withdrew the yes on {on}. Nothing was sent."));
    }
    if !c.holds_on(day) {
        return Some(match &c.until {
            Some(until) if until.as_str() < day => format!("The yes of {who} ended on {until}. Nothing was sent."),
            _ => format!("The yes of {who} does not hold today. Nothing was sent."),
        });
    }
    if !c.languages.is_empty() && !language.is_some_and(|l| c.covers(l)) {
        return Some(match language {
            Some(l) => format!("The yes of {who} is for {}, not for {l}. Nothing was sent.", c.languages.join(", ")),
            None => format!("The yes of {who} is for {} only, and the request names no language. Nothing was sent.", c.languages.join(", ")),
        });
    }
    let kept = !c.recording_print.is_empty() && file_print(&c.recording).is_ok_and(|p| p == c.recording_print);
    (!kept).then(|| format!("The recording of the yes of {who} is missing or was changed. Nothing was sent."))
}

/// Today in world time, as 2026-12-24.
pub fn today() -> String {
    day_of(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() / 86400) as i64)
}

fn day_of(days: i64) -> String {
    // The calendar in turns of 400 years, each beginning on 1 March.
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

/// SHA-256 of a file, in hexadecimal.
pub fn file_print(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let (mut hash, mut block, mut held, mut total) = (START, [0u8; 64 * 1024], 0, 0u64);
    loop {
        let n = file.read(&mut block[held..])?;
        total += n as u64;
        held += n;
        let whole = held / 64 * 64;
        block[..whole].chunks_exact(64).for_each(|b| turn(&mut hash, b));
        block.copy_within(whole..held, 0);
        held -= whole;
        if n == 0 {
            break;
        }
    }
    let mut end = block[..held].to_vec();
    end.push(0x80);
    end.resize(if held < 56 { 56 } else { 120 }, 0);
    end.extend((total * 8).to_be_bytes());
    end.chunks_exact(64).for_each(|b| turn(&mut hash, b));
    Ok(hash.iter().map(|w| format!("{w:08x}")).collect())
}

const START: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn turn(hash: &mut [u32; 8], block: &[u8]) {
    let mut w = [0u32; 64];
    for (i, b) in block.chunks_exact(4).enumerate() {
        w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    }
    for i in 16..64 {
        let (a, b) = (w[i - 15], w[i - 2]);
        let (s0, s1) = (a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3), b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10));
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *hash;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let one = h.wrapping_add(s1).wrapping_add((e & f) ^ (!e & g)).wrapping_add(K[i]).wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let two = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
        (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(one), c, b, a, one.wrapping_add(two));
    }
    for (to, x) in hash.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *to = to.wrapping_add(x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vv-consents-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn prints_and_days() {
        let dir = folder("prints");
        let file = dir.join("a");
        let print = |bytes: &[u8]| {
            std::fs::write(&file, bytes).unwrap();
            file_print(&file).unwrap()
        };
        assert_eq!(print(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(print(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(print(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
        assert_eq!(print(&vec![b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
        for (days, day) in [(0, "1970-01-01"), (11_016, "2000-02-29"), (11_017, "2000-03-01"), (20_446, "2025-12-24"), (20_811, "2026-12-24"), (47_541, "2100-03-01")] {
            assert_eq!(day_of(days), day);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_yes_holds_for_what_it_names_and_no_longer() {
        let dir = folder("holds");
        let (all, voice) = (Consents::new(&dir), dir.join("yes.wav"));
        std::fs::write(&voice, "yes").unwrap();
        let ask = |id: &str, day: &str, l: Option<&str>| all.allows(Wish::Voice { service: "openai", id }, day, l);
        assert_eq!(ask("voice_1", "2026-12-24", None), Verdict::Unasked);
        let consent = Consent { person: "Maria Lind".into(), given: "2026-12-24".into(), until: Some("2027-01-31".into()), ..Default::default() };
        let record = Record { consent, voices: vec![VoiceOf { service: "openai".into(), id: "voice_1".into() }], files: vec![] };
        let id = all.record(record.clone(), &voice).unwrap();
        let says = |v: Verdict, part: &str| assert!(matches!(&v, Verdict::No(w) if w.contains(part)), "{part}: {v:?}");
        assert_eq!(ask("voice_1", "2026-12-24", None), Verdict::Yes);
        assert_eq!((ask("voice_2", "2026-12-24", None), all.allows(Wish::Voice { service: "runway", id: "voice_1" }, "2026-12-24", None)), (Verdict::Unasked, Verdict::Unasked));
        says(ask("voice_1", "2027-02-01", None), "ended on 2027-01-31");
        says(ask("voice_1", "2026-12-23", None), "does not hold today");
        let kept = all.list().unwrap()[0].consent.recording.clone();
        std::fs::write(&kept, "something else").unwrap();
        says(ask("voice_1", "2026-12-24", None), "missing or was changed");
        std::fs::write(&kept, "yes").unwrap();
        all.withdraw(id, "2026-12-25").unwrap();
        says(ask("voice_1", "2026-12-26", None), "withdrew the yes on 2026-12-25");
        let mut english = record;
        english.consent.languages = vec!["en".into()];
        all.record(english, &voice).unwrap();
        assert_eq!(ask("voice_1", "2026-12-26", Some("en-GB")), Verdict::Yes);
        says(ask("voice_1", "2026-12-26", Some("es")), "not for es");
        says(ask("voice_1", "2026-12-26", None), "names no language");
        assert_eq!(all.allows(Wish::File(&voice), "2026-12-26", None), Verdict::Unasked);
        all.say_drawn(&voice).unwrap();
        assert_eq!(all.allows(Wish::File(&voice), "2026-12-26", None), Verdict::Yes);
        std::fs::write(dir.join("consents.json"), "{ broken").unwrap();
        says(ask("voice_1", "2026-12-26", Some("en")), "cannot be read");
        assert!(all.withdraw(id, "x").is_err() && std::fs::read(dir.join("consents.json")).unwrap() == b"{ broken");
        let _ = std::fs::remove_dir_all(dir);
    }
}
