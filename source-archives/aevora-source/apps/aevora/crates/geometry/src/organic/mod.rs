mod apart;
mod forces;
mod unfold;

use std::ops::Range;

/// A thing to place, by its centre and size.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Body {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Stays where it is and still pushes and pulls the others.
    pub fixed: bool,
}

/// A body farther out than this counts as having no place.
const FAR: f64 = 1e12;

/// Pulls linked bodies together and pushes the rest apart until no two are
/// closer than `gap`, which holds when the boxes are `gap` apart sideways or
/// up and down. The same input always gives the same result.
///
/// Fixed bodies never move, so two of them can stay too close. With none
/// fixed, the average of the centres stays where it was. Bodies without a
/// usable place start in the middle. Links to nowhere are left out.
pub fn organic(bodies: &mut [Body], links: &[(u32, u32)], gap: f64) {
    let gap = usable(gap).clamp(0.0, FAR);
    let mut scene = Scene::new(bodies, links);
    if scene.members.len() > 1 && scene.fixed.contains(&false) {
        forces::arrange(&mut scene, gap);
        apart::separate(&mut scene, gap);
    }
    scene.write(bodies);
}

fn usable(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

/// The bodies that take part, with linked ones next to each other. Places are
/// relative to `middle`.
struct Scene {
    members: Vec<usize>,
    middle: (f64, f64),
    x: Vec<f64>,
    y: Vec<f64>,
    w: Vec<f64>,
    h: Vec<f64>,
    fixed: Vec<bool>,
    links: Vec<(usize, usize)>,
    near: Vec<Vec<usize>>,
    /// Runs of members that hang together through links.
    groups: Vec<Range<usize>>,
}

impl Scene {
    fn new(bodies: &[Body], links: &[(u32, u32)]) -> Self {
        let has_place = |b: &Body| b.x.abs() <= FAR && b.y.abs() <= FAR;
        let stays = |b: &Body| b.fixed && b.x.is_finite() && b.y.is_finite();
        let takes_part: Vec<bool> = bodies.iter().map(|b| has_place(b) || !stays(b)).collect();
        let near = neighbours(&takes_part, links);
        let (members, groups) = groups(&takes_part, &near);

        let mut slot = vec![0; bodies.len()];
        members.iter().enumerate().for_each(|(at, &i)| slot[i] = at);
        let near: Vec<Vec<usize>> = members.iter().map(|&i| near[i].iter().map(|&j| slot[j]).collect()).collect();
        let links =
            near.iter().enumerate().flat_map(|(a, near)| near.iter().filter(move |b| a < **b).map(move |b| (a, *b)));

        let placed: Vec<&Body> = members.iter().map(|&i| &bodies[i]).filter(|b| has_place(b)).collect();
        let count = placed.len().max(1) as f64;
        let middle = (placed.iter().map(|b| b.x / count).sum(), placed.iter().map(|b| b.y / count).sum());
        let column = |pick: &dyn Fn(&Body) -> f64| members.iter().map(|&i| pick(&bodies[i])).collect::<Vec<f64>>();
        Self {
            links: links.collect(),
            x: column(&|b| if has_place(b) { b.x - middle.0 } else { 0.0 }),
            y: column(&|b| if has_place(b) { b.y - middle.1 } else { 0.0 }),
            w: column(&|b| usable(b.w).clamp(0.0, FAR)),
            h: column(&|b| usable(b.h).clamp(0.0, FAR)),
            fixed: members.iter().map(|&i| stays(&bodies[i])).collect(),
            members,
            middle,
            near,
            groups,
        }
    }

    fn write(self, bodies: &mut [Body]) {
        let (mut x, mut y) = self.middle;
        if !self.fixed.contains(&true) {
            let count = self.members.len().max(1) as f64;
            x -= self.x.iter().sum::<f64>() / count;
            y -= self.y.iter().sum::<f64>() / count;
        }
        for (at, &i) in self.members.iter().enumerate().filter(|(at, _)| !self.fixed[*at]) {
            (bodies[i].x, bodies[i].y) = (self.x[at] + x, self.y[at] + y);
        }
    }
}

fn neighbours(takes_part: &[bool], links: &[(u32, u32)]) -> Vec<Vec<usize>> {
    let mut near = vec![Vec::new(); takes_part.len()];
    let known = |i: usize| takes_part.get(i).is_some_and(|part| *part);
    for (a, b) in links.iter().map(|(a, b)| (*a as usize, *b as usize)) {
        if a != b && known(a) && known(b) {
            near[a].push(b);
            near[b].push(a);
        }
    }
    for near in &mut near {
        near.sort_unstable();
        near.dedup();
    }
    near
}

fn groups(takes_part: &[bool], near: &[Vec<usize>]) -> (Vec<usize>, Vec<Range<usize>>) {
    let mut seen: Vec<bool> = takes_part.iter().map(|part| !part).collect();
    let (mut members, mut groups) = (Vec::new(), Vec::new());
    for start in 0..near.len() {
        if seen[start] {
            continue;
        }
        let first = members.len();
        seen[start] = true;
        members.push(start);
        let mut at = first;
        while let Some(&i) = members.get(at) {
            at += 1;
            for &j in &near[i] {
                if !seen[j] {
                    seen[j] = true;
                    members.push(j);
                }
            }
        }
        groups.push(first..members.len());
    }
    (members, groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::Dice;

    fn body(x: f64, y: f64, w: f64, h: f64) -> Body {
        Body { x, y, w, h, fixed: false }
    }

    fn cards(dice: &mut Dice, count: usize, spread: f64) -> Vec<Body> {
        let mut card = || {
            let size = if dice.roll() < 0.15 { (320.0, 240.0) } else { (160.0 + dice.roll() * 80.0, 80.0) };
            body(dice.around(spread), dice.around(spread), size.0, size.1)
        };
        (0..count).map(|_| card()).collect()
    }

    fn tree(count: u32) -> Vec<(u32, u32)> {
        (1..count).map(|i| ((i - 1) / 3, i)).collect()
    }

    fn mesh(side: u32) -> Vec<(u32, u32)> {
        let at = |x: u32, y: u32| y * side + x;
        let across = (0..side).flat_map(|y| (1..side).map(move |x| (at(x - 1, y), at(x, y))));
        let down = (1..side).flat_map(|y| (0..side).map(move |x| (at(x, y - 1), at(x, y))));
        across.chain(down).collect()
    }

    /// Pairs that are closer than `gap` both sideways and up and down.
    fn too_close(bodies: &[Body], gap: f64) -> Vec<(usize, usize)> {
        let close = |a: &Body, b: &Body| {
            (a.x - b.x).abs() < (a.w + b.w) / 2.0 + gap && (a.y - b.y).abs() < (a.h + b.h) / 2.0 + gap
        };
        let pairs = (0..bodies.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
        pairs.filter(|(a, b)| close(&bodies[*a], &bodies[*b])).collect()
    }

    fn crossings(bodies: &[Body], links: &[(u32, u32)]) -> usize {
        let side = |a: u32, b: u32, c: u32| {
            let [a, b, c] = [a, b, c].map(|i| bodies[i as usize]);
            (b.x - a.x) * (c.y - a.y) > (b.y - a.y) * (c.x - a.x)
        };
        let cross = |(a, b): (u32, u32), (c, d): (u32, u32)| {
            let apart = a != c && a != d && b != c && b != d;
            apart && side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b)
        };
        (0..links.len()).map(|i| links[..i].iter().filter(|other| cross(**other, links[i])).count()).sum()
    }

    fn middle(bodies: &[Body]) -> (f64, f64) {
        let count = bodies.len() as f64;
        (bodies.iter().map(|b| b.x).sum::<f64>() / count, bodies.iter().map(|b| b.y).sum::<f64>() / count)
    }

    #[test]
    fn nothing_and_a_single_body_stay_as_they_are() {
        organic(&mut [], &[(0, 1)], 10.0);
        let mut one = [body(12.3, -4.5, 100.0, 50.0)];
        organic(&mut one, &[(0, 0), (0, 9)], 10.0);
        assert_eq!(one, [body(12.3, -4.5, 100.0, 50.0)]);
    }

    #[test]
    fn no_two_bodies_end_up_closer_than_the_gap() {
        let mut dice = Dice::new(3);
        for count in [2, 3, 4, 9, 40, 150] {
            for (links, gap) in [(vec![], 0.0), (tree(count), 24.0), (vec![(0, 1); 5], 80.0)] {
                for spread in [0.0, 30.0, 5000.0] {
                    let mut bodies = cards(&mut dice, count as usize, spread);
                    organic(&mut bodies, &links, gap);
                    assert_eq!(too_close(&bodies, gap), [], "{count} bodies over {spread}");
                }
            }
        }
    }

    #[test]
    fn sizes_from_nothing_to_enormous_do_not_overlap() {
        let mut dice = Dice::new(4);
        let sizes = [0.0, 4.0, 200.0, 5000.0, 1e6];
        let mut bodies: Vec<Body> =
            (0..60).map(|i| body(dice.around(900.0), dice.around(900.0), sizes[i % 5], sizes[i / 5 % 5])).collect();
        organic(&mut bodies, &tree(60), 16.0);
        assert_eq!(too_close(&bodies, 16.0), []);
    }

    #[test]
    fn bodies_in_the_same_place_are_spread_out_evenly() {
        let mut bodies = vec![body(70.0, 70.0, 100.0, 100.0); 200];
        organic(&mut bodies, &[], 20.0);
        assert_eq!(too_close(&bodies, 20.0), []);
        let furthest = bodies.iter().map(|b| (b.x - 70.0).hypot(b.y - 70.0)).fold(0.0, f64::max);
        assert!(furthest < 200f64.sqrt() * 120.0, "{furthest}");
    }

    #[test]
    fn the_common_centre_stays_where_it_was() {
        let mut dice = Dice::new(5);
        for at in [0.0, -7e4, 1e9] {
            let mut bodies = cards(&mut dice, 50, 2000.0);
            bodies.iter_mut().for_each(|b| b.x += at);
            let before = middle(&bodies);
            organic(&mut bodies, &tree(50), 24.0);
            let after = middle(&bodies);
            assert!((before.0 - after.0).abs() < 1e-5 && (before.1 - after.1).abs() < 1e-5, "{before:?} {after:?}");
            assert_eq!(too_close(&bodies, 24.0), []);
        }
    }

    #[test]
    fn fixed_bodies_do_not_move_and_draw_their_relatives_near() {
        let mut dice = Dice::new(6);
        let mut bodies = cards(&mut dice, 40, 600.0);
        for (i, x) in [(0, -4000.0), (1, 4000.0)] {
            bodies[i] = Body { x, y: 100.0, fixed: true, ..bodies[i] };
        }
        let links: Vec<(u32, u32)> = (2..40).map(|i| (i % 2, i)).collect();
        let before = bodies.clone();
        organic(&mut bodies, &links, 24.0);
        assert_eq!(bodies[..2], before[..2]);
        assert_eq!(too_close(&bodies, 24.0), []);
        for (i, b) in bodies.iter().enumerate().skip(2) {
            assert!((b.x - bodies[i % 2].x).abs() < 2500.0, "{i} is at {}", b.x);
        }
    }

    #[test]
    fn two_fixed_bodies_may_overlap_and_the_rest_still_gets_out_of_their_way() {
        let wall = |x: f64| Body { fixed: true, ..body(x, 0.0, 500.0, 500.0) };
        let mut bodies = vec![wall(0.0), wall(100.0), body(50.0, 0.0, 80.0, 80.0), body(50.0, 0.0, 80.0, 80.0)];
        organic(&mut bodies, &[(0, 2), (0, 1)], 10.0);
        assert_eq!((bodies[0], bodies[1]), (wall(0.0), wall(100.0)));
        assert_eq!(too_close(&bodies, 10.0), [(0, 1)]);

        let mut walls = [wall(0.0), wall(100.0)];
        organic(&mut walls, &[(0, 1)], 10.0);
        assert_eq!(walls, [wall(0.0), wall(100.0)]);
    }

    #[test]
    fn a_free_body_finds_its_way_out_of_a_ring_of_fixed_ones() {
        let mut bodies: Vec<Body> = (0..25)
            .map(|i| Body { fixed: true, ..body(f64::from(i % 5) * 110.0, f64::from(i / 5) * 110.0, 100.0, 100.0) })
            .collect();
        for _ in 0..12 {
            bodies.push(body(220.0, 220.0, 60.0, 60.0));
        }
        let links: Vec<(u32, u32)> = (25..37).map(|i| (12, i)).collect();
        organic(&mut bodies, &links, 20.0);
        let near_free = too_close(&bodies, 20.0).into_iter().filter(|(_, b)| *b >= 25).count();
        assert_eq!(near_free, 0);
    }

    #[test]
    fn the_same_input_gives_the_same_result_and_broken_links_change_nothing() {
        let mut dice = Dice::new(7);
        let start = cards(&mut dice, 60, 900.0);
        let (mut a, mut b) = (start.clone(), start);
        organic(&mut a, &tree(60), 24.0);
        let mut links = tree(60);
        links.extend(tree(60).iter().map(|(a, b)| (*b, *a)));
        links.extend([(3, 3), (0, 60), (u32::MAX, 1), (u32::MAX, u32::MAX)]);
        links.reverse();
        organic(&mut b, &links, 24.0);
        assert_eq!(a, b);
    }

    #[test]
    fn linked_bodies_end_up_closer_than_the_rest() {
        let mut dice = Dice::new(8);
        let mut bodies = cards(&mut dice, 80, 3000.0);
        let links: Vec<(u32, u32)> = (0..80).filter(|i| i % 8 != 0).map(|i| (i / 8 * 8, i)).collect();
        organic(&mut bodies, &links, 24.0);
        let far = |a: usize, b: usize| (bodies[a].x - bodies[b].x).hypot(bodies[a].y - bodies[b].y);
        let linked = links.iter().map(|(a, b)| far(*a as usize, *b as usize)).sum::<f64>() / links.len() as f64;
        let any = (0..80).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| far(a, b)).sum::<f64>() / 3160.0;
        assert!(linked * 3.0 < any, "{linked} {any}");
    }

    #[test]
    fn a_tangle_is_opened_up() {
        let mut dice = Dice::new(9);
        for (links, count) in [(mesh(7), 49), (tree(40), 40), ((1..30).map(|i| (i - 1, i)).collect(), 30)] {
            let mut bodies = cards(&mut dice, count, 1500.0);
            let before = crossings(&bodies, &links);
            organic(&mut bodies, &links, 24.0);
            let after = crossings(&bodies, &links);
            assert!(before > 60 && after <= 3, "{count} bodies: {before} crossings became {after}");
        }
    }

    #[test]
    fn numbers_that_make_no_sense_still_give_a_place_to_every_body() {
        let odd = [f64::NAN, f64::INFINITY, -f64::INFINITY, 1e300, -1e300, 1e13, f64::MIN_POSITIVE, -5.0, 0.0, 200.0];
        let mut dice = Dice::new(10);
        for round in 0..60 {
            let mut pick = || odd[(dice.roll() * 10.0) as usize];
            let mut bodies: Vec<Body> =
                (0..12).map(|i| Body { fixed: i % 5 == round % 7, ..body(pick(), pick(), pick(), pick()) }).collect();
            let before = bodies.clone();
            organic(&mut bodies, &tree(12), pick());
            for (b, before) in bodies.iter().zip(&before) {
                assert!(b.x.is_finite() && b.y.is_finite(), "{before:?} became {b:?}");
                let stays = before.fixed && before.x.is_finite() && before.y.is_finite();
                assert!(!stays || (b.x, b.y) == (before.x, before.y));
                assert_eq!((b.w.to_bits(), b.h.to_bits()), (before.w.to_bits(), before.h.to_bits()));
            }
        }
    }

    #[test]
    fn two_thousand_bodies_do_not_overlap() {
        let mut dice = Dice::new(11);
        let mut bodies = cards(&mut dice, 2000, 3000.0);
        organic(&mut bodies, &tree(2000), 24.0);
        assert_eq!(too_close(&bodies, 24.0), []);
    }
}
