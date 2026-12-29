// strings/after_damage.js: the app's text for the highlights after a demo's damage,
// greyed under Highlight Details' list (#2299, after_damage_rows.js). The warning above
// the list is strings/repair.js's.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted } from '../plural.js';

export const AFTER_DAMAGE_STRINGS = {
  AFTER_DAMAGE: {
    // `shown` of the `count` highlights are listed: the Player box hides the rest.
    // `part` is a demo group's `{ number, count }`, or null.
    heading: ({ shown, count }, clock, part) => `${part ? `Part ${part.number}/${part.count}: ` : ''}${shown < count ? `${shown} of ` : ''}${counted(count, 'highlight', 'highlights')} after the damage at ${clock}. Repair the demo to use ${shown === 1 ? 'it' : 'them'}.`,
    HEADING_TITLE: 'What the repaired demo would hold. Kills in the damaged part are lost, so a highlight can have fewer than it had.',
    kills: (count) => counted(count, 'kill', 'kills'),
    STARTS_BEFORE: 'Starts before the damage',
    REPAIR: 'Repair',
    REPAIRING: 'Repairing…',
    REPAIR_TITLE: 'Repairs the demo. Then you can watch, mark and capture this highlight.',
    // A button's name for a screen reader: its row's time, and its player or part when
    // the list has several, as `of`.
    repairFor: (time, of) => `Repair the demo to use the highlight at ${[time, ...of].join(', ')}`,
    repairingFor: (time, of) => `Repairing the demo, for the highlight at ${[time, ...of].join(', ')}`,
    partOf: ({ number, count }) => `part ${number}/${count}`,
  },
};
