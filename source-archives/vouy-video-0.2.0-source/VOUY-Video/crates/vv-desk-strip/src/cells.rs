//! The film cut into its scenes and the stretches between them, from the first frame to the last.

use vv_core::Id;
use vv_core::model::Sequence;

/// A scene, or a stretch that belongs to none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub scene: Option<Id>,
    /// The chapter it stands in. A stretch between scenes goes with the scene before it.
    pub chapter: Option<Id>,
    pub start: i64,
    pub end: i64,
}

impl Cell {
    pub fn length(&self) -> i64 {
        self.end - self.start
    }

    pub fn holds(&self, frame: i64) -> bool {
        (self.start..self.end).contains(&frame)
    }
}

/// The end of the last clip or of the last scene.
pub fn film_end(s: &Sequence) -> i64 {
    s.duration().max(s.scenes.last().map_or(0, |x| x.end()))
}

/// Every frame of the film is in one cell. A film without scenes is one cell, an empty film none.
pub fn cells(s: &Sequence) -> Vec<Cell> {
    let end = film_end(s);
    let mut all = Vec::with_capacity(s.scenes.len() + 2);
    let mut at = 0;
    let mut chapter = s.scenes.first().and_then(|x| x.chapter);
    for x in &s.scenes {
        if x.start > at {
            all.push(Cell { scene: None, chapter, start: at, end: x.start });
        }
        chapter = x.chapter;
        all.push(Cell { scene: Some(x.id), chapter, start: x.start, end: x.end() });
        at = x.end();
    }
    if end > at {
        all.push(Cell { scene: None, chapter, start: at, end });
    }
    all
}

/// The scene that counts as chosen: the one under the playhead, else the one before it, else the first.
pub fn chosen(s: &Sequence, frame: i64) -> Option<usize> {
    match s.scenes.partition_point(|x| x.start <= frame) {
        0 => (!s.scenes.is_empty()).then_some(0),
        n => Some(n - 1),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use vv_core::model::{Chapter, Project, Scene};

    /// A film of these scenes, each with its chapter, start and length.
    pub fn film(scenes: &[(Option<Id>, i64, i64)]) -> Sequence {
        let mut s = (**Project::new("Test").active()).clone();
        let mut chapters: Vec<Id> = scenes.iter().filter_map(|x| x.0).collect();
        chapters.dedup();
        s.chapters = chapters.into_iter().map(|id| Chapter { id, name: format!("Chapter {id}") }).collect();
        s.scenes = scenes
            .iter()
            .enumerate()
            .map(|(i, x)| Scene { id: 100 + i as Id, name: format!("Scene {}", i + 1), start: x.1, duration: x.2, chapter: x.0, note: String::new() })
            .collect();
        s
    }

    #[test]
    fn cells_cover_the_film_without_holes() {
        let s = film(&[(Some(1), 10, 20), (Some(1), 30, 5), (Some(2), 50, 10)]);
        let all = cells(&s);
        assert_eq!(all.iter().map(|c| (c.scene, c.chapter, c.start, c.end)).collect::<Vec<_>>(), [
            (None, Some(1), 0, 10),
            (Some(100), Some(1), 10, 30),
            (Some(101), Some(1), 30, 35),
            (None, Some(1), 35, 50),
            (Some(102), Some(2), 50, 60),
        ]);
        assert_eq!(cells(&film(&[])), []);
    }

    #[test]
    fn a_scene_is_chosen_wherever_the_playhead_is() {
        let s = film(&[(None, 10, 20), (None, 40, 5)]);
        assert_eq!([0, 10, 29, 35, 40, 99].map(|f| chosen(&s, f)), [Some(0), Some(0), Some(0), Some(0), Some(1), Some(1)]);
        assert_eq!(chosen(&film(&[]), 3), None);
    }
}
