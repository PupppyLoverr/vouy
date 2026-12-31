const { chromium } = require('playwright')
const fs = require('fs')
const path = require('path')

const [dir, ...names] = process.argv.slice(2)

const run = async () => {
  const browser = await chromium.launch()
  const todo = [...names]
  const work = async () => {
    const context = await browser.newContext({ deviceScaleFactor: 2 })
    const page = await context.newPage()
    for (let name = todo.shift(); name; name = todo.shift()) {
      const html = fs.readFileSync(path.join(dir, name + '.html'), 'utf8')
      const size = html.match(/data-size="(\d+)x(\d+)"/)
      await page.setViewportSize({ width: size ? +size[1] : 390, height: size ? +size[2] : 844 })
      await page.goto('file://' + path.resolve(dir, name + '.html'))
      await page.evaluate(() => document.fonts.ready)
      await page.screenshot({ path: path.join(dir, name + '.png'), animations: 'disabled' })
    }
    await context.close()
  }
  await Promise.all(Array.from({ length: Math.min(4, names.length) }, work))
  await browser.close()
}
run()
