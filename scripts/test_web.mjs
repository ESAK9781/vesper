// Tries the web build in real browsers: a translation is downloaded from the
// Bible API, stays on the device, and opens without a connection; and a visitor
// who has an older version saved gets this one.
//   node scripts/test_web.mjs <dist> [--old <older dist>] [--shots <folder>] [chromium|webkit ...]
// Needs playwright-core (`npm install playwright-core`) and its browsers.
import fs from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import path from 'node:path';

const playwright = createRequire(path.join(process.cwd(), 'x.js'))('playwright-core');
const args = process.argv.slice(2);
const option = (name) => (args.includes(name) ? args.splice(args.indexOf(name), 2)[1] : null);
const [older, shots] = [option('--old'), option('--shots')];
const [dist, ...browsers] = args;

const TYPES = { html: 'text/html', js: 'text/javascript', wasm: 'application/wasm', svg: 'image/svg+xml',
  png: 'image/png', ttf: 'font/ttf', webp: 'image/webp', webmanifest: 'application/manifest+json' };
function serve(root) {
  const site = { root };
  const server = http.createServer((request, response) => {
    const file = path.join(site.root, new URL(request.url, 'http://x').pathname.replace(/\/$/, '/index.html'));
    if (!fs.existsSync(file)) return response.writeHead(404).end();
    // GitHub Pages lets browsers keep files for ten minutes.
    response.writeHead(200, { 'content-type': TYPES[path.extname(file).slice(1)], 'cache-control': 'max-age=600' });
    fs.createReadStream(file).pipe(response);
  });
  return new Promise((done) => server.listen(0, '127.0.0.1', () =>
    done(Object.assign(site, { url: `http://127.0.0.1:${server.address().port}/`, close: () => server.close() }))));
}

const versionOf = (root) => /'([0-9a-f]{12})'|vesper-app-([0-9a-f]{12})/.exec(fs.readFileSync(path.join(root, 'sw.js'), 'utf8'))
  .slice(1).find(Boolean);
const API = 'https://bible.helloao.org/api/';
const PREFS = {
  translation: { id: 'spa_r09', code: 'R09', name: 'Reina Valera 1909', language: 'spa', language_name: 'español' },
  passage: { book_id: 'JHN', chapter: 3 },
};

async function until(what, check) {
  for (const end = Date.now() + 40_000; ;) {
    if (await check().catch(() => false)) return;
    if (Date.now() > end) throw new Error(`waited in vain until ${what}`);
    await new Promise((done) => setTimeout(done, 200));
  }
}

const open = (page) => page.waitForSelector('html[data-ready]', { timeout: 40_000 });
const saved = (page, address) => page.evaluate(async (a) => !!(await caches.match(a)), address);
const picture = (page, name) => shots && page.waitForTimeout(700).then(() => page.screenshot({ path: path.join(shots, `${name}.png`) }));

async function downloads(context, name) {
  const site = await serve(dist);
  const page = await context.newPage();
  await page.addInitScript((prefs) => localStorage.getItem('vesper:/data/bible-app/prefs.json')
    ?? localStorage.setItem('vesper:/data/bible-app/prefs.json', prefs), JSON.stringify(PREFS));
  await page.goto(site.url);
  await open(page);
  for (const text of ['spa_r09/books.json', 'spa_r09/JHN/3.json', 'spa_r09/complete.json']) {
    await until(`${text} is saved`, () => saved(page, API + text));
  }
  await until('the app is saved', () => saved(page, site.url));
  await picture(page, `${name}-online`);
  // Not setOffline: WebKit would then not even ask the service worker.
  site.close();
  site.root = '/nowhere';
  await context.route(/^https:\/\/bible/, (route) => route.abort());
  await page.reload();
  await open(page);
  await picture(page, `${name}-offline`);
}

async function updates(context) {
  const site = await serve(older);
  let page = await context.newPage();
  await page.goto(site.url);
  await open(page);
  await until('the older version is saved', () => saved(page, site.url));
  await page.close();
  site.root = dist;
  await until('the new version opens', async () => {
    page = await context.newPage();
    try {
      await page.goto(site.url);
      await open(page);
      return (await page.content()).includes(versionOf(dist));
    } finally {
      // Browsers fetch the new version while the page is being read.
      await page.waitForTimeout(3000);
      await page.close();
    }
  });
  site.close();
}

/** A finger never makes the browser colour or select the page, and the hidden
 * field still takes what is typed and pasted. */
async function touches(context, name) {
  const site = await serve(dist);
  const page = await context.newPage();
  await page.goto(site.url);
  await open(page);
  await page.waitForTimeout(1000);
  await page.touchscreen.tap(200, 450);
  const [highlight, cursor] = await page.evaluate(() => [
    getComputedStyle(document.body).webkitTapHighlightColor, document.body.style.cursor]);
  if (highlight && !/, 0\)|transparent/.test(highlight)) throw new Error(`taps flash ${highlight} with the cursor ${cursor}`);
  await page.evaluate(() => { document.activeElement.blur(); document.execCommand('selectAll'); });
  const selected = await page.evaluate(() => String(getSelection()).trim());
  if (selected) throw new Error(`the page can be selected: ${selected}`);

  const { width, height } = page.viewportSize();
  const field = () => page.evaluate(() => document.querySelector('textarea').value);
  await page.touchscreen.tap(width / 2, height - 30); // Search, the tab in the middle
  await page.waitForTimeout(400);
  await page.touchscreen.tap(200, 87);
  await page.waitForTimeout(400);
  await page.keyboard.type('still');
  await until('the field has what was typed', async () => (await field()) === 'still');
  await page.keyboard.insertText(' waters');
  await until('the field has what was put in', async () => (await field()) === 'still waters');
  for (const key of ['a', 'x', 'v', 'v']) {
    await page.keyboard.press(`ControlOrMeta+${key}`);
    await page.waitForTimeout(300); // The clipboard answers in its own time.
  }
  await until('the field has what was pasted', async () => (await field()) === 'still waters'.repeat(2));
  await picture(page, `${name}-touched`);
  site.close();
}

/** Time counts while the page is on screen, even if the browser says that it has
 * no focus, and is saved when it leaves the screen. */
async function time(context) {
  const site = await serve(dist);
  const page = await context.newPage();
  // Playwright always claims the focus, which phones do not.
  await page.addInitScript(() => { Document.prototype.hasFocus = () => false; });
  await page.goto(site.url);
  await open(page);
  await page.waitForTimeout(1000);
  await page.touchscreen.tap(39, page.viewportSize().height - 30); // Vespers, the first tab
  await page.waitForTimeout(12_000);
  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', { value: 'hidden' });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  const usage = await page.evaluate(() => JSON.parse(localStorage.getItem('vesper:/data/bible-app/usage.json') ?? '{}'));
  const [day = {}] = Object.values(usage.days ?? {});
  if (!(day.v >= 10 && day.v <= 16)) throw new Error(`12 seconds of Vespers became ${JSON.stringify(usage)}`);
  site.close();
}

if (shots) fs.mkdirSync(shots, { recursive: true });
const phone = { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true };
const results = await Promise.allSettled((browsers.length ? browsers : ['chromium', 'webkit']).flatMap((kind) => {
  const browser = playwright[kind].launch(kind === 'chromium' && process.env.CHROME_CHANNEL
    ? { channel: process.env.CHROME_CHANNEL } : {});
  const runs = [['phone', phone, downloads], ['touch', phone, touches], ['time', phone, time], ['desktop', {}, downloads], ...(older ? [['returning', {}, updates]] : [])]
    .map(async ([size, options, run]) => {
      const name = `${kind}-${size}`;
      const context = await (await browser).newContext(options);
      try {
        await run(context, name);
        console.log('ok     ', name);
      } catch (error) {
        console.log('FAILED ', name, error.message);
        throw error;
      }
    });
  Promise.allSettled(runs).then(async () => (await browser).close());
  return runs;
}));
process.exit(results.some((r) => r.status === 'rejected') ? 1 : 0);
