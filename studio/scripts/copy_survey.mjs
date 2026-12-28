// What tells two copies of one recording from two recordings (#1963): runs
// same_highlight.js's rule over real demos and prints how far apart the kills
// are that it must, and must not, take for the same.
//
//     cargo run --release -p native --example copy_scan_dump -- out.json <folder>...
//     node studio/scripts/copy_survey.mjs out.json [more.json]
//
// A project file (`.dodstudio`) holds its demos the same way and works too.
//
// "Copies" here are told by 3 shared kills or a Split Maps piece's name,
// not by the short-cut rule, which is what the numbers are there to judge:
// the pairs only that rule tells are listed by name.
import { readFileSync } from 'node:fs';
import { hasKillClock } from '../src/kill_clock.js';
import { heldByCopies, isSplitPieceOf, recordingKind } from '../src/same_highlight.js';

const SHARED_KILLS = 3;
const NEAR_SECONDS = 1;

const demos = process.argv.slice(2).flatMap((file) => JSON.parse(readFileSync(file, 'utf8')).demos);
const killsOf = (demo) => demo.streaks.reduce((n, s) => n + s.kills.length, 0);
const count = (n, what) => console.log(`${String(n).padStart(8)}  ${what}`);

/** The demo pairs the rule tells, each with its shared kills and how it was told. */
function toldPairs() {
  const pairs = new Map();
  heldByCopies(demos).forEach(({ inner, outer, at }) => {
    const [a, b] = [inner.demo, outer.demo].sort((x, y) => (x.path < y.path ? -1 : 1));
    const key = `${a.path}|${b.path}`;
    if (!pairs.has(key)) pairs.set(key, { a, b, kills: new Map([[a, 0], [b, 0]]), off: new Map() });
    const pair = pairs.get(key);
    pair.kills.set(inner.demo, pair.kills.get(inner.demo) + inner.streak.kills.length);
    inner.streak.kills.forEach((kill, i) => {
      const other = outer.streak.kills[at + i];
      // Each shared kill once, whichever demo holds the other's highlight.
      const id = [kill[0], other[0]][inner.demo === a ? 0 : 1];
      pair.off.set(`${inner.streak.player_index}|${id}|${i + (inner.demo === a ? 0 : at)}`, { seconds: Math.abs(kill[1] - other[1]), frames: Math.abs(kill[0] - other[0]) });
    });
  });
  return [...pairs.values()].map((p) => ({
    ...p,
    byKills: Math.max(...p.kills.values()) >= SHARED_KILLS || isSplitPieceOf(p.a, p.b) || isSplitPieceOf(p.b, p.a),
  }));
}

/** Every kill of two demos that aren't copies with the same player, victim,
 *  weapon, map and recording type, within NEAR_SECONDS. */
function lookAlikes(isCopy) {
  const byKill = new Map();
  demos.filter((d) => recordingKind(d) && hasKillClock(d)).forEach((demo) => demo.streaks.forEach((s) => s.kills.forEach((kill, i) => {
    const key = [recordingKind(demo), demo.map_name?.toLowerCase(), s.steam_id || s.target_player, s.victims[i], kill[2]].join('|');
    if (!byKill.has(key)) byKill.set(key, []);
    byKill.get(key).push({ demo, kill });
  })));
  const found = [];
  byKill.forEach((list) => list.forEach((x, i) => list.slice(i + 1).forEach((y) => {
    const seconds = Math.abs(x.kill[1] - y.kill[1]);
    if (x.demo === y.demo || seconds > NEAR_SECONDS || isCopy(x.demo, y.demo)) return;
    found.push({ a: x.demo, b: y.demo, seconds, frames: Math.abs(x.kill[0] - y.kill[0]) });
  })));
  return found.sort((x, y) => x.seconds - y.seconds);
}

/** `demos` joined through `pairs`: how many recordings they are. */
function recordings(pairs) {
  const root = new Map(demos.map((d) => [d, d]));
  const find = (d) => (root.get(d) === d ? d : find(root.get(d)));
  pairs.forEach(({ a, b }) => root.set(find(a), find(b)));
  return new Set(demos.map(find)).size;
}

const pov = demos.filter((d) => d.is_pov);
const told = toldPairs();
const copies = told.filter((p) => p.byKills);
const isCopy = (a, b) => copies.some((p) => (p.a === a && p.b === b) || (p.a === b && p.b === a));

console.log('The demos');
count(demos.length, `demos: ${pov.length} POV by ${new Set(pov.map(recordingKind)).size} recorders, ${demos.length - pov.length} HLTV`);
count(recordings(copies), 'recordings, once copies are counted as one');
count(demos.reduce((n, d) => n + d.streaks.length, 0), 'highlights');
count(demos.reduce((n, d) => n + killsOf(d), 0), 'highlight kills');
const few = demos.filter((d) => d.streaks.length > 0 && killsOf(d) < SHARED_KILLS);
count(few.length, `demos with 1 or 2 highlight kills, the only ones the short-cut rule can change (${demos.filter((d) => d.streaks.length === 0).length} more have none)`);

console.log('\nCopies of one recording (3 shared kills, or a Split Maps piece)');
const shared = copies.flatMap((p) => [...p.off.values()]);
count(copies.length, `pairs: ${copies.filter((p) => p.a.is_pov).length} POV, ${copies.filter((p) => !p.a.is_pov).length} HLTV`);
count(shared.length, 'kills they share');
count(shared.filter((k) => k.seconds === 0).length, 'of those at exactly the same time');
count(Math.max(0, ...shared.map((k) => k.frames)), 'frames apart at most');

console.log('\nLook-alikes: the same player, victim, weapon and map in two different recordings');
const alike = lookAlikes(isCopy);
const nearest = (list) => (list.length === 0 ? 'none' : `closest ${list[0].seconds.toFixed(4)} s, fewest frames apart ${Math.min(...list.map((l) => l.frames))}`);
count(alike.length, `within ${NEAR_SECONDS} s: ${nearest(alike)}`);
const byRecorderAndMap = Map.groupBy(pov, (d) => `${recordingKind(d)}|${d.map_name?.toLowerCase()}`);
const repeats = [...byRecorderAndMap].filter(([, list]) => list.length > 1);
count(new Set(repeats.map(([key]) => key.split('|')[0])).size, 'recorders with two or more demos of one map');
const povAlike = alike.filter((l) => l.a.is_pov);
count(povAlike.length, `look-alikes among those: ${nearest(povAlike)}`);

const shortCuts = told.filter((p) => !p.byKills);
console.log(`\nTold only by the short-cut rule: ${shortCuts.length}`);
shortCuts.forEach((p) => console.log(`          ${p.a.name} = ${p.b.name}`));
console.log('\nHLTV pairs told as copies');
copies.filter((p) => !p.a.is_pov).forEach((p) => console.log(`          ${p.a.path} = ${p.b.path}`));
