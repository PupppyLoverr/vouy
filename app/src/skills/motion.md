---
name: vouy-motion-lab
description: Working recipes for scroll scenes, moving type, galleries and page transitions in plain CSS and JavaScript. Use when a page needs motion that tells something.
version: 1.4.0
---

# Motion lab

Pick one main technique per page and do it well. Motion must show order, cause or character. If removing it loses nothing, remove it.

## Rules
- Move `transform`, `opacity` and `clip-path` only. No layout while scrolling.
- Never take over the scroll wheel. Follow the real scroll position and soften the follow, not the scroll.
- Controls answer within 100 ms and finish in 150 to 250. Panels up to 300. Scenes follow the scroll, so they have no duration.
- Curves: `cubic-bezier(.23,1,.32,1)` for things arriving, `cubic-bezier(.5,0,.8,.4)` for things leaving, `linear` for loops. No shaking, no bouncing for its own sake.
- With `prefers-reduced-motion: reduce`, scenes jump from step to step and loops rest on a good frame. The page still makes sense.
- No fade and slide on every section. That is the generated look.

## A scene that stays while the page scrolls
The base of most great scroll sites. The script writes progress into `--p`, CSS does the rest.

```html
<section class="track" style="--len:4"><div class="stage" data-steps="3">...</div></section>
```
```css
.track { height: calc(var(--len) * 100svh) }
.stage { position: sticky; top: 0; height: 100svh; overflow: clip }
@media (max-width: 700px) { .stage { height: 100lvh } }
```
```js
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
for (const stage of document.querySelectorAll(".stage")) {
  const track = stage.parentElement, steps = +stage.dataset.steps || 1;
  let p = -1, then = 0, frame = 0;
  const goal = () => {
    const r = track.getBoundingClientRect();
    const g = Math.min(1, Math.max(0, -r.top / Math.max(1, r.height - stage.offsetHeight)));
    return still && steps > 1 ? Math.round(g * (steps - 1)) / (steps - 1) : g;
  };
  const paint = (now) => {
    frame = 0;
    const g = goal(), ease = 1 - Math.exp(-(then ? Math.min(400, now - then) : 16) / 100);
    then = now;
    p = p < 0 || still || Math.abs(g - p) < .0006 ? g : p + (g - p) * ease;
    stage.style.setProperty("--p", p.toFixed(4));
    stage.dataset.step = Math.min(steps - 1, Math.floor(p * steps));
    if (p !== g) ask(); else then = 0;
  };
  const ask = () => { frame ||= requestAnimationFrame(paint); };
  addEventListener("scroll", ask, { passive: true });
  addEventListener("resize", ask);
  ask();
}
```
Give each step 60 to 100 percent of a screen of scroll. The parent must not have `overflow: hidden`, use `overflow-x: clip` on the body.

A part of the progress, from 20 to 50 percent, as 0 to 1:
```css
--a: clamp(0, (var(--p) - .2) / .3, 1);
translate: 0 calc((1 - var(--a)) * 40svh);
```

## Reveal without script
```css
@supports (animation-timeline: view()) {
  @media (prefers-reduced-motion: no-preference) {
    .wipe { animation: wipe linear both; animation-timeline: view(); animation-range: entry 10% cover 40% }
  }
}
@keyframes wipe { from { clip-path: inset(100% 0 0) } }
```
Where it is not supported the content is simply there.

## Rows of huge words
Rows slide against each other as the page scrolls. Put pictures or characters between the words.
```css
.row { width: max-content; white-space: nowrap; font-size: clamp(64px, 22svh, 260px); transform: translateX(calc(-4vw - var(--p) * 100vw)) }
.row:nth-of-type(even) { transform: translateX(calc(-120vw + var(--p) * 100vw)) }
```
Make each row at least 250vw wide, or an end will show.

## Headline that rises
Split by line, never by letter in Arabic, Persian or Hindi, where letters join.
```css
.line { display: block; overflow: clip; padding-bottom: .12em; margin-bottom: -.12em }
.line > span { display: block; animation: rise .8s cubic-bezier(.23,1,.32,1) both; animation-delay: calc(var(--i) * 60ms) }
@keyframes rise { from { translate: 0 110% } }
```
Once, at load. Not on every heading.

## Sections that flood with color
Stack one layer per step and fade only the active one. Text color changes with it.
```css
.tint { position: absolute; inset: 0; opacity: 0; transition: opacity .5s linear }
.stage[data-step="0"] .tint:nth-child(1), .stage[data-step="1"] .tint:nth-child(2), .stage[data-step="2"] .tint:nth-child(3) { opacity: 1 }
```

## Rail you can throw
Native scrolling with snap is smoother than any script.
```css
.rail { display: flex; gap: 16px; overflow-x: auto; scroll-snap-type: x proximity; scrollbar-width: none; padding-inline: max(20px, (100vw - 1200px) / 2) }
.rail > * { flex: none; scroll-snap-align: center }
```
Add the mouse drag on top, and keep arrow keys and focus working.

## From list to page
```css
@view-transition { navigation: auto }
.cover { view-transition-name: cover }
```
Give the same name to the picture in the list and on the page. One element only.

## More shapes
`motion_preset` lists ready ones: strata, cover flow, lag columns, weight wave, clip reveal. Others worth building: cards on an arc, a drum you spin, a wall that opens like a zip, one line that runs down the page and carries something, pictures nested inside pictures.

## Check
Scroll slowly, fast, backwards, and reload in the middle. Record the frame rate on a slow profile. Resize while a scene is halfway. Try reduced motion. Nothing may flash, jump or stay invisible.
