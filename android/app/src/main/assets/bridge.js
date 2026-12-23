// Runs before Vesper's own page, and only on that page. Offers it:
//   vesperFetch(url)   a GET made by Android, which any site answers, and which
//                      keeps the texts on the device: Promise<{status, body}>
//   vesperForget()     deletes those texts
//   vesperPaper(name)  colours the bars around the page: "dark" or "light"
// `vesperNative` is the message channel of MainActivity.kt.
(() => {
  if (window.top !== window || !window.vesperNative) return;
  const native = window.vesperNative;
  const waiting = new Map();
  let last = 0;

  const ask = (what) => new Promise((done, fail) => {
    const id = ++last;
    waiting.set(id, { done, fail });
    native.postMessage(JSON.stringify({ id, ...what }));
  });
  // An answer is the number of the question, a status, and the document.
  native.onmessage = ({ data }) => {
    const head = new DataView(data, 0, 8);
    const question = waiting.get(head.getInt32(0));
    waiting.delete(head.getInt32(0));
    const status = head.getInt32(4);
    if (status > 0) question?.done({ status, body: data.slice(8) });
    else question?.fail(new Error('no connection'));
  };

  window.vesperFetch = (url) => ask({ get: String(url) });
  window.vesperForget = () => ask({ forget: true });
  const paper = (color) => native.postMessage(JSON.stringify({ paper: color }));
  window.vesperPaper = (name) => paper(name === 'dark' ? '#151311' : '#F3ECE0');

  // A first start is dark, from Android's splash screen to Vesper itself.
  if (!localStorage.getItem('vesper-paper')) localStorage.setItem('vesper-paper', 'dark');

  // One way of drawing on every device: WebGL2, as in Safari.
  Object.defineProperty(Navigator.prototype, 'gpu', { value: undefined });

  document.addEventListener('DOMContentLoaded', () => {
    paper(getComputedStyle(document.documentElement).getPropertyValue('--paper').trim());
    // Older WebViews do not know the system bars, so MainActivity.kt says how
    // much room they take, and that replaces env(safe-area-inset-*).
    const style = document.createElement('style');
    style.textContent = ['top', 'right', 'bottom', 'left']
      .map((edge) => `div[style*="safe-area-inset-${edge}"] { height: var(--inset-${edge}, 0px) !important; }`)
      .join('\n');
    document.head.append(style);
  });

  // Android may take the graphics memory of an app in the background.
  addEventListener('webglcontextlost', () => {
    const reload = () => document.hidden || location.reload();
    reload();
    document.addEventListener('visibilitychange', reload);
  }, true);
})();
