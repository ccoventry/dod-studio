// player_travel.js — a copy of studio/src/player_travel.js (#238).
//
// How far a player walked (#448). The analysis gives each player
// `travel: { distance, seconds }`: the summed steps between their positions
// while alive and in the demo's snapshots, in world units, and how long they
// were followed. Pure, so the web analyzer copies this file as it is and
// Vitest pins it (player_travel.test.js).

import { unitsToMetres } from './kill_distance.js';

/**
 * `{ metres, seconds }` for a player's `travel`, or null when they were not
 * followed for a second (a demo with no positions, or a cache entry written
 * before the stat existed).
 */
export function travelSummary(travel) {
  const seconds = Number(travel?.seconds);
  const distance = Number(travel?.distance);
  if (!(seconds >= 1) || !Number.isFinite(distance)) return null;
  return { metres: unitsToMetres(distance), seconds };
}
