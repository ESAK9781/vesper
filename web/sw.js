// Keeps Vesper working offline.
//  - The app itself: newest version when online, the saved one when not.
//  - Bible texts and commentaries never change, so once read they stay on the device.
const VERSION = '__VERSION__';
const APP = `vesper-app-${VERSION}`;
const TEXTS = 'vesper-texts-1';
// How long a poor connection may hold up something that is also saved.
const PATIENCE = 3000;
const FILES = ['manifest.webmanifest', 'logo.svg',
  ...['EBGaramond-400', 'EBGaramond-600', 'EBGaramond-700', 'IBMPlexSans-400', 'IBMPlexSans-500', 'IBMPlexSans-600']
    .map((f) => `fonts/${f}.ttf`),
  // The page asks for these by version, so parts of two versions never mix.
  `vesper.js?v=${VERSION}`, `vesper_bg.wasm?v=${VERSION}`];

self.addEventListener('install', (event) => event.waitUntil(install()));

async function install() {
  const page = await fetch(`./?v=${VERSION}`, { cache: 'no-cache' });
  // Servers can lag behind each other just after a deploy; the next visit tries again.
  if (!page.ok || !(await page.clone().text()).includes(VERSION)) throw new Error('not deployed everywhere yet');
  const cache = await caches.open(APP);
  await Promise.all([cache.put('./', page), cache.addAll(FILES)]);
  await self.skipWaiting();
}

self.addEventListener('activate', (event) => {
  event.waitUntil(caches.keys()
    .then((keys) => Promise.all(keys
      .filter((key) => key.startsWith('vesper-') && key !== APP && key !== TEXTS)
      .map((key) => caches.delete(key))))
    .then(() => self.clients.claim()));
});

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  const scope = new URL(self.registration.scope);

  if (url.host === 'bible.helloao.org') {
    // The catalog grows; the texts do not.
    const isIndex = url.pathname.includes('/available_');
    event.respondWith(isIndex ? networkFirst(event, TEXTS, request, fetch(request), true) : cacheFirst(event, TEXTS));
  } else if (url.origin === scope.origin && url.pathname === scope.pathname) {
    // Past the browser's own cache: an old page would ask for files that are gone.
    event.respondWith(networkFirst(event, APP, './', fetch('./', { cache: 'no-cache' }), false));
  } else if (url.origin === scope.origin && url.pathname.startsWith(scope.pathname)
      && !url.pathname.startsWith(`${scope.pathname}about/`)) {
    event.respondWith(cacheFirst(event, APP));
  }
});

// Saving goes on after the page has its answer, and may fail when storage is full.
function save(event, cache, response) {
  if (response.ok) event.waitUntil(cache.put(event.request, response.clone()).catch(() => {}));
}

async function cacheFirst(event, name) {
  const cache = await caches.open(name);
  const hit = await cache.match(event.request);
  if (hit) return hit;
  const response = await fetch(event.request);
  // Another version than this one keeps its own files.
  if (!event.request.url.includes('?v=')) save(event, cache, response);
  return response;
}

async function networkFirst(event, name, key, request, keep) {
  const cache = await caches.open(name);
  const hit = await cache.match(key);
  const fresh = request.then((response) => {
    if (keep) save(event, cache, response);
    return response;
  });
  event.waitUntil(fresh.catch(() => {}));
  if (!hit) return fresh;
  const late = new Promise((done) => setTimeout(done, PATIENCE, hit));
  return Promise.race([fresh.then((response) => (response.ok ? response : hit), () => hit), late]);
}
