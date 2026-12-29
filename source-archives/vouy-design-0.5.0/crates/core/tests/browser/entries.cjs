// Uses the website that tests/site_entries.rs exports. Usage: node entries.cjs INDEX
"use strict";
const assert = require("assert");
const path = require("path");
const { pathToFileURL } = require("url");
const { chromium } = require("playwright");

const shots = process.env.SITE_SHOTS;

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1200, height: 900 } });
  const errors = [];
  let sent = null;
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  // Nothing leaves this computer: the answer comes from here.
  await page.route(/^https?:/, (route) => {
    sent = { url: route.request().url(), method: route.request().method(), body: route.request().postData() };
    return route.fulfill({ status: 200, contentType: "text/html", body: "<title>Thanks</title>" });
  });
  const start = pathToFileURL(path.resolve(process.argv[2])).href;
  const shot = (name) => (shots ? page.screenshot({ path: path.join(shots, `${name}.png`), fullPage: true }) : null);
  await page.goto(start);
  await shot("home");

  // Three cards beside each other, the newest first.
  const cards = await page.getByRole("link", { name: /First|Second|Third/ }).evaluateAll((all) => all.map((a) => [a.textContent, a.getBoundingClientRect().left]));
  assert.deepStrictEqual(cards.map((c) => c[0].split(" ")[0]), ["Second", "Third", "First"]);
  assert(cards[0][1] < cards[1][1] && cards[1][1] < cards[2][1], JSON.stringify(cards));

  // The labels name the fields for everyone.
  await page.getByRole("button", { name: "Send" }).click();
  assert.strictEqual(sent, null, "an empty form is not sent");
  await page.getByLabel("Name", { exact: true }).fill("Mira & co");
  await page.getByLabel("Mail", { exact: true }).fill("mira@example.com");
  await page.getByLabel("Message", { exact: true }).fill("Hello");
  await page.getByLabel("Topic", { exact: true }).selectOption("Play");
  await page.getByText("I agree").click();
  assert(await page.getByRole("checkbox").isChecked(), "the label works the checkbox");
  await shot("filled");
  await page.getByRole("button", { name: "Send" }).click();
  await page.waitForURL("https://forms.example.org/send");
  assert.strictEqual(sent.method, "POST");
  assert.deepStrictEqual(Object.fromEntries(new URLSearchParams(sent.body)), { name: "Mira & co", mail: "mira@example.com", message: "Hello", topic: "Play", "i-agree": "yes" });

  await page.goto(start);
  await page.getByRole("link", { name: /First/ }).click();
  await page.waitForURL(/blog\/one\.html$/);
  await shot("post");
  assert.strictEqual(await page.locator("h1").count(), 1);
  assert(await page.locator(".prose img").evaluate((i) => i.complete && i.naturalWidth === 8), "the picture in the text shows");
  assert.strictEqual(await page.evaluate(() => window.evil), undefined);
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(start);
  await shot("phone");
  assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing sticks out on a phone");
  assert.deepStrictEqual(errors, []);
  await browser.close();
  console.log("The site works in the browser.");
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
