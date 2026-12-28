//! Questions to the person at a terminal. A key that is typed or pasted is never shown.

use std::io::{BufRead, IsTerminal, Read, Write};
use vv_connect::ai::ModelInfo;

/// Models shown at once. A long list is searched by a part of a name.
const SHOWN: usize = 20;

pub(super) fn here() -> bool {
    std::io::stdin().is_terminal()
}

/// One line from the person. The end of the input counts as a wish to leave.
pub(super) fn line(question: &str) -> Result<String, String> {
    eprint!("{question} ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) => Err("Stopped.".into()),
        Ok(_) => Ok(line.trim().to_owned()),
        Err(e) => Err(e.to_string()),
    }
}

/// Reads a line that is not shown. Ctrl+C is read here too, so that the terminal is never left without its echo.
fn unseen(input: &mut impl Read) -> Result<String, String> {
    let mut typed = vec![];
    let mut byte = [0];
    loop {
        match input.read(&mut byte) {
            Ok(0) | Err(_) => return Err("Stopped. Nothing was changed.".into()),
            Ok(_) => match byte[0] {
                b'\n' | b'\r' => break,
                3 | 4 | 27 => return Err("Stopped. Nothing was changed.".into()),
                8 | 127 => {
                    typed.pop();
                }
                21 => typed.clear(),
                other => typed.push(other),
            },
        }
    }
    String::from_utf8(typed).map(|t| t.trim().to_owned()).map_err(|_| "That is not text.".into())
}

const NO_HIDING: &str = "This terminal cannot hide what you type. Use --key-stdin or --key-env.";

#[cfg(unix)]
fn hidden_line() -> Result<String, String> {
    use std::process::{Command, Stdio};
    let stty = |args: &[&str]| Command::new("stty").args(args).stdin(Stdio::inherit()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    let before = stty(&["-g"]).filter(|s| !s.is_empty()).ok_or(NO_HIDING)?;
    stty(&["-echo", "-icanon", "-isig", "min", "1", "time", "0"]).ok_or(NO_HIDING)?;
    let typed = unseen(&mut std::io::stdin().lock());
    let _ = stty(&[&before]);
    typed
}

#[cfg(windows)]
fn hidden_line() -> Result<String, String> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleMode(handle: *mut std::ffi::c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: *mut std::ffi::c_void, mode: u32) -> i32;
    }
    // Signals by keys, whole lines, echo.
    const SHOWS: u32 = 1 | 2 | 4;
    let handle = std::io::stdin().as_raw_handle();
    let mut before = 0;
    // SAFETY: the handle is the standard input of this program, and the mode is one number.
    if unsafe { GetConsoleMode(handle, &mut before) == 0 || SetConsoleMode(handle, before & !SHOWS) == 0 } {
        return Err(NO_HIDING.into());
    }
    let typed = unseen(&mut std::io::stdin().lock());
    // SAFETY: as above.
    unsafe { SetConsoleMode(handle, before) };
    typed
}

#[cfg(not(any(unix, windows)))]
fn hidden_line() -> Result<String, String> {
    Err(NO_HIDING.into())
}

/// A key from the person. It is not shown, and neither is how long it is.
pub(super) fn hidden(question: &str) -> Result<String, String> {
    eprint!("{question} ");
    let _ = std::io::stderr().flush();
    let typed = hidden_line();
    eprintln!();
    typed
}

fn show(models: &[&ModelInfo]) {
    for (n, m) in models.iter().take(SHOWN).enumerate() {
        eprintln!("  {:>2}  {}  {}", n + 1, m.id, m.line());
    }
    if models.len() > SHOWN {
        eprintln!("  and {} more. Type a part of a name to find one.", models.len() - SHOWN);
    }
}

/// What an answer means for the models that are shown.
#[derive(Debug, PartialEq)]
enum Meant<'a> {
    Model(String),
    These(Vec<&'a ModelInfo>),
    NoSuchNumber,
}

fn meant<'a>(typed: &str, shown: &[&'a ModelInfo], all: &'a [ModelInfo]) -> Meant<'a> {
    if let Ok(n) = typed.parse::<usize>()
        && !shown.is_empty()
    {
        return n.checked_sub(1).and_then(|n| shown.get(n)).map_or(Meant::NoSuchNumber, |m| Meant::Model(m.id.clone()));
    }
    if let Some(m) = all.iter().find(|m| m.id.eq_ignore_ascii_case(typed)) {
        return Meant::Model(m.id.clone());
    }
    let low = typed.to_lowercase();
    let near: Vec<&ModelInfo> = all.iter().filter(|m| m.id.to_lowercase().contains(&low)).collect();
    // A service may take a name that it does not list. The trial finds out.
    if near.is_empty() { Meant::Model(typed.to_owned()) } else { Meant::These(near) }
}

/// Lets the person choose a model by its number, its name or a part of it. Empty means the one it has.
pub(super) fn pick(models: &[ModelInfo], word: &str, now: &str) -> Result<String, String> {
    let mut shown: Vec<&ModelInfo> = models.iter().collect();
    show(&shown);
    loop {
        let keep = if now.is_empty() { String::new() } else { format!(" (Enter for {now})") };
        let typed = line(&if models.is_empty() { format!("Name of the {word}{keep}:") } else { format!("Which {word}? Number or name{keep}:") })?;
        if typed.is_empty() {
            if now.is_empty() {
                continue;
            }
            return Ok(String::new());
        }
        match meant(&typed, &shown, models) {
            Meant::Model(id) => return Ok(id),
            Meant::NoSuchNumber => eprintln!("There is no number {typed}."),
            Meant::These(near) => {
                shown = near;
                show(&shown);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_key_is_read_as_it_was_meant() {
        let read = |keys: &[u8]| unseen(&mut &keys[..]);
        assert_eq!(read(b"sk-one\n").unwrap(), "sk-one");
        assert_eq!(read(b" sk-onx\x7fe \r").unwrap(), "sk-one");
        assert_eq!(read(b"wrong\x15sk-one\n").unwrap(), "sk-one");
        assert!(read(b"sk-o\x03").is_err() && read(b"sk-o").is_err(), "a key that was not finished is not used");
    }

    #[test]
    fn a_model_is_found_by_number_name_or_part() {
        let all: Vec<ModelInfo> = ["big/one", "big/two", "small"].map(|id| ModelInfo { id: id.into(), ..Default::default() }).into();
        let shown: Vec<&ModelInfo> = all.iter().collect();
        assert_eq!(meant("2", &shown, &all), Meant::Model("big/two".into()));
        assert_eq!(meant("0", &shown, &all), Meant::NoSuchNumber);
        assert_eq!(meant("SMALL", &shown, &all), Meant::Model("small".into()));
        assert!(matches!(meant("big", &shown, &all), Meant::These(near) if near.len() == 2));
        assert_eq!(meant("not-listed", &shown, &all), Meant::Model("not-listed".into()));
        assert_eq!(meant("4", &[], &[]), Meant::Model("4".into()));
    }
}
