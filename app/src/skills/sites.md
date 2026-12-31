---
name: vouy-sites-builder
description: Design and build a website or landing page people remember, from the idea to the live check. Use for any new site, landing page, portfolio, launch page or redesign.
version: 1.6.0
---

# Build a site worth remembering

A good site has one idea, carried all the way through. A generated site has ten sections and no idea. Everything here serves that difference.

## 1. Find the idea before any code

Write these five lines down first, in the chat, in plain words:

1. **Who** opens this page, and what they want in ten seconds.
2. **The one action** the page exists for.
3. **The world.** A place, object or material that belongs to this product only. A tax tool could be a clean desk at night. A bakery is the counter at 7 am. A desktop helper could live in a meadow.
4. **The hero moment.** The one thing a visitor will describe to a friend.
5. **What moves, and why.** Scroll, pointer or time drives it.

Test the idea: put a competitor's name on it. If it still fits, start again. Offer two directions only when both are truly good. Otherwise pick one and say so in a line.

The user's own words, brand, pictures and references always win over this file. If they give a reference, name what makes it work (scale, rhythm, material, one interaction) and use that, not its layout, text or assets.

## Pull real moving React components (`kit_pull`)

For React / Next.js projects, call `kit_pull` (`action="list"`, optional `category` such as `hero`, `navigation`, `button`, `text`, `card`, `gallery`, `scroll`, `input`, `section`, `background`, `3d`, `motion`) to browse real studio-grade moving components from `vo.uy/inspo`, then `kit_pull(action="pull", id="...", dest="src/components/kit")` to drop the TypeScript component and its tiny zero-dependency runtime straight into the project.

## Clone or match any site

When the user hands you a live URL to clone, recreate, or match in style (Framer, Memorables, Cosmos, SaaS, portfolio, or store), call `design_clone` once instead of scraping or guessing:

1. Call `app_tools` `design_clone` with `url` and an optional `out` folder inside the project (for example `"src/styles"` or `"ref"`). Raise `wait_ms` up to `4500` for WebGL or animation-heavy sites.
2. You receive both desktop (`1440 x 900`) and phone (`390 x 844`) screenshots, exact palette hexes, font stylesheet links, `h1`/`h2`/`body`/`button` metrics, nav geometry, section-by-section heights/layouts/media, and motion curves. When `out` is set, starter `tokens.css` and `blueprint.json` are already written for you.
3. Import `tokens.css` and build from the section rhythm, type scale, radii, and motion curves in the blueprint. Replace copy and media with the user's own brand unless they explicitly ask for a 1:1 clone.
4. Check the finished build against the reference screenshots with `preview_audit`.

## 2. Pick one shape

Choose the shape that fits the idea. Do not mix more than two.

| Shape | Works for | What carries it |
| --- | --- | --- |
| **One world** | Products with character | A scene stays on screen, scrolling changes what happens in it |
| **Object on a stage** | Hardware, food, fashion | One big object turned by scroll, almost no text |
| **Editorial** | Studios, writing, research | Type at real scale, wide margins, large pictures |
| **Live product first** | Tools and apps | The real thing, working, in the first screen |
| **Wall of work** | Portfolios, shops, galleries | Edge to edge pictures, a name and a year under each |
| **Poster stack** | Events, launches, music | Full color screens with a few huge words each |
| **Journey** | Stories, places, processes | One path from start to end, each stop looks different |
| **Playground** | Creative tools, toys | Something to throw, draw, press or tune straight away |
| **Quiet page** | Finance, health, law | One column, exact words, one picture that means something |

What the best sites of recent years share: one strong idea instead of many effects, real 3D or real photography, type used as a picture, scroll that tells a story in order, and a small surprise near the end.

## 3. Set the system in one file

Make the tokens first and build only from them. If the project has a style or `DESIGN.md`, use it. If not, write a short `DESIGN.md` so the next person and the next agent build the same way: the idea, colors with their jobs, type steps, spacing, corners, motion, words, and what never to do.

- **Color:** paper, ink, one muted ink, one accent, and two to six world colors taken from the pictures or the material. Whole sections may be one flat color. Every text color reaches 4.5:1 on its real background.
- **Type:** one family with character, two or three weights. `font_pair_search` helps. Headlines go really big: `clamp(44px, 9vw, 170px)`, line height .95 to 1.05, tracking about -.035em. Reading text 17 to 20 px. Load only what you use, with `font-display: swap`.
- **Space:** 4, 8, 12, 16, 24, 32, 48, 80, 120, 180. Tight inside a group, wide between groups.
- **Corners:** one size per role. Inner corner is the outer one minus the padding.

## 4. Order the page

1. First screen: the world, a sentence that says what this is, one button. The sentence is the `<h1>`.
2. The product doing its job, shown and not listed.
3. Three to eight moments. Each one has its own picture, color or move. Never the same row twice.
4. An honest answer to the biggest doubt.
5. The surprise.
6. The action again, then a footer that belongs to the same world.

Cut every section that only says something. If a section can be removed and nobody would ask for it, remove it.

## 5. Build it properly

- Use the stack in the repo. Without one: plain HTML, CSS and a little script for a single page, or the framework the user names. Do not add a library for something CSS does.
- Real text in the page source, so it reads without scripts, in search and in screen readers. Scenes and motion sit on top.
- Start writing clean modular files (`index.html`, `styles.css`, `app.js`) right away rather than opening more skills or dumping everything into one huge tool call.
- Write CSS, JS, and WebGL/Three.js motion directly in code; do not hunt for `aside`, `playwright`, `puppeteer`, `chromium`, or `google-chrome`.
- Pictures: AVIF or WebP at twice the shown size, with width and height set. The first picture gets `fetchpriority="high"`, the rest `loading="lazy"`.
- Missing pictures: make or ask for real ones. Never grey boxes, stock faces or an icon in a circle.

## 6. Phones are the real test

- Use `svh` for what must fit and `lvh` for what must cover. Never plain `100vh`.
- Edge to edge: `<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">`, and `env(safe-area-inset-*)` on the bar and on anything at the bottom.
- iPhone Safari paints a flat strip behind the clock and the bottom bar when a pinned section touches that edge. It takes the color from the page. So set the `html` background to the color at that edge, change it as sections change, and fade any texture out toward the edge. A full screen loader should be `position: absolute`, not `fixed`, or its color can stay behind.
- Targets of 44 px, no meaning hidden behind hover, no sideways scroll at 360 px.
- Fewer effects on a phone, never a broken version of the desktop.

## 7. Found and shared

- One `<title>` of about 55 letters and one description of about 150 per page, written for that page. One `<h1>`, a canonical link, `lang`, and `hreflang` when there are translations.
- Open Graph and Twitter tags with a real 1200 x 630 picture.
- JSON-LD that matches what the page shows: Organization, WebSite, and Product, SoftwareApplication, Article, FAQPage or LocalBusiness where true. Never invented ratings.
- `sitemap.xml`, `robots.txt`, a web manifest, a favicon, a 404 page in the same style.

## 8. Speed

- First view under 2.5 s on a middling phone. Nothing jumps while loading.
- Heavy 3D: show the text at once, or a short loader that shows real progress and always ends, even when something fails. Prepare every scene behind it so scrolling never stutters.
- Stop drawing what is off screen or in a hidden tab.

## 9. Words

Short, plain and specific. Say what people get, in words they use. Headline up to ten words, buttons two or three that name the action. No slogans, em dashes, stock phrases, invented customers, numbers or quotes.

## 10. Look, then look again

1. Run `slop_check`, then `preview_audit`. Look at the pictures at 1440 x 900 and 390 x 844.
2. Scroll the whole page slowly, then fast, then reload halfway down.
3. Score each from 1 to 5: idea, first screen, type, color, rhythm between sections, motion, phone, words. Anything under 4 gets fixed before you say done.
4. Ask of every section: would I screenshot this? Make the weakest one better or delete it.
5. Check the production build, not only the dev server. No console errors and no missing files.
6. Say what you checked and what you did not.
