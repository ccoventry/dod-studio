// Runs the wasm analyzer off the page's thread, so the page keeps drawing
// and answering clicks while a demo is parsed. One worker, so one wasm
// instance, serves every demo: memory it grew for one demo is reused by the
// next. Messages: in { id, file }; out { id, type: 'progress', pct },
// { id, type: 'done', analysis } or { id, type: 'error', error, fatal, notLoaded }.
import init, { analyzeDemo } from './pkg/web_analyzer.js';
import { createProgressThrottle } from './progress.js';

const ready = init({ module_or_path: new URL('./pkg/web_analyzer_bg.wasm', import.meta.url) });
// A failed load can reject before the first message awaits it, which the
// browser reports as an uncaught error beside the message's own report;
// onmessage below reports the failure, so the early rejection is handled here.
ready.catch(() => {});

self.onmessage = async ({ data }) => {
  const { id, file } = data;
  try {
    await ready;
  } catch (err) {
    console.error('The analyzer did not load:', err);
    self.postMessage({ id, type: 'error', error: String(err), fatal: true, notLoaded: true });
    return;
  }
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const report = createProgressThrottle((pct) => self.postMessage({ id, type: 'progress', pct }));
    const analysis = analyzeDemo(bytes, report);
    self.postMessage({ id, type: 'done', analysis });
  } catch (err) {
    // A parse error comes back from Rust as a plain string. Anything else (a
    // trap, a stack overflow's RangeError) may leave this instance broken, so
    // the page replaces the worker.
    const fatal = typeof err !== 'string';
    self.postMessage({ id, type: 'error', error: String(err), fatal });
  }
};
