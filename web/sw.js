// Keeps Vesper working offline.
//  - The app itself: newest version when online, the saved one when not.
//  - Bible texts and commentaries never change, so once read they stay on the device.
const APP = 'vesper-app-__VERSION__';
const TEXTS = 'vesper-texts-1';
const SHELL = ['./', 'vesper.js', 'vesper_bg.wasm', 'manifest.webmanifest', 'logo.svg',
  ...['EBGaramond-400', 'EBGaramond-600', 'EBGaramond-700', 'IBMPlexSans-400', 'IBMPlexSans-500', 'IBMPlexSans-600']
    .map((f) => `fonts/${f}.ttf`)];

self.addEventListener('install', (event) => {
  event.waitUntil(caches.open(APP)
    .then((cache) => cache.addAll(SHELL.map((url) => new Request(url, { cache: 'reload' }))))
    .then(() => self.skipWaiting()));
});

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
    event.respondWith(isIndex ? networkFirst(request, TEXTS) : cacheFirst(request, TEXTS));
  } else if (url.origin === scope.origin && url.pathname.startsWith(scope.pathname)
      && !url.pathname.startsWith(`${scope.pathname}about/`)) {
    event.respondWith(cacheFirst(request, APP));
  }
});

async function cacheFirst(request, name) {
  const cache = await caches.open(name);
  const hit = await cache.match(request, { ignoreSearch: true });
  if (hit) return hit;
  const response = await fetch(request);
  if (response.ok) cache.put(request, response.clone());
  return response;
}

async function networkFirst(request, name) {
  const cache = await caches.open(name);
  try {
    const response = await fetch(request);
    if (response.ok) cache.put(request, response.clone());
    return response;
  } catch (err) {
    const hit = await cache.match(request);
    if (hit) return hit;
    throw err;
  }
}
