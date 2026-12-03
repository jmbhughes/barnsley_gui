// Service worker for Barnsley.
//
// Trunk gives the JS and WASM files hashed names that change on every build,
// so we cannot list them ahead of time. Instead this worker is network-first:
// it always tries the network, stores a copy of each successful response, and
// only falls back to that copy when the network is unavailable (offline use).
// Bump CACHE_NAME to throw away everything cached by an older version.
const CACHE_NAME = 'barnsley-v2';

self.addEventListener('install', () => {
  // Take over from any older worker straight away.
  self.skipWaiting();
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(keys.filter((key) => key !== CACHE_NAME).map((key) => caches.delete(key)))
      )
      .then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (event) => {
  const request = event.request;
  if (request.method !== 'GET' || new URL(request.url).origin !== self.location.origin) {
    return; // Let the browser handle it normally.
  }
  event.respondWith(
    fetch(request)
      .then((response) => {
        if (response.ok) {
          const copy = response.clone();
          caches.open(CACHE_NAME).then((cache) => cache.put(request, copy));
        }
        return response;
      })
      .catch(() =>
        caches.match(request).then((cached) => cached || caches.match('./index.html'))
      )
  );
});
