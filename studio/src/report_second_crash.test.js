// Review on a second crash: the real dialog, its sending and the crash prompt
// on a stand-in page.
import { beforeEach, expect, it, vi } from 'vitest';

const backend = vi.hoisted(() => ({ pending: [], dismissed: [], prepared: [], sent: [] }));
vi.mock('./ipc_bridge.js', () => ({
  reportFiles: async () => ({ files: [{ path: 'L/a.md', name: 'a.md', kind: 'activity_log', size_bytes: 1 }], desktop_dir: null }),
  reportCheckFiles: async (paths) => ({ files: paths.map((path) => ({ path, name: 'a.md', kind: 'activity_log', size_bytes: 1 })), missing: [] }),
  reportVersions: async () => ({ studio: '1', channel: 's', engine: 'e', hlae: 'h', windows: 'w' }),
  saveProblemReport: vi.fn(), revealInExplorer: vi.fn(), logFrontendEvent: vi.fn(),
  prepareReport: async (request) => { backend.prepared.push(request); return { id: 'f'.repeat(32), total_bytes: 1, zip_path: 'z', files: [], crash: request.crash_id, left_out: null }; },
  discardReadyReport: async () => {}, sendReadyReport: async () => { backend.sent.push(1); return { status: 'sent' }; },
  sendWaitingReport: vi.fn(), waitingReports: async () => [], deleteWaitingReport: vi.fn(),
  sendWaitingReports: async () => ({}),
  crashNotices: vi.fn(), dismissCrashNotice: vi.fn(), setCrashPrompt: vi.fn(),
}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./plain_window.js', () => ({ createPlainWindow: () => ({ open() {}, close() {} }) }));
vi.mock('./pick_path.js', () => ({ pickSaveFile: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

const made = new Map();
function el() {
  const on = {};
  return {
    value: '', checked: false, hidden: true, disabled: false, textContent: '', title: '', dataset: {}, style: {}, kids: [],
    classList: { toggle() {} }, append(...k) { this.kids.push(...k); }, appendChild(k) { this.kids.push(k); },
    replaceChildren(...k) { this.kids = k; }, querySelectorAll: () => [], scrollIntoView() {}, focus() {},
    addEventListener(t, f) { (on[t] ??= []).push(f); }, fire: (t) => Promise.all((on[t] || []).map((f) => f({}))),
  };
}
const q = (sel) => { if (!made.has(sel)) made.set(sel, el()); return made.get(sel); };
function radios(name, values) { return values.map((v) => { const r = q(`input[name="${name}"][value="${v}"]`); r.value = v; return r; }); }
let groups;
beforeEach(() => {
  made.clear(); Object.assign(backend, { pending: [], dismissed: [], prepared: [], sent: [] });
  const group = (name, values) => { // a real radio group: ticking one unticks the rest
    const list = radios(name, values); let on = values[0];
    for (const r of list) Object.defineProperty(r, 'checked', { get: () => on === r.value, set: (v) => { if (v) on = r.value; } });
    return list;
  };
  groups = { 'report-kind': group('report-kind', ['problem', 'suggestion']), 'report-where': group('report-where', ['studio', 'game', 'capture']) };
  globalThis.document = {
    createElement: el, querySelectorAll: () => [],
    querySelector: (sel) => { const m = /^input\[name="([^"]+)"\]:checked$/.exec(sel); return m ? groups[m[1]].find((r) => r.checked) : q(sel); },
  };
});

const { startProblemReport } = await import('./report_problem.js');
const { createCrashNotice } = await import('./crash_notice.js');
const { STRINGS } = await import('./strings.js');
const settle = () => new Promise((r) => setTimeout(r, 20));

function start() {
  const report = startProblemReport();
  const toasts = []; let clock = new Date(2026, 11, 20, 21, 0).getTime();
  const notice = createCrashNotice({
    look: async () => ({ prompt: 'ask', pending: [...backend.pending] }),
    dismiss: async (id) => { backend.dismissed.push(id); backend.pending = backend.pending.filter((n) => n.id !== id); },
    setPrompt: async () => {}, openReport: (form) => report.openFor(form), log() {}, now: () => new Date(clock), promptInputs: () => [],
    toast: (text, _k, _ms, { actions } = {}) => { const t = { text, isConnected: true, press: (l) => { t.isConnected = false; actions.find((a) => a.label === l).onClick(); } }; toasts.push(t); return t; },
  });
  const crash = async (id, hh, mm, place) => {
    clock = new Date(2026, 11, 20, hh, mm + 1).getTime();
    backend.pending.push({ id, source: 'game', at_unix_secs: new Date(2026, 11, 20, hh, mm) / 1000, detail: `access violation at ${place}`, dump: null });
    await notice.look({ force: true }); await settle();
    toasts.at(-1).press('Review'); await settle();
  };
  return { crash, toasts };
}

it('after one crash was reported and sent, Review on the next crash opens a report about THAT crash', async () => {
  const s = start();
  await s.crash('crash_1.dmp', 21, 5, 'hw.dll+0x1111');
  await q('#report-send-btn').fire('click'); await settle();
  await q('#report-send-now-btn').fire('click'); await settle();
  expect(backend.sent.length).toBe(1);
  await s.crash('crash_2.dmp', 21, 40, 'client.dll+0x2222');
  expect(q('#report-description').value).toContain('client.dll+0x2222');
  expect(q('#report-description').value).not.toContain('hw.dll+0x1111');
});

it('a first crash only looked at, never sent: Review on the second does not file the first one as the second', async () => {
  const s = start();
  await s.crash('crash_1.dmp', 21, 5, 'hw.dll+0x1111');
  await s.crash('crash_2.dmp', 21, 40, 'client.dll+0x2222');
  await q('#report-send-btn').fire('click'); await settle();
  expect(backend.prepared.at(-1).crash_id).toBe('crash_2.dmp');
  // Nothing asks about the first one any more, so the report names both.
  const text = q('#report-description').value;
  expect(text.indexOf('hw.dll+0x1111')).toBeGreaterThan(-1);
  expect(text.indexOf('client.dll+0x2222')).toBeGreaterThan(text.indexOf('hw.dll+0x1111'));
});

it.each([['first', null], ['second', 'crash_2.dmp']])('a report about two crashes cut down to the %s carries the crash %s', async (kept, id) => {
  const s = start();
  const box = q('#report-description');
  await s.crash('crash_1.dmp', 21, 5, 'hw.dll+0x1111');
  const first = box.value.trim();
  await s.crash('crash_2.dmp', 21, 40, 'client.dll+0x2222');
  box.value = kept === 'first' ? first : box.value.slice(first.length).trim();
  await q('#report-send-btn').fire('click'); await settle();
  expect(backend.prepared.at(-1).crash_id).toBe(id);
});

it('a report the user wrote stays, and the crash it is not in stays waiting', async () => {
  const s = start();
  await s.crash('crash_1.dmp', 21, 5, 'hw.dll+0x1111');
  const box = q('#report-description');
  box.value += 'I pressed Tab on the scoreboard.';
  const written = box.value;
  await s.crash('crash_2.dmp', 21, 40, 'client.dll+0x2222');
  expect(box.value).toBe(written);
  expect(backend.dismissed).toEqual(['crash_1.dmp']);
  expect(s.toasts.at(-1).text).toBe(STRINGS.REPORT.CRASH_NOT_TAKEN);
});
