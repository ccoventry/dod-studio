// Compares the app's Flick (WIP) tag with the research probe's count (#621).
//
//   node studio/scripts/flick_check.mjs <checkout with the tag> <dump.json> <probe.jsonl> <notes.csv>
//
// `dump.json` is `copy_scan_dump`'s output from that checkout, `probe.jsonl`
// the highlight probe's over the same demos. The tag comes from the
// checkout's own highlight_tags.js. Prints demo names: keep the output private.
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { join, resolve } from 'node:path';

const [checkout, dumpPath, probePath, notesPath] = process.argv.slice(2);
const load = (file) => import(pathToFileURL(join(resolve(checkout), 'studio/src', file)).href);
const { highlightTags } = await load('highlight_tags.js');
const { isSniperRifle, weaponKind } = await load('weapon_kinds.js');

const nameOf = (path) => path.split(/[\\/]/).pop().toLowerCase().replace(/\.dem$/, '');
// A demo and a piece cut from it hold the same kills: count one of them.
const recordingOf = (name) => name.replace(/_dod_.*$/, '');
const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}:${String(Math.floor((s * 100) % 100)).padStart(2, '0')}`;
const notes = readFileSync(notesPath, 'utf8').split(/\r?\n/).filter((l) => /^[^#,]+,\d+:\d\d,[1-9]/.test(l)).map((line) => {
  const [demo, time] = line.split(',');
  const [m, s] = time.split(':').map(Number);
  return { demo: demo.toLowerCase(), at: m * 60 + s, line: `${demo} ${time}` };
});

const probe = new Map();
for (const line of readFileSync(probePath, 'utf8').split('\n').filter(Boolean)) {
  const p = JSON.parse(line);
  probe.set(nameOf(p.path), p.lives.flatMap((life) => life.kill_list).filter((k) => k.detail.view).map((k) => {
    const v = k.detail.view;
    const zoom = v.fov > 1 && v.fov < 89 ? 90 / v.fov : 1;
    const turn = { degrees: v.turn250 * zoom, degrees_longer: v.turn600 * zoom, peak: v.peak * zoom };
    return { t: k.t, turn, flick: turn.degrees >= 16 && turn.peak >= 240 && turn.degrees >= 0.7 * turn.degrees_longer };
  }));
}

const seen = new Set();
const kills = [];
let unmatched = 0;
for (const demo of JSON.parse(readFileSync(dumpPath, 'utf8')).demos) {
  const name = nameOf(demo.path);
  for (const streak of demo.streaks) {
    streak.kills.forEach(([tick, , weapon], i) => {
      if (weaponKind(weapon) !== 'rifle') return;
      const t = streak.viewdemo_times[i];
      const id = `${recordingOf(name)} ${t.toFixed(1)} ${weapon} ${streak.kills.slice(0, i).filter((k) => k[0] === tick).length}`;
      if (seen.has(id)) return;
      seen.add(id);
      const app = highlightTags({ ...streak, start_index: i, end_index: i }).some((tag) => tag.id === 'flick');
      const was = probe.get(name)?.find((k) => Math.abs(k.t - t) < 0.06);
      if (!was) unmatched += 1;
      kills.push({ name, t, weapon, app, turn: streak.shots[i]?.turn, was });
    });
  }
}

const n = (turn) => (turn ? `${turn.degrees.toFixed(1)} ${turn.degrees_longer.toFixed(1)} ${turn.peak.toFixed(1)}` : 'none');
const row = (k) => `  ${k.name} ${clock(k.t)} ${k.weapon} | app ${n(k.turn)}${k.app ? ' FLICK' : ''} | probe ${n(k.was?.turn)}${k.was?.flick ? ' FLICK' : ''}`;
for (const [kind, sniper] of [['sniper rifle', true], ['rifle', false]]) {
  const all = kills.filter((k) => isSniperRifle(k.weapon) === sniper);
  console.log(`${kind}: ${all.length} kills in the app's highlights, ${all.filter((k) => k.app).length} tagged by the app, ${all.filter((k) => k.was?.flick).length} by the probe`);
}
console.log(`${unmatched} kills the probe doesn't have, ${kills.filter((k) => !k.turn).length} with no turn`);
const differ = kills.filter((k) => k.app !== Boolean(k.was?.flick));
console.log(`\ntagged by one and not the other: ${differ.length}`);
differ.forEach((k) => console.log(row(k)));
const far = kills.filter((k) => k.was && k.turn && (Math.abs(k.turn.degrees - k.was.turn.degrees) > 1 || Math.abs(k.turn.peak - k.was.turn.peak) > 5));
console.log(`\nmeasured more than a degree, or 5 degrees a second, apart: ${far.length}`);
far.slice(0, 20).forEach((k) => console.log(row(k)));
const found = notes.map((note) => ({ note, hits: kills.filter((k) => k.name === note.demo && k.t >= note.at - 0.6 && k.t < note.at + 1.1) }));
console.log(`\nnoted flicks: ${notes.length}, tagged ${found.filter((f) => f.hits.some((k) => k.app)).length}`);
found.forEach(({ note, hits }) => { console.log(`${note.line}: ${hits.length ? '' : 'no rifle kill there'}`); hits.forEach((k) => console.log(row(k))); });
console.log('\nevery kill the app tags');
kills.filter((k) => k.app).forEach((k) => console.log(row(k)));
