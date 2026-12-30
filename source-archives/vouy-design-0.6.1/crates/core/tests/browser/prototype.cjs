// Clicks through the prototype that tests/prototype.rs exports. Usage: node prototype.cjs DEMO SECOND
"use strict";
const assert = require("assert");
const path = require("path");
const { pathToFileURL } = require("url");
const { chromium } = require("playwright");

const shots = process.env.PROTOTYPE_SHOTS;

(async () => {
  const browser = await chromium.launch();
  const context = await browser.newContext({ viewport: { width: 400, height: 400 } });
  const page = await context.newPage();
  const errors = [];
  const requests = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("request", (r) => /^(data|file):/.test(r.url()) || requests.push(r.url()));
  await page.goto(pathToFileURL(path.resolve(process.argv[2])).href);

  // The stage has 200 by 300 in the middle of the window.
  const at = (x, y) => [100 + x, 50 + y];
  let n = 0;
  const shot = async (name) => {
    const bytes = await page.screenshot(shots ? { path: path.join(shots, `${String(++n).padStart(2, "0")}-${name}.png`) } : {});
    return bytes.toString("base64");
  };
  /** The colour of a point, as a list of numbers. */
  const reader = await context.newPage();
  const color = async (x, y, name = "check") => {
    const data = await shot(name);
    const [px, py] = at(x, y);
    return reader.evaluate(async ([data, px, py]) => {
      const img = new Image();
      img.src = `data:image/png;base64,${data}`;
      await img.decode();
      const c = document.createElement("canvas");
      [c.width, c.height] = [img.width, img.height];
      const g = c.getContext("2d");
      g.drawImage(img, 0, 0);
      return [...g.getImageData(px, py, 1, 1).data].slice(0, 3);
    }, [data, px, py]);
  };
  const is = async (x, y, want, what) => {
    const got = await color(x, y, what.replace(/\W+/g, "-"));
    assert(got.every((v, i) => Math.abs(v - want[i]) <= 6), `${what}: ${got} instead of ${want}`);
  };
  const click = (x, y) => page.mouse.click(...at(x, y));
  const wait = (ms) => page.waitForTimeout(ms);

  await is(20, 60, [255, 0, 0], "home");
  await is(100, 290, [50, 50, 50], "the footer stays at the bottom of the screen");
  await is(-20, 10, [40, 40, 40], "around the device");

  await click(20, 120);
  await wait(400);
  await is(20, 120, [0, 200, 0], "the switch is on");
  await click(20, 120);
  await wait(400);
  await is(20, 120, [200, 200, 200], "the switch is off");

  await page.mouse.move(...at(100, 200));
  await page.mouse.wheel(500, 0);
  await is(100, 200, [250, 100, 0], "the list is scrolled");
  await page.mouse.wheel(0, 40);
  await is(20, 20, [100, 100, 100], "the header stays");
  await is(20, 45, [255, 0, 0], "the page is scrolled");
  await page.mouse.wheel(0, -500);

  await click(20, 60);
  await wait(100);
  await shot("pushing");
  await wait(350);
  await is(20, 60, [0, 0, 255], "next");
  await click(20, 60);
  await wait(450);
  await is(20, 60, [255, 0, 0], "back home");

  await click(120, 60);
  await wait(450);
  await is(100, 280, [255, 255, 0], "the sheet is open");
  await is(20, 60, [128, 0, 0], "it is dark behind it");
  await click(20, 60);
  await wait(450);
  await is(20, 60, [255, 0, 0], "the sheet is closed");

  await click(80, 60);
  await wait(120);
  await shot("dissolve");
  await wait(400);
  await is(150, 250, [255, 128, 0], "last");
  await is(20, 60, [0, 128, 0], "last around it");
  await click(150, 250);
  await wait(450);
  await is(20, 60, [255, 0, 0], "home again");

  // From an untouched frame, layers move to their new place.
  await page.reload();
  await click(80, 60);
  await wait(150);
  assert.equal(await page.locator(".film").count(), 1);
  await shot("smart-animate");
  await wait(350);
  assert.equal(await page.locator(".film").count(), 0);
  await is(150, 250, [255, 128, 0], "arrived");
  await click(150, 250);
  await wait(100);
  assert.equal(await page.locator(".film").count(), 1, "back goes the same way");
  await wait(400);
  await is(20, 60, [255, 0, 0], "home once more");

  // A link asks first, and saying no opens nothing.
  const asked = [];
  page.once("dialog", (d) => { asked.push(d.message()); d.dismiss(); });
  await click(170, 60);
  await wait(200);
  assert(asked.length === 1 && asked[0].includes("https://example.com/"), asked.join());
  assert.equal(context.pages().length, 2);

  await page.keyboard.press("Control+k");
  await is(20, 60, [0, 0, 255], "a key goes to the next");
  await wait(1700);
  await is(20, 60, [0, 128, 0], "the delay goes on");

  assert.equal(await page.evaluate(() => window.evil), undefined);
  assert.equal(await page.locator("script").count(), 2);

  await page.goto(pathToFileURL(path.resolve(process.argv[3])).href);
  await page.mouse.move(...at(20, 200));
  await is(20, 20, [200, 200, 200], "not hovering");
  await page.mouse.move(...at(20, 20));
  await is(20, 20, [0, 200, 0], "hovering");
  await page.mouse.down();
  await is(20, 20, [0, 0, 200], "pressing");
  await page.mouse.up();
  await is(20, 20, [0, 200, 0], "hovering again");
  await page.mouse.move(...at(20, 200));
  await is(20, 20, [200, 200, 200], "not hovering any more");

  await click(120, 20);
  await is(100, 150, [255, 255, 0], "the overlay");
  await click(100, 150);
  await is(100, 150, [0, 255, 255], "the other overlay");
  await click(20, 200);
  await is(100, 150, [0, 255, 255], "a click outside does not close it");
  await click(100, 150);
  await is(100, 150, [255, 255, 255], "no overlay");

  await click(70, 20);
  await wait(500);
  await is(100, 70, [250, 100, 0], "scrolled to the target");
  await is(100, 55, [255, 255, 255], "with room above it");
  await is(100, 10, [90, 90, 90], "the bar sticks to the top");
  await page.mouse.move(...at(100, 200));
  await page.mouse.wheel(0, -2000);
  await is(100, 110, [90, 90, 90], "the bar is back in its place");

  await page.mouse.move(...at(170, 20));
  await page.mouse.down();
  await page.mouse.move(...at(140, 30), { steps: 4 });
  await page.mouse.up();
  await wait(300);
  const loop = await color(100, 200);
  assert(loop.every((v) => v <= 4), `two frames without end: ${loop}`);
  assert.equal(await page.evaluate(() => 1 + 1), 2);

  assert.deepEqual(errors, []);
  assert.deepEqual(requests, []);
  await browser.close();
  console.log("The prototype plays.");
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
