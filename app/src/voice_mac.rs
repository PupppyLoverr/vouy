//! The bridge to `apple/voice.swift`.
use super::{Event, Install, emit};
use super::sherpa::{Ear, Take};
use std::ffi::{CStr, CString, c_char};
use std::sync::{Arc, Mutex, Once};

unsafe extern "C" {
    fn vouy_voice_live_events(f: Option<extern "C" fn(i32, u64, f32, *const c_char)>);
    fn vouy_voice_live_start(language: *const c_char, epoch: u64);
    fn vouy_voice_live_mute(on: i32);
    fn vouy_voice_live_flush(id: u64);
    fn vouy_voice_live_say(language: *const c_char, text: *const c_char, turn: u64);
    fn vouy_voice_live_natural(language: *const c_char) -> i32;
    fn vouy_voice_stop();
    fn vouy_voice_stop_speaking();
}

static SHERPA: Mutex<Option<(Arc<Ear>, Take, String)>> = Mutex::new(None);

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', " ")).unwrap_or_default()
}

/// `id` is the epoch, the flush or the turn, depending on the kind.
extern "C" fn event(kind: i32, id: u64, value: f32, text: *const c_char) {
    let text = if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() };
    match kind {
        0 => emit(id, Event::Sound { rms: value, voiced: None }),
        1 => emit(id, Event::Partial(text)),
        2 => {
            let epoch = super::core().epoch;
            emit(epoch, Event::Flushed { id, text });
        }
        3 => emit(id, Event::Ready { echo_free: value > 0. }),
        4 => emit(id, Event::Failed(text)),
        5 => super::spoken(id),
        _ => {}
    }
}

fn ready() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe { vouy_voice_live_events(Some(event)) });
}

pub fn start(language: &str, epoch: u64) {
    ready();
    let language = c(language);
    unsafe { vouy_voice_live_start(language.as_ptr(), epoch) }
}

pub fn stop() {
    unsafe { vouy_voice_stop() }
}

pub fn mute(on: bool) {
    unsafe { vouy_voice_live_mute(on as i32) }
}

pub fn flush(id: u64) {
    unsafe { vouy_voice_live_flush(id) }
}

pub fn say(language: &str, text: &str, turn: u64) {
    ready();
    unsafe { vouy_voice_live_say(c(language).as_ptr(), c(text).as_ptr(), turn) }
}

pub fn hush() {
    unsafe { vouy_voice_stop_speaking() }
}

pub fn needs_model() -> Option<bool> {
    Some(super::install_files::files().is_none())
}

pub fn install(language: &str) {
    let _ = language;
    super::install_files::start(super::tell);
}

pub fn install_status() -> Install {
    super::install_files::status()
}

pub fn natural_voice(language: &str) -> bool {
    unsafe { vouy_voice_live_natural(c(language).as_ptr()) != 0 }
}

pub fn shutdown() {}

#[unsafe(no_mangle)]
pub extern "C" fn vouy_sherpa_available() -> i32 {
    super::install_files::files().is_some() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn vouy_sherpa_start(language: *const c_char) -> i32 {
    if language.is_null() {
        return 0;
    }
    let language = unsafe { CStr::from_ptr(language) }.to_string_lossy();
    let Some(files) = super::install_files::files() else { return 0 };
    let Ok(ear) = Ear::new(&files) else { return 0 };
    let ear = Arc::new(ear);
    let take = ear.take(language.split('-').next().unwrap_or("en"));
    *SHERPA.lock().unwrap_or_else(|e| e.into_inner()) = Some((ear, take, language.into_owned()));
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn vouy_sherpa_feed(samples: *const f32, count: usize, output: *mut c_char, capacity: usize) -> usize {
    if samples.is_null() {
        return 0;
    }
    let samples = unsafe { std::slice::from_raw_parts(samples, count) };
    let mut state = SHERPA.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, take, _)) = state.as_mut() else { return 0 };
    take.feed(samples).map_or(0, |text| copy_text(text, output, capacity))
}

#[unsafe(no_mangle)]
pub extern "C" fn vouy_sherpa_flush(output: *mut c_char, capacity: usize) -> usize {
    let mut state = SHERPA.lock().unwrap_or_else(|e| e.into_inner());
    let Some((ear, take, language)) = state.as_mut() else { return 0 };
    let next = ear.take(language.split('-').next().unwrap_or("en"));
    let text = std::mem::replace(take, next).end();
    copy_text(&text, output, capacity)
}

#[unsafe(no_mangle)]
pub extern "C" fn vouy_sherpa_stop() {
    *SHERPA.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn copy_text(text: &str, output: *mut c_char, capacity: usize) -> usize {
    if output.is_null() || capacity == 0 {
        return 0;
    }
    let mut size = text.len().min(capacity - 1);
    while !text.is_char_boundary(size) {
        size -= 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(text.as_ptr(), output.cast(), size);
        *output.add(size) = 0;
    }
    size
}
