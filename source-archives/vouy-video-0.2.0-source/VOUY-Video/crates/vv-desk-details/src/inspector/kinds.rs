//! What the right side shows for each kind of selection, in which order, and how many of the rows fit (`docs/design.md`,
//! 3.8). Rows are cut from the end; the rest is in All settings.

use vv_core::Project;
use vv_core::model::{Clip, Content, MediaKind, Track, TrackKind};

/// The kinds of clips that have rows of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Picture,
    Photo,
    /// Several clips in one.
    Nested,
    Title,
    /// Something the program draws: a colour, a shape, a counter.
    Drawn,
    Caption,
    Sound,
    Look,
    /// A clip of several cameras.
    Cameras,
    /// The camera that looks at clips with depth.
    Eye,
    /// Holds other clips and shows nothing itself.
    Holder,
}

#[cfg(test)]
impl Kind {
    pub const ALL: [Kind; 11] = {
        use Kind::*;
        [Picture, Photo, Nested, Title, Drawn, Caption, Sound, Look, Cameras, Eye, Holder]
    };
}

pub fn kind_of(p: &Project, track: &Track, clip: &Clip) -> Kind {
    if track.kind == TrackKind::Audio {
        return Kind::Sound;
    }
    match &clip.content {
        Content::Media { media } => match p.media(*media).map(|m| m.kind) {
            Some(MediaKind::Image) => Kind::Photo,
            _ => Kind::Picture,
        },
        Content::Sequence { .. } if p.title_of(clip).is_some() => Kind::Title,
        Content::Sequence { .. } => Kind::Nested,
        Content::Generator { kind } if kind == "title" => Kind::Title,
        Content::Generator { .. } => Kind::Drawn,
        Content::Caption { .. } => Kind::Caption,
        Content::Adjustment => Kind::Look,
        Content::Multicam { .. } => Kind::Cameras,
        Content::Camera => Kind::Eye,
        Content::Null => Kind::Holder,
    }
}

/// A row of the right side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    /// The words of a title or a caption. Higher than the other rows.
    Text,
    /// Which text of a title the next rows are about. Only for a title with several.
    Layer,
    In,
    Out,
    Length,
    Size,
    Position,
    Rotation,
    Opacity,
    Speed,
    Font,
    /// The size of the letters.
    Letters,
    /// Low, middle or high.
    Place,
    /// Words light up as they are spoken.
    Lights,
    Level,
    FadeIn,
    FadeOut,
    /// How strong a look is.
    Strength,
    Camera,
    SoundFrom,
    /// The settings of what the clip draws, in their order.
    Own(usize),
}

/// The most rows of the right side.
pub const MOST: usize = 8;

impl Row {
    /// The rows of time stand first, with a gap after them.
    pub fn is_time(self) -> bool {
        matches!(self, Row::In | Row::Out | Row::Length)
    }
}

/// The rows of one clip of a kind.
pub fn rows(kind: Kind) -> &'static [Row] {
    use Row::*;
    match kind {
        Kind::Picture | Kind::Nested => &[In, Out, Length, Size, Position, Rotation, Opacity, Speed],
        Kind::Photo => &[In, Out, Length, Size, Position, Rotation, Opacity],
        Kind::Title => &[Text, In, Out, Length, Layer, Font, Letters, Position, Opacity],
        Kind::Drawn => &[In, Out, Length, Own(0), Own(1), Size, Position, Opacity],
        Kind::Caption => &[Text, In, Out, Font, Letters, Place, Lights],
        Kind::Sound => &[In, Out, Length, Level, FadeIn, FadeOut, Speed],
        Kind::Look => &[In, Out, Length, Strength],
        Kind::Cameras => &[In, Out, Length, Camera, SoundFrom],
        Kind::Eye => &[In, Out, Length, Own(0), Own(1), Own(2), Own(3), Own(5)],
        Kind::Holder => &[In, Out, Length, Size, Position, Rotation],
    }
}

/// The rows of a clip as they are for it: a title with one text has no choice of a text.
pub fn rows_of(kind: Kind, texts: usize) -> Vec<Row> {
    rows(kind).iter().copied().filter(|r| *r != Row::Layer || texts > 1).collect()
}

/// The rows that several clips share. Clips that lie one after the other on a track cannot begin or end together, so
/// their length comes first. A setting of what a clip draws is shared by clips of one kind only.
pub fn shared(kinds: &[Kind], one_after_another: bool) -> Vec<Row> {
    let Some((first, others)) = kinds.split_first() else { return vec![] };
    let has = |k: &Kind, r: Row| rows(*k).contains(&r) && !(matches!(r, Row::Own(_)) && k != first);
    rows(*first)
        .iter()
        .copied()
        .filter(|r| !matches!(r, Row::Text | Row::Layer | Row::Camera | Row::SoundFrom))
        .filter(|r| !one_after_another || !matches!(r, Row::In | Row::Out))
        .filter(|r| others.iter().all(|k| has(k, *r)))
        .collect()
}

/// The room for the rows and what they take of it.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub height: f32,
    pub row: f32,
    /// Between the rows of time and the others.
    pub gap: f32,
    /// The field for the words with the space under it.
    pub text: f32,
}

/// What stands before a row: the gap where the rows of time begin or end.
pub fn gap_before(rows: &[Row], i: usize) -> bool {
    i > 0 && rows[i].is_time() != rows[i - 1].is_time() && rows[i - 1] != Row::Text
}

/// How many of the rows fit, from the first on. The first one always stays.
pub fn fits(rows: &[Row], room: &Room) -> usize {
    let mut at = 0.;
    let high = |i: usize| if rows[i] == Row::Text { room.text } else { room.row };
    let n = (0..rows.len().min(MOST)).take_while(|i| {
        at += high(*i) + if gap_before(rows, *i) { room.gap } else { 0. };
        at <= room.height + 0.5
    });
    n.count().max(1).min(rows.len())
}

#[cfg(test)]
mod tests {
    use super::Row::*;
    use super::*;

    /// The rows of the two sets of sizes. The heights are those of the side with the tools under it: 1680 by 1050,
    /// 1366 by 768, and a side that somebody made very low.
    const NORMAL: Room = Room { height: 400., row: 28., gap: 10., text: 82. };
    const SMALL: Room = Room { height: 190., row: 24., gap: 6., text: 78. };

    fn seen(kind: Kind, texts: usize, room: &Room) -> Vec<Row> {
        let mut r = rows_of(kind, texts);
        r.truncate(fits(&r, room));
        r
    }

    #[test]
    fn the_rows_stand_in_the_order_of_the_design() {
        assert_eq!(seen(Kind::Picture, 0, &NORMAL), [In, Out, Length, Size, Position, Rotation, Opacity, Speed]);
        assert_eq!(seen(Kind::Nested, 0, &NORMAL), seen(Kind::Picture, 0, &NORMAL));
        assert_eq!(seen(Kind::Photo, 0, &NORMAL), [In, Out, Length, Size, Position, Rotation, Opacity], "a photo has no speed");
        assert_eq!(seen(Kind::Title, 1, &NORMAL), [Text, In, Out, Length, Font, Letters, Position, Opacity]);
        assert_eq!(seen(Kind::Title, 2, &NORMAL), [Text, In, Out, Length, Layer, Font, Letters, Position], "at most eight");
        assert_eq!(seen(Kind::Caption, 0, &NORMAL), [Text, In, Out, Font, Letters, Place, Lights]);
        assert_eq!(seen(Kind::Sound, 0, &NORMAL), [In, Out, Length, Level, FadeIn, FadeOut, Speed]);
        assert_eq!(seen(Kind::Look, 0, &NORMAL), [In, Out, Length, Strength]);
        assert_eq!(seen(Kind::Cameras, 0, &NORMAL), [In, Out, Length, Camera, SoundFrom]);
    }

    #[test]
    fn a_low_side_cuts_the_rows_from_the_end() {
        // 190 holds seven rows of 24 and one gap of 6, and with the field for the words four and a gap.
        assert_eq!(seen(Kind::Picture, 0, &SMALL), [In, Out, Length, Size, Position, Rotation, Opacity]);
        assert_eq!(seen(Kind::Title, 1, &SMALL), [Text, In, Out, Length, Font]);
        assert_eq!(seen(Kind::Caption, 0, &SMALL), [Text, In, Out, Font, Letters], "72 for the time and the gap, and two more");
        assert_eq!(seen(Kind::Sound, 0, &SMALL), [In, Out, Length, Level, FadeIn, FadeOut, Speed]);
        assert_eq!(seen(Kind::Look, 0, &SMALL), [In, Out, Length, Strength]);
        for kind in Kind::ALL {
            for (texts, set) in [(1, &NORMAL), (3, &NORMAL), (1, &SMALL), (3, &SMALL)] {
                let all = rows_of(kind, texts);
                let mut before = 0;
                for height in 0..500 {
                    let n = fits(&all, &Room { height: height as f32, ..*set });
                    assert!(n >= before && n >= 1 && n <= all.len().min(MOST), "{kind:?} at {height}");
                    before = n;
                }
                assert_eq!(before, all.len().min(MOST), "{kind:?}: with room there is every row");
            }
        }
    }

    #[test]
    fn no_row_stands_twice_and_the_time_stays_together() {
        for kind in Kind::ALL {
            let all = rows_of(kind, 2);
            for (i, r) in all.iter().enumerate() {
                assert!(!all[i + 1..].contains(r), "{kind:?}: {r:?} stands twice");
            }
            assert!((0..all.len()).filter(|i| gap_before(&all, *i)).count() <= 1, "{kind:?}: one gap");
        }
    }

    #[test]
    fn several_clips_show_what_they_share() {
        assert_eq!(shared(&[Kind::Picture, Kind::Photo], true), [Length, Size, Position, Rotation, Opacity]);
        assert_eq!(shared(&[Kind::Picture, Kind::Picture], false), [In, Out, Length, Size, Position, Rotation, Opacity, Speed]);
        assert_eq!(shared(&[Kind::Sound, Kind::Sound], true), [Length, Level, FadeIn, FadeOut, Speed]);
        assert_eq!(shared(&[Kind::Picture, Kind::Sound], true), [Length, Speed]);
        assert_eq!(shared(&[Kind::Title, Kind::Title], true), [Length, Font, Letters, Position, Opacity], "not the words");
        assert_eq!(shared(&[Kind::Title, Kind::Caption], true), [Font, Letters]);
        assert_eq!(shared(&[Kind::Drawn, Kind::Drawn], true)[..2], [Length, Own(0)]);
        assert!(!shared(&[Kind::Drawn, Kind::Eye], true).contains(&Own(0)));
        assert_eq!(shared(&[], true), []);
    }
}
