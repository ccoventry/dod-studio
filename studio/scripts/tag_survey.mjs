// R&D (#621): how the highlight tags hold up on real demos, and the numbers
// for the two that need tuning (flick shots, random kills). Reads files,
// writes only the file it is told to, and prints no note, player or path.
//
//   node studio/scripts/tag_survey.mjs demos <project.dodstudio> <pattern> <list.txt>
//     the project's POV demos that hold a highlight marked Keep whose note
//     matches the pattern, one path per line, for highlight_probe
//   node studio/scripts/tag_survey.mjs tags <scan.json>
//     every tag on a copy_scan_dump scan, and the kills behind the rare ones
//   node studio/scripts/tag_survey.mjs tune <project.dodstudio> <pattern> <probe.jsonl>
//     the marked kills beside every other kill, from highlight_probe
//   node studio/scripts/tag_survey.mjs combine <project.dodstudio> <pattern> <probe.jsonl>
//     whether several signs together tell a marked kill, each recording scored
//     by a rule fitted without it, and the unmarked kills that look most alike
//   node studio/scripts/tag_survey.mjs flicks <notes.csv> <probe.jsonl>
//     how flick rules do against noted flicks: demo,m:ss,note number,what, one
//     row for each kill the note could mean (a note is found if any is tagged)
//   node studio/scripts/tag_survey.mjs autos <notes.csv> <probe.jsonl>
//     the flick rule on every kind of gun, an automatic's turn measured to the
//     round that kills and to the first round of its burst (needs a probe from
//     rnd/flick-automatics-621), with six kills to watch
//   node studio/scripts/tag_survey.mjs clips <clips.csv> <scan.json> [probe.jsonl]
//     what the tags and the probe say of the kills listed as `demo,m:ss,what`,
//     within 4 s of each time (a demo not in the scan is named)

import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { highlightTags } from '../src/highlight_tags.js';
import { isSniperRifle, weaponKind } from '../src/weapon_kinds.js';

const [command, input, pattern, second] = process.argv.slice(2);
const readJson = (path) => JSON.parse(readFileSync(path, 'utf8').replace(/^\uFEFF/, ''));
const NOTE = new RegExp(pattern || '$^', 'i');
const isMarked = (s) => s.curation === 'Keep' && NOTE.test(s.notes || '');
const fileName = (path) => String(path || '').split(/[\\/]/).pop();
const clock = (secs) => {
  const cs = Math.floor(secs * 100 + 1e-6);
  const two = (n) => String(n).padStart(2, '0');
  return `${Math.floor(cs / 6000)}:${two(Math.floor(cs / 100) % 60)}:${two(cs % 100)}`;
};
const pct = (part, whole) => (whole ? `${Math.round((100 * part) / whole)}%` : '-');
const quantile = (xs, q) => xs[Math.min(xs.length - 1, Math.floor(q * xs.length))];

function demosCommand() {
  const demos = readJson(input).demos.filter((d) => d.is_pov && (d.streaks || []).some(isMarked));
  const there = demos.filter((d) => existsSync(d.path));
  writeFileSync(second, `${there.map((d) => d.path).join('\n')}\n`);
  console.log(`${there.length} demos listed, ${demos.length - there.length} not on disk`);
}

function tagsCommand() {
  const counts = new Map();
  const examples = new Map();
  let highlights = 0;
  let kills = 0;
  const near = [];
  for (const demo of readJson(input).demos) {
    for (const s of demo.streaks || []) {
      const whole = { ...s, start_index: 0, end_index: s.kills.length - 1 };
      highlights += 1;
      kills += s.kills.length;
      for (const tag of highlightTags(whole)) {
        const key = tag.id === 'snipe' ? tag.label : tag.id;
        counts.set(key, (counts.get(key) || 0) + tag.count);
      }
      s.kills.forEach(([tick, time, weapon], i) => {
        const one = { ...s, start_index: i, end_index: i };
        const at = `${demo.name} ${clock(s.viewdemo_times?.[i] ?? time)} ${weapon}`;
        const shot = s.shots?.[i];
        const facts = shot ? `zoomed ${shot.zoomed}, quiet ${shot.quiet_before}/${shot.quiet_after} s, ${shot.distance ?? '?'} units` : 'no shot facts';
        for (const tag of highlightTags(one)) {
          if (!['noscope', 'snipe'].includes(tag.id)) continue;
          examples.set(tag.id, [...(examples.get(tag.id) || []), `${at} (${facts})`]);
        }
        if (['automatic', 'pistol'].includes(weaponKind(weapon)) && shot && shot.quiet_before === null) near.push(`${at}: no round found`);
        const next = s.kills[i + 1];
        // A one-bullet double, or two kills so close that it matters which.
        if (next && next[2] === weapon && ['rifle', 'pistol', 'automatic'].includes(weaponKind(weapon)) && Math.abs(next[1] - time) <= 0.12) {
          examples.set('pairs', [...(examples.get('pairs') || []), `${at}: ticks ${tick} and ${next[0]}, ${(next[1] - time).toFixed(3)} s apart (${facts})`]);
        }
      });
    }
  }
  console.log(`${highlights} highlights, ${kills} kills`);
  [...counts].sort((a, b) => b[1] - a[1]).forEach(([key, n]) => console.log(`${key}: ${n}`));
  for (const [key, lines] of examples) {
    const step = Math.max(1, Math.floor(lines.length / 12));
    console.log(`\n${key}: ${lines.length}, every ${step}${step === 1 ? '' : 'th'}`);
    lines.filter((_, i) => i % step === 0).slice(0, key === 'pairs' ? 40 : 12).forEach((l) => console.log(`  ${l}`));
  }
  if (near.length) console.log(`\nautomatic and pistol kills with no round found: ${near.length}\n  ${near.slice(0, 8).join('\n  ')}`);
}

/** highlight_probe's kills, each with the project's label for its highlight. */
/** The probe's name for a gun, in the words weapon_kinds.js knows. */
const studioGun = (gun) => ({ ScopedK98: 'Scoped K98', LeeEnfield: 'Enfield', ScopedLeeEnfield: 'Scoped Enfield', M1911: 'Colt', M1Carbine: 'Carbine', M1A1Carbine: 'Carbine', Browning30Cal: '30 CAL', GreaseGun: 'Grease', ScopedFg42: 'Scoped FG42' }[gun] || gun);

function labelledKills() {
  const projectDemos = new Map(readJson(input).demos.map((d) => [fileName(d.path).toLowerCase(), d]));
  const kills = [];
  let unmatched = 0;
  for (const line of readFileSync(second, 'utf8').split('\n').filter(Boolean)) {
    const probed = JSON.parse(line);
    const demo = projectDemos.get(fileName(probed.path).toLowerCase());
    const labels = [];
    (demo?.streaks || []).forEach((s) => (s.viewdemo_times || []).forEach((t, i) => {
      if (i < (s.start_index ?? 0) || i > (s.end_index ?? Infinity)) return;
      const label = isMarked(s) ? 'random' : (s.curation || 'unmarked').toLowerCase();
      labels.push({ t, label, alone: (s.end_index ?? 0) === (s.start_index ?? 0), used: false });
    }));
    for (const life of probed.lives) {
      for (const k of life.kill_list) {
        const label = labels.find((l) => !l.used && Math.abs(l.t - k.t) <= 0.06);
        if (label) label.used = true;
        const v = k.detail.view;
        const kind = weaponKind(studioGun(k.weapon));
        if (!v || !['rifle', 'automatic', 'pistol'].includes(kind)) continue;
        const zoom = v.fov > 1 && v.fov < 89 ? 90 / v.fov : 1;
        kills.push({
          demo: probed.demo, t: k.t, weapon: k.weapon, kind, label: label?.label || 'unlisted', alone: label?.alone ?? false,
          aim: k.detail.aim_error, distance: k.detail.distance_m, speed: v.speed, sprint: v.buttons[2], ground: v.ground, sight: k.detail.sight,
          seen: k.detail.seen_from_shot, exposed: k.detail.exposed_s, turn: v.turn250 * zoom, peak: v.peak * zoom, settled: v.settled, before: v.shots_before, scoped: v.scoped,
        });
      }
    }
    unmatched += labels.filter((l) => !l.used && l.label === 'random').length;
  }
  return { kills, unmatched };
}

function tuneCommand() {
  const { kills, unmatched } = labelledKills();
  const marked = kills.filter((k) => k.label === 'random');
  const alone = marked.filter((k) => k.alone);
  const others = kills.filter((k) => k.label !== 'random');
  console.log(`${kills.length} gun kills; ${marked.length} in a highlight marked random (${alone.length} the only kill in it), ${unmatched} marked kills not found`);

  const fields = ['aim', 'distance', 'speed', 'turn', 'peak', 'settled', 'before', 'exposed'];
  console.log('\nfield: group n p10 p25 p50 p75 p90');
  for (const field of fields) {
    for (const [name, group] of [['random alone', alone], ['keep', kills.filter((k) => k.label === 'keep')], ['others', others]]) {
      const xs = group.map((k) => k[field]).filter(Number.isFinite).sort((a, b) => a - b);
      if (xs.length) console.log(`${field}: ${name} ${xs.length} ${[0.1, 0.25, 0.5, 0.75, 0.9].map((q) => Math.round(quantile(xs, q) * 100) / 100).join(' ')}`);
    }
  }
  const sights = (group) => ['Clear', 'Object', 'World', null].map((s) => `${s} ${pct(group.filter((k) => k.sight === s).length, group.length)}`).join(', ');
  console.log(`\nsight at the shot: random alone ${sights(alone)}; others ${sights(others)}`);

  console.log('\nmarked kills: demo time weapon | aim off deg, m, units/s, sprint, ground, sight, seen, turn deg, peak, shots 3 s before, only kill');
  marked.forEach((k) => console.log(`${k.demo} ${clock(k.t)} ${k.weapon} | ${k.aim ?? '?'} ${k.distance ?? '?'} ${k.speed} ${k.sprint ? 'S' : '-'} ${k.ground ? 'g' : 'air'} ${k.sight ?? '?'} ${k.seen || '?'} ${Math.round(k.turn)} ${Math.round(k.peak)} ${k.before} ${k.alone ? 'only' : ''}`));

  // Rules of two or three signs together: how many marked kills each finds,
  // and how many other kills it would tag too.
  const signs = {
    ...Object.fromEntries([4, 6, 8, 12].map((a) => [`aim>=${a}`, (k) => k.aim >= a])),
    ...Object.fromEntries([100, 150, 200].map((s) => [`speed>=${s}`, (k) => k.speed >= s])),
    ...Object.fromEntries([5, 10, 20].map((d) => [`m>=${d}`, (k) => k.distance >= d])),
    hidden: (k) => k.sight === 'World' || k.sight === 'Object', 'just seen': (k) => k.exposed !== null && k.exposed <= 0.2, sprint: (k) => k.sprint, air: (k) => !k.ground,
    'rifle or pistol': (k) => k.kind !== 'automatic', 'no spray': (k) => k.before < 6,
  };
  const names = Object.keys(signs);
  const rules = [];
  for (let a = 0; a < names.length; a += 1) {
    for (let b = a; b < names.length; b += 1) {
      for (let c = b; c < names.length; c += 1) {
        const parts = [...new Set([names[a], names[b], names[c]])];
        if (parts.length === 2 && b === a) continue; // a,a,c is a,c,c again
        const hit = (k) => parts.every((p) => signs[p](k));
        const found = alone.filter(hit).length;
        const extra = others.filter(hit).length;
        if (found) rules.push({ rule: parts.join(' + '), found, extra, score: found / alone.length - 4 * (extra / others.length) });
      }
    }
  }
  rules.sort((x, y) => y.score - x.score || x.rule.length - y.rule.length);
  console.log('\nbest rules: marked kills found, other kills tagged too');
  rules.slice(0, 25).forEach((r) => console.log(`${r.rule}: ${r.found}/${alone.length} (${pct(r.found, alone.length)}), ${r.extra}/${others.length} (${pct(r.extra, others.length)})`));

  console.log('\nflick cutoffs: kills tagged, of them marked Keep');
  for (const turn of [15, 20, 30, 40, 60]) {
    for (const peak of [250, 400, 600]) {
      const hits = kills.filter((k) => k.turn >= turn && k.peak >= peak);
      console.log(`turn>=${turn} peak>=${peak}: ${hits.length} (${pct(hits.length, kills.length)}), keep ${hits.filter((k) => k.label === 'keep').length}`);
    }
  }
  console.log('\nflick examples to watch, by how far the view swept in the last 0.25 s');
  for (const [low, high] of [[15, 20], [20, 30], [30, 45], [45, 70], [70, 400]]) {
    const band = kills.filter((k) => k.turn >= low && k.turn < high && k.peak >= 250 && k.settled < 100).sort((a, b) => a.turn - b.turn);
    const step = Math.max(1, Math.floor(band.length / 4));
    console.log(`${low} to ${high} degrees (${band.length}):`);
    band.filter((_, i) => i % step === 0).slice(0, 4).forEach((k) => console.log(`  ${k.demo} ${clock(k.t)} ${k.weapon}: ${Math.round(k.turn)} degrees, ${Math.round(k.peak)}/s, ${k.distance ?? '?'} m, off by ${k.aim ?? '?'}`));
  }
}

/** The recording a demo is of: a split piece counts with its original. */
const recordingOf = (name) => String(name).toLowerCase().replace(/\.dem$/, '').replace(/_split\d+_.*$/, '').replace(/_test$/, '');

const FEATURES = {
  hidden: (k) => (k.sight === 'World' || k.sight === 'Object' ? 1 : 0),
  'behind the map': (k) => (k.sight === 'World' ? 1 : 0),
  'hidden all second': (k) => (k.seen && !k.seen.includes('C') ? 1 : 0),
  'log metres': (k) => Math.log(1 + (k.distance ?? 15)),
  'speed/100': (k) => (k.speed ?? 0) / 100,
  'log aim off': (k) => Math.log(1 + (k.aim ?? 1.5)),
  'log turn': (k) => Math.log(1 + (k.turn ?? 3)),
  'shots before': (k) => Math.min(k.before ?? 0, 15) / 5,
  automatic: (k) => (k.kind === 'automatic' ? 1 : 0),
  'in the air': (k) => (k.ground ? 0 : 1),
  'hidden x speed': (k) => (k.sight === 'Clear' ? 0 : (k.speed ?? 0) / 100),
};

/** Ridge logistic regression by gradient descent on standardised features;
 *  the two groups weigh the same, however many kills each has. */
function fit(rows) {
  const n = rows[0].x.length;
  const mean = Array.from({ length: n }, (_, j) => rows.reduce((a, r) => a + r.x[j], 0) / rows.length);
  const spread = mean.map((m, j) => Math.sqrt(rows.reduce((a, r) => a + (r.x[j] - m) ** 2, 0) / rows.length) || 1);
  const z = rows.map((r) => r.x.map((v, j) => (v - mean[j]) / spread[j]));
  const positives = rows.filter((r) => r.y).length;
  const weight = rows.map((r) => 0.5 / (r.y ? positives : rows.length - positives));
  let w = Array(n).fill(0);
  let b = 0;
  for (let step = 0; step < 300; step += 1) {
    const g = w.map((v) => v * 0.05);
    let gb = 0;
    z.forEach((x, i) => {
      const e = weight[i] * (1 / (1 + Math.exp(-(b + x.reduce((a, v, j) => a + v * w[j], 0)))) - rows[i].y);
      gb += e;
      x.forEach((v, j) => { g[j] += e * v; });
    });
    w = w.map((v, j) => v - 1.5 * g[j]);
    b -= 1.5 * gb;
  }
  return { w, score: (x) => b + x.reduce((a, v, j) => a + ((v - mean[j]) / spread[j]) * w[j], 0) };
}

function combineCommand() {
  const { kills } = labelledKills();
  const seen = new Set();
  const all = kills.map((k) => ({ ...k, recording: recordingOf(k.demo) }))
    // A demo and its split piece hold the same kill: keep a marked one first.
    .sort((a, b) => (b.label === 'random') - (a.label === 'random'))
    .filter((k) => { const id = `${k.recording} ${k.t.toFixed(1)} ${k.weapon}`; if (seen.has(id)) return false; seen.add(id); return true; })
    // A marked highlight of several kills doesn't say which was the one.
    .filter((k) => k.label !== 'random' || k.alone);
  const rows = all.map((k) => ({ k, y: k.label === 'random' ? 1 : 0, x: Object.values(FEATURES).map((f) => f(k)) }));
  const marked = rows.filter((r) => r.y).length;
  const recordings = [...new Set(all.map((k) => k.recording))];
  console.log(`${rows.length} kills in ${recordings.length} recordings, ${marked} marked and alone in their highlight`);

  // Twelve groups of recordings, each scored by a fit on the other eleven.
  const groupOf = new Map(recordings.sort().map((name, i) => [name, i % 12]));
  for (let g = 0; g < 12; g += 1) {
    const model = fit(rows.filter((r) => groupOf.get(r.k.recording) !== g));
    rows.filter((r) => groupOf.get(r.k.recording) === g).forEach((r) => { r.score = model.score(r.x); });
  }
  const whole = fit(rows);
  console.log(`weights: ${Object.keys(FEATURES).map((name, j) => `${name} ${whole.w[j].toFixed(2)}`).join(', ')}`);
  const table = (name, sorted) => console.log(`${name}: ${[10, 20, 30, 50, 100, 200].map((n) => `top ${n} holds ${sorted.slice(0, n).filter((r) => r.y).length}`).join(', ')}`);
  // On a tie the unmarked kill goes first, so ties never flatter a rule.
  rows.sort((a, b) => a.y - b.y);
  const byScore = [...rows].sort((a, b) => b.score - a.score);
  table('all signs, on recordings it did not see', byScore);
  const plain = (name, value) => table(name, [...rows].sort((a, b) => value(b.k) - value(a.k)));
  plain('hidden, then farthest', (k) => FEATURES.hidden(k) * 1000 + (k.distance ?? 0));
  plain('hidden, then fastest', (k) => FEATURES.hidden(k) * 1000 + (k.speed ?? 0));
  let above = 0;
  const others = rows.length - marked;
  const area = byScore.reduce((a, r) => { if (r.y) return a + (others - above); above += 1; return a; }, 0) / (marked * others);
  console.log(`a marked kill scores above another ${Math.round(area * 100)}% of the time (50% is guessing)`);

  const show = (r) => `  ${r.k.demo} ${clock(r.k.t)} ${r.k.weapon}: ${r.k.sight ?? '?'}, ${r.k.speed} units/s, ${r.k.distance === null ? '?' : Math.round(r.k.distance)} m, off by ${r.k.aim === null ? '?' : Math.round(r.k.aim * 10) / 10}, ${r.k.label}`;
  console.log('\nunmarked kills that look most like them, to judge by eye:');
  byScore.filter((r) => !r.y).slice(0, 12).forEach((r) => console.log(show(r)));
  console.log('\nmarked kills that look least like the rest of them:');
  byScore.filter((r) => r.y).slice(-8).forEach((r) => console.log(show(r)));
}

function flicksCommand() {
  const notes = readFileSync(input, 'utf8').split(/\r?\n/).filter((l) => /^[^#,]+,\d+:\d\d,\d+,/.test(l)).map((line) => {
    const [demo, time, note, ...what] = line.split(',');
    const [m, sec] = time.split(':').map(Number);
    return { demo: demo.toLowerCase(), at: m * 60 + sec, note: Number(note), what: what.join(',') };
  });
  const kills = readFileSync(pattern, 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line)).flatMap((p) => {
    const demo = fileName(p.path).toLowerCase().replace(/\.dem$/, '');
    return p.lives.flatMap((l) => l.kill_list).filter((k) => k.detail.view).map((k) => {
      const v = k.detail.view;
      const zoom = v.fov > 1 && v.fov < 89 ? 90 / v.fov : 1;
      const gun = studioGun(k.weapon);
      const kind = isSniperRifle(gun) ? 'sniper' : weaponKind(gun);
      // The notes give whole seconds, cut or rounded.
      const note = notes.find((n) => n.demo === demo && k.t >= n.at - 0.6 && k.t < n.at + 1.1);
      return { demo, t: k.t, gun, kind, note, zoomed: zoom > 1, turn: v.turn250 * zoom, longer: v.turn600 * zoom, longest: v.turn1200, peak: v.peak * zoom, settled: v.settled, speed: v.speed, aim: k.detail.aim_error };
    });
  }).filter((k) => ['sniper', 'rifle', 'pistol', 'automatic'].includes(k.kind));
  const kinds = ['sniper', 'rifle', 'pistol', 'automatic'];
  console.log(`${kills.length} gun kills: ${kinds.map((x) => `${x} ${kills.filter((k) => k.kind === x).length}`).join(', ')}`);

  const row = (k) => `${k.demo} ${clock(k.t)} ${k.gun}${k.zoomed ? ' zoomed' : ''} | ${Math.round(k.turn)} ${Math.round(k.longer)} ${Math.round(k.longest)} ${Math.round(k.peak)} ${Math.round(k.settled)} ${Math.round(k.speed)} ${k.aim ?? '?'}`;
  console.log('\nnoted: demo time gun | turn 0.25 s, 0.6 s, 1.2 s (not scaled by zoom), peak a second, ms still, speed, aim off');
  for (const n of notes) {
    const found = kills.filter((k) => k.note === n);
    console.log(`${n.note} ${n.what}`);
    console.log(found.length ? found.map((k) => `  ${row(k)}`).join('\n') : '  no gun kill there');
  }

  // Note 0 is shown above but isn't a flick to find.
  const wanted = new Set(kills.filter((k) => k.note?.note > 0).map((k) => k.note.note));
  const rules = [];
  for (const field of ['turn', 'longer']) for (const turn of [10, 12, 14, 16, 18, 20, 25, 30]) for (const peak of [0, 100, 150, 175, 200, 225, 250, 300]) rules.push({ field, turn, peak });
  console.log(`\nrules: noted flicks found of ${wanted.size}, then kills tagged (${kinds.join('/')})`);
  for (const { field, turn, peak } of rules) {
    const hits = kills.filter((k) => k[field] >= turn && k.peak >= peak);
    const got = new Set(hits.filter((k) => k.note?.note > 0).map((k) => k.note.note));
    console.log(`${field === 'turn' ? '0.25' : '0.6'} s >=${turn}, peak >=${peak}: ${got.size}, ${hits.length} (${kinds.map((x) => hits.filter((k) => k.kind === x).length).join('/')})`);
  }

  console.log('\nevery sniper, rifle and pistol kill that turns 12 or more in 0.25 s with a peak of 150 or more, * noted');
  kills.filter((k) => k.kind !== 'automatic' && k.turn >= 12 && k.peak >= 150).sort((a, b) => a.turn - b.turn).forEach((k) => console.log(`${k.note?.note > 0 ? '*' : ' '} ${row(k)}`));
}

/** One motion of 16 degrees or more on screen, 240 degrees a second at its fastest. */
const isFlick = (v) => v.turn >= 16 && v.peak >= 240 && v.turn >= 0.7 * v.longer;

function autosCommand() {
  const notes = readFileSync(input, 'utf8').split(/\r?\n/).filter((l) => /^[^#,]+,\d+:\d\d,[1-9]/.test(l)).map((line) => {
    const [demo, time] = line.split(',');
    const [m, sec] = time.split(':').map(Number);
    return { demo: demo.toLowerCase(), at: m * 60 + sec };
  });
  const turnOf = (v) => {
    const zoom = v.fov > 1 && v.fov < 89 ? 90 / v.fov : 1;
    return { turn: v.turn250 * zoom, longer: v.turn600 * zoom, peak: v.peak * zoom };
  };
  const seen = new Set();
  const kills = [];
  let read = 0;
  let unlisted = 0;
  for (const line of readFileSync(pattern, 'utf8').split('\n').filter(Boolean)) {
    const p = JSON.parse(line);
    const demo = fileName(p.path).toLowerCase().replace(/\.dem$/, '');
    // A demo and a piece cut from it hold the same kills: count one of them.
    const recording = demo.replace(/_dod_.*$/, '');
    read += 1;
    // Studio lists no highlight for some kills, so no tag would show on them.
    const listed = p.rows.filter((row) => row.recorder).flatMap((row) => row.kills.map((k) => k.t));
    for (const life of p.lives) {
      life.kill_list.forEach((k, i) => {
        if (!listed.some((t) => Math.abs(t - k.t) < 0.06)) { unlisted += 1; return; }
        const gun = studioGun(k.weapon);
        const kind = isSniperRifle(gun) ? 'sniper' : weaponKind(gun);
        if (!k.detail.view || !['sniper', 'rifle', 'pistol', 'automatic'].includes(kind)) return;
        const id = `${recording} ${k.t.toFixed(1)} ${gun} ${life.kill_list.filter((o, j) => j < i && Math.abs(o.t - k.t) < 0.05).length}`;
        if (seen.has(id)) return;
        seen.add(id);
        const b = k.detail.burst;
        const last = turnOf(k.detail.view);
        kills.push({
          demo, recording, gun, kind, t: k.t, player: recording.split('_').pop(), at: `${i + 1} of ${life.kill_list.length}`,
          last, first: b ? turnOf(b) : last, rounds: b ? b.rounds + 1 : 1, late: b ? b.lead - k.detail.view.lead : 0,
          aim: k.detail.aim_error, noted: notes.some((n) => n.demo === demo && k.t >= n.at - 0.6 && k.t < n.at + 1.1),
        });
      });
    }
  }
  const kinds = ['sniper', 'rifle', 'pistol', 'automatic'];
  const of = (kind) => kills.filter((k) => k.kind === kind);
  console.log(`${read} files, ${kills.length} gun kills, each counted once; ${unlisted} more left out, in no highlight Studio lists (kills in cut pieces count twice here)`);
  for (const kind of kinds) {
    const all = of(kind);
    const hits = all.filter((k) => isFlick(k.last));
    console.log(`${kind}: ${all.length} kills, ${hits.length} tagged to the round that kills, ${all.filter((k) => k.noted).length} at the time of a flick note, ${hits.filter((k) => k.noted).length} of those tagged`);
  }
  const autos = of('automatic');
  const either = autos.filter((k) => isFlick(k.last) || isFlick(k.first)).sort((a, b) => Math.max(a.last.turn, a.first.turn) - Math.max(b.last.turn, b.first.turn));
  const both = either.filter((k) => isFlick(k.last) && isFlick(k.first));
  const firstOnly = either.filter((k) => !isFlick(k.last));
  const lastOnly = either.filter((k) => !isFlick(k.first));
  console.log(`automatic: ${autos.filter((k) => k.rounds === 1).length} killed with the first round, ${autos.length - autos.filter((k) => k.rounds === 1).length} later in a burst`);
  console.log(`automatic, to the first round of the burst: ${both.length + firstOnly.length} tagged; both ways ${both.length}, only the first round ${firstOnly.length}, only the round that kills ${lastOnly.length}`);
  const guns = [...new Set(autos.map((k) => k.gun))];
  console.log(`by gun (kills, to the killing round, to the first): ${guns.map((g) => { const a = autos.filter((k) => k.gun === g); return `${g} ${a.length}/${a.filter((k) => isFlick(k.last)).length}/${a.filter((k) => isFlick(k.first)).length}`; }).join(', ')}`);

  const n = (v) => `${v.turn.toFixed(1)} ${v.longer.toFixed(1)} ${Math.round(v.peak)}`;
  const row = (k) => `${k.demo} ${clock(k.t)} ${k.gun}, kill ${k.at} | killing round ${n(k.last)} | first round ${n(k.first)} | round ${k.rounds} of the burst, ${Math.round(k.late)} ms after its first, off by ${k.aim ?? '?'}`;
  const print = (title, list) => { console.log(`\n${title}: ${list.length}`); list.forEach((k) => console.log(`  ${row(k)}`)); };
  console.log('\nrows: turn in 0.25 s, turn in 0.6 s, peak a second');
  print('automatics tagged both ways', both);
  print('automatics tagged only to the first round', firstOnly);
  print('automatics tagged only to the round that kills', lastOnly);
  print('pistols tagged', of('pistol').filter((k) => isFlick(k.last)).sort((a, b) => a.last.turn - b.last.turn));

  // Two of each sort where there are two, a small one and a big one, then the
  // rest from what is left, spread over the turns and off one player's demos.
  const picks = [];
  const take = (list, share) => {
    const left = list.filter((k) => !picks.includes(k));
    if (!left.length || picks.length >= 6) return;
    const from = Math.floor((left.length - 1) * share);
    const near = left.map((k, i) => ({ k, far: Math.abs(i - from) + 2 * picks.filter((o) => o.player === k.player).length }));
    picks.push(near.sort((a, b) => a.far - b.far)[0].k);
  };
  for (const list of [both, firstOnly, lastOnly]) { take(list, 0.1); take(list, 0.8); }
  while (picks.length < Math.min(6, either.length)) take(either, 0.5);
  picks.sort((a, b) => Math.max(a.last.turn, a.first.turn) - Math.max(b.last.turn, b.first.turn));
  console.log('\nsix to watch, small to big');
  picks.forEach((k, i) => console.log(`${i + 12} ${row(k)}`));
}

function clipsCommand() {
  const scan = new Map(readJson(pattern).demos.map((d) => [d.name.toLowerCase().replace(/\.dem$/, ''), d]));
  const probes = new Map(second
    ? readFileSync(second, 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line)).map((p) => [fileName(p.path).toLowerCase().replace(/\.dem$/, ''), p])
    : []);
  for (const line of readFileSync(input, 'utf8').split(/\r?\n/).filter((l) => /^[^#,]+,\d+:\d\d,/.test(l))) {
    const [name, time, what] = line.split(',');
    const [m, sec] = time.split(':').map(Number);
    const at = m * 60 + sec;
    const key = name.toLowerCase().replace(/\.dem$/, '');
    console.log(`\n${name} ${time} ${what}`);
    if (!scan.has(key)) { console.log('  not in the scan'); continue; }
    for (const s of scan.get(key).streaks) {
      s.kills.forEach(([tick, abs, weapon], i) => {
        const t = s.viewdemo_times?.[i] ?? abs;
        if (Math.abs(t - at) > 4) return;
        const shot = s.shots?.[i];
        const near = { ...s, start_index: Math.max(0, i - 1), end_index: Math.min(s.kills.length - 1, i + 1) };
        const facts = shot ? `zoomed ${shot.zoomed}, quiet ${shot.quiet_before}/${shot.quiet_after} s, ${shot.distance ?? '?'} units` : 'no shot facts';
        console.log(`  ${clock(t)} ${weapon} tick ${tick}: ${facts}; its tags: ${highlightTags({ ...s, start_index: i, end_index: i }).map((x) => x.label).join(', ') || 'none'}; with its neighbours: ${highlightTags(near).map((x) => x.label).join(', ') || 'none'}`);
        const k = (probes.get(key)?.lives || []).flatMap((l) => l.kill_list).find((x) => Math.abs(x.t - t) <= 0.06);
        const v = k?.detail.view;
        if (v) {
          const zoom = v.fov > 1 && v.fov < 89 ? 90 / v.fov : 1;
          console.log(`    turn on screen ${Math.round(v.turn250 * zoom)} in 0.25 s, ${Math.round(v.turn600 * zoom)} in 0.6 s, peak ${Math.round(v.peak * zoom)}/s, off by ${k.detail.aim_error ?? '?'}, ${v.speed} units/s, sight ${k.detail.sight}`);
        }
      });
    }
  }
}

const commands = { autos: autosCommand, clips: clipsCommand, combine: combineCommand, demos: demosCommand, flicks: flicksCommand, tags: tagsCommand, tune: tuneCommand };
if (!commands[command] || !input) {
  console.error('usage: tag_survey.mjs demos <project> <pattern> <list.txt> | tags <scan.json> | tune <project> <pattern> <probe.jsonl> | combine <project> <pattern> <probe.jsonl> | flicks <notes.csv> <probe.jsonl> | autos <notes.csv> <probe.jsonl> | clips <clips.csv> <scan.json> [probe.jsonl]');
  process.exit(1);
}
commands[command]();
