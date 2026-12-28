// strings/likely_keeps.js: the app's text for the Likely Keeps ticks (likely_keeps_panel.js).
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { withCommas } from '../number_text.js';

const percent = (kept, marked) => `${Math.round((kept / marked) * 100)}%`;

/** A kind in a sentence: "You keep 41% of wallshots." */
const MANY = {
  kills: ({ minKills }) => `highlights with ${minKills} or more kills`,
  melee: () => 'melee kills',
  noscope: () => 'noscopes',
  wallshot: () => 'wallshots',
  headshot: () => 'headshots',
  weapon: ({ weapon }) => `${weapon} kills`,
};

/** A kind as its box reads. */
const NAMES = {
  kills: ({ minKills }) => `${minKills} or more kills`,
  melee: () => 'Melee kill',
  noscope: () => 'Noscope',
  wallshot: () => 'Wallshot',
  headshot: () => 'Headshot',
  weapon: ({ weapon }) => `Kill with ${weapon}`,
};

export const LIKELY_KEEPS_STRINGS = {
  LIKELY_KEEPS: {
    // The Plays box's tooltip (REVIEW.COVERS_TITLE) with this choice in it.
    COVERS_TITLE: 'Which highlights the review plays, by their Review mark, always from the first. All plays every highlight, answered or not; Unmarked picks up where an earlier review left off; Likely Keeps plays the unmarked ones of the kinds you tick; Keep, Maybe or Skip go back over those; Ticked plays only the highlights ticked for capture, a last look before a batch.',
    CHANGE: 'Change',
    CHANGE_LABEL: 'Change what counts as a likely Keep',
    DONE: 'Done',
    LEAD: 'Unmarked highlights with any of these',
    LIST_LABEL: 'What counts as a likely Keep',
    NONE_TICKED: 'Nothing ticked',

    // The boxes. The kills number and the weapon sit inside their line.
    KILLS_AFTER: 'or more kills',
    KILLS_LABEL: 'Kills',
    WEAPON_BEFORE: 'Kill with',
    WEAPON_LABEL: 'Weapon',
    name: (kind, ticks) => NAMES[kind](ticks),
    TITLES: {
      noscope: 'Known only for the player who recorded the demo.',
      wallshot: 'Through a wall, a floor or a closed door. The game needs the demo\'s map when the demo is scanned.',
      headshot: 'An HLTV demo loses about half of them.',
    },
    summary: (kinds, ticks) => kinds.map((kind, i) => (i ? NAMES[kind](ticks).replace(/^[A-Z]/, (c) => c.toLowerCase()) : NAMES[kind](ticks))).join(', '),

    // How often the player kept a kind.
    kept: (kept, marked) => `${percent(kept, marked)} kept`,
    keptSoFar: (kept, marked) => `${kept} of ${marked} so far`,
    keptTitle: (kept, marked) => `You marked ${withCommas(marked)} of these and kept ${withCommas(kept)}. Ones that another tick already plays aren't counted here.`,

    // Under the boxes.
    NOTHING_PLAYS: 'Tick at least one, or nothing plays.',
    fewMarks: (enough) => `Percentages show once ${enough} of a kind are marked.`,
    FITS: 'These ticks fit your marks.',
    NO_CHANGE: 'Your marks don\'t call for a change.',
    /** Why a change is offered, `{ change, kind, minKills, kept, marked }`, under `ticks`. */
    changeWhy: ({ change, kind, minKills, kept, marked }, ticks) => {
      const others = ticks.kinds.some((ticked) => ticked !== kind) ? ' that no other tick plays' : '';
      return `You keep ${percent(kept, marked)} of ${change === 'lower' ? `highlights with ${minKills} kills` : MANY[kind](ticks)}${others}.`;
    },
    changeButton: ({ change, kind, minKills }, ticks) => {
      if (change === 'lower' || change === 'raise') return `Use ${minKills} or more`;
      return `${change === 'tick' ? 'Tick' : 'Untick'} ${kind === 'weapon' ? ticks.weapon : NAMES[kind](ticks)}`;
    },
    ticksLog: (kinds, ticks) => `[review] Likely Keeps plays: ${kinds.map((kind) => NAMES[kind](ticks)).join(', ') || 'nothing'}`,
    learnedLog: (marks, ms) => `[review] Likely Keeps read ${marks} Review marks in ${ms} ms`,
  },
};
