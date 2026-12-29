// Highlights of each Likely Keeps kind, and saved marks to learn from, for
// likely-keeps.spec.js. Every demo, player and mark is made up.
const PLAYER = { target_player: 'Player One', steam_id: '76561190000000001', player_index: 2 };

/** A highlight with a kill per weapon, its first on tick `start`. */
function highlight(start, weapons, extra = {}) {
  const kills = weapons.map((weapon, i) => [start + i * 300, (start + i * 300) / 100, weapon]);
  const last = kills.length - 1;
  return {
    ...PLAYER, kills, start_tick: start, end_tick: kills[last][0], kill_count: kills.length, start_index: 0, end_index: last,
    viewdemo_times: kills.map(([, seconds]) => seconds), victims: weapons.map((_w, i) => `Victim ${i + 1}`), victim_factions: [],
    headshots: weapons.map(() => 'no'), shots: weapons.map(() => ({ zoomed: true })), through: weapons.map(() => null),
    timeline_string: '', duration_string: '5.0 s', total_demo_frames: 400_000, demo_fps: 100, match_start_tick: 0, frame_times: [],
    faction: 'Allies', source_key: 'k', spectated: false, recorded_this_demo: true, ...extra,
  };
}

const NOSCOPE = { shots: [{ zoomed: false }] };
const WALL = { through: ['wall'] };
const HEADSHOT = { headshots: ['yes'] };

function demo(n, name, map_name, streaks) {
  const path = `D:/demos/${name}`;
  return {
    path, name, map_name, tickrate: 100, playback_frames: 120_000, is_pov: true, local_player_index: 2,
    streaks: streaks.map((s) => ({ ...s, source_demo: path, source_key: `k${n}` })), file_key: `k${n}`,
    modified_unix_secs: 1_790_000_000 - n * 86_400, peak_packet_entities: 100, no_camera_data: false, damage: null,
    recorder_id: '1', recorder_name: PLAYER.target_player, teams: [], signon_maps: [map_name], highlights_version: 99,
  };
}

/** Seven unmarked highlights: three of the starting kinds, a wallshot, a headshot, two kills, and a plain one alone in its demo. */
export const makeKinds = () => [
  demo(1, 'monday_scrim_anzio.dem', 'dod_anzio', [
    highlight(1000, ['K98', 'K98', 'K98']), highlight(5000, ['Spade']), highlight(9000, ['Scoped K98'], NOSCOPE),
    highlight(13_000, ['K98', 'K98', 'K98'], { curation: 'Skip' }),
  ]),
  demo(2, 'tuesday_scrim_flash.dem', 'dod_flash', [
    highlight(1000, ['K98'], WALL), highlight(5000, ['K98'], HEADSHOT), highlight(9000, ['K98', 'K98']),
  ]),
  demo(3, 'wednesday_plain.dem', 'dod_donner', [highlight(1000, ['Garand'])]),
];

/** The review library of someone who keeps wallshots: `[weapons, facts, marked, kept]` a kind. */
export function makeSavedMarks({ headshotsKept = 6 } = {}) {
  const kinds = [
    [['K98', 'K98', 'K98'], {}, 40, 16], [['Knife'], {}, 15, 9], [['Springfield'], { tag_kinds: ['noscope'] }, 3, 1],
    [['K98'], { tag_kinds: ['wallshot'] }, 20, 9], [['K98'], { tag_kinds: ['headshot'] }, 60, headshotsKept], [['BAR'], {}, 40, 5], [['K98'], {}, 50, 2],
  ];
  const highlights = {};
  let tick = 1_000_000;
  kinds.forEach(([weapons, facts, marked, kept]) => {
    for (let i = 0; i < marked; i += 1) {
      const kills = weapons.map((weapon) => [tick += 100, tick / 100, weapon]);
      highlights[`2#${kills[0][0]}#${kills.at(-1)[0]}`] = {
        ...PLAYER, kills, start_index: 0, end_index: kills.length - 1, tag_kinds: [], ...facts, curation: i < kept ? 'Keep' : 'Skip',
      };
    }
  });
  return { saved: { name: 'saved.dem', highlights } };
}
