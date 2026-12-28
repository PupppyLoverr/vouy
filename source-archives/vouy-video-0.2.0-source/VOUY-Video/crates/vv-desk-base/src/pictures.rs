//! Thumbnails kept ready for drawing. Every panel that shows media has its own [`Thumbs`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use gpui::{App, RenderImage};
use vv_core::Id;
use vv_engine::Session;
use vv_engine::media::Moment;
use vv_frame::Frame;

use crate::ui::{drop_picture, to_image};

/// How many are kept on the graphics card.
const KEPT: usize = 700;
/// How many are taken over in one frame, so that scrolling stays smooth.
const PER_FRAME: usize = 10;

/// What a picture shows: a time in milliseconds of a file by itself, or (after `true`) a frame and the step of a
/// [`Moment`] along a clip.
type Key = (bool, i64, i64);

struct Slot {
    image: Arc<RenderImage>,
    used: u64,
}

/// The pictures of one media item. It can change its file, and other projects use the same numbers for other files.
#[derive(Default)]
struct Film {
    path: String,
    list: BTreeMap<Key, Slot>,
}

/// Thumbnails that were drawn lately, by media and time in milliseconds. Call `begin` before a frame is drawn and `end`
/// after it.
pub struct Thumbs {
    /// The height they are asked for in, in pixels.
    height: usize,
    media: HashMap<Id, Film>,
    /// Pictures of files that were exchanged, until the next frame is done.
    gone: Vec<Arc<RenderImage>>,
    count: usize,
    turn: u64,
    taken: usize,
    /// Media without a file, asked once until something changes.
    offline: HashMap<Id, bool>,
    /// True when some thumbnails had to wait for the next frame.
    pub waiting: bool,
}

/// Rounds a time so that zooming asks for few new pictures. `span` is the time one tile covers.
pub fn round_time(seconds: f64, span: f64) -> f64 {
    let step = 2_f64.powf(span.max(0.05).log2().floor());
    (seconds.max(0.) / step).floor() * step
}

/// Of the pictures between two places the one that is nearest to `key`.
fn nearest<V>(list: &BTreeMap<Key, V>, key: Key, (from, to): (i64, i64)) -> Option<Key> {
    let (from, to) = ((key.0, from, i64::MIN), (key.0, to, i64::MAX));
    if from > to {
        return None;
    }
    let at = key.clamp(from, to);
    let near = [list.range(from..at).next_back(), list.range(at..=to).next()];
    near.into_iter().flatten().map(|(k, _)| *k).min_by_key(|k| k.1.abs_diff(key.1))
}

impl Thumbs {
    pub fn new(height: usize) -> Self {
        Self { height, media: HashMap::new(), gone: vec![], count: 0, turn: 0, taken: 0, offline: HashMap::new(), waiting: false }
    }

    pub fn begin(&mut self) {
        self.turn += 1;
        self.taken = 0;
        self.waiting = false;
    }

    /// The picture for a time, or the nearest one that is ready while it is being made.
    pub fn get(&mut self, session: &Session, media: Id, seconds: f64) -> Option<Arc<RenderImage>> {
        let ms = (seconds * 1000.).round() as i64;
        self.find(session, media, (false, ms, 0), |height| session.thumbnail(media, seconds, height), || (0, i64::MAX))
    }

    /// The picture for a moment along a clip. While it is being made, the nearest one from the same stretch of the file,
    /// whose first and last frame `stretch` tells, and otherwise nothing: a picture from elsewhere would be a lie.
    pub fn get_at(&mut self, session: &Session, moment: Moment, stretch: impl FnOnce() -> (i64, i64)) -> Option<Arc<RenderImage>> {
        self.find(session, moment.media, (true, moment.frame, moment.step), |height| session.thumbnail_at(&moment, height), stretch)
    }

    fn find(&mut self, session: &Session, media: Id, key: Key, ask: impl FnOnce(usize) -> Option<Arc<Frame>>, stretch: impl FnOnce() -> (i64, i64)) -> Option<Arc<RenderImage>> {
        let turn = self.turn;
        let project = session.project();
        let path = &project.media(media)?.path;
        let film = self.media.entry(media).or_default();
        if film.path != *path {
            self.count -= film.list.len();
            self.gone.extend(std::mem::take(&mut film.list).into_values().map(|s| s.image));
            film.path = path.clone();
        }
        let list = &mut film.list;
        if let Some(s) = list.get_mut(&key) {
            s.used = turn;
            return Some(s.image.clone());
        }
        if self.taken < PER_FRAME {
            if let Some(image) = ask(self.height).and_then(|f| to_image(&f)) {
                self.taken += 1;
                self.count += 1;
                list.insert(key, Slot { image: image.clone(), used: turn });
                return Some(image);
            }
        } else {
            self.waiting = true;
        }
        let k = nearest(list, key, stretch())?;
        let s = list.get_mut(&k)?;
        s.used = turn;
        Some(s.image.clone())
    }

    pub fn offline(&mut self, session: &Session, media: Id) -> bool {
        *self.offline.entry(media).or_insert_with(|| session.is_offline(media))
    }

    /// Looks again which files are there.
    pub fn recheck(&mut self) {
        self.offline.clear();
    }

    /// Lets go of pictures that were not drawn for the longest time.
    pub fn end(&mut self, cx: &mut App) {
        self.gone.drain(..).for_each(|i| drop_picture(i, cx));
        if self.count <= KEPT {
            return;
        }
        let mut all: Vec<(u64, Id, Key)> = self.media.iter().flat_map(|(m, f)| f.list.iter().map(|(k, s)| (s.used, *m, *k))).filter(|s| s.0 < self.turn).collect();
        all.sort_unstable();
        for (_, m, k) in all.into_iter().take(self.count - KEPT * 3 / 4) {
            if let Some(s) = self.media.get_mut(&m).and_then(|f| f.list.remove(&k)) {
                self.count -= 1;
                drop_picture(s.image, cx);
            }
        }
    }

    /// Lets go of everything that belongs to other media, after another project was opened.
    pub fn keep(&mut self, there: &HashSet<Id>, cx: &mut App) {
        self.recheck();
        let gone: Vec<Id> = self.media.keys().filter(|m| !there.contains(m)).copied().collect();
        for m in gone {
            for (_, s) in self.media.remove(&m).unwrap_or_default().list {
                self.count -= 1;
                drop_picture(s.image, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_zooms_share_thumbnails() {
        assert_eq!(round_time(7.9, 2.1), round_time(7.9, 3.9));
        assert_eq!(round_time(7.9, 2.), 6.);
        assert_eq!(round_time(0.3, 0.), 0.28125);
        assert_eq!(round_time(-1., 1.), 0.);
    }
    #[test]
    fn a_picture_that_is_missing_borrows_only_from_its_own_stretch() {
        let list: BTreeMap<Key, ()> = [(false, 100, 0), (true, 40, 8), (true, 96, 8), (true, 300, 1)].into_iter().map(|k| (k, ())).collect();
        assert_eq!(nearest(&list, (true, 100, 4), (90, 130)), Some((true, 96, 8)));
        assert_eq!(nearest(&list, (true, 100, 4), (100, 130)), None, "nothing of this stretch is ready");
        assert_eq!(nearest(&list, (true, 280, 4), (0, 1000)), Some((true, 300, 1)));
        assert_eq!(nearest(&list, (false, 5000, 0), (0, i64::MAX)), Some((false, 100, 0)), "a file by itself takes any");
        assert_eq!(nearest(&list, (true, 100, 4), (130, 90)), None);
    }
}
