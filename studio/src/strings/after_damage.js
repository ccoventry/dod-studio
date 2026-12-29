// strings/after_damage.js: the app's text for the highlights after a demo's damage,
// greyed under Highlight Details' list (#2299, after_damage_rows.js). The warning above
// the list is strings/repair.js's.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted } from '../plural.js';

export const AFTER_DAMAGE_STRINGS = {
  AFTER_DAMAGE: {
    // `part` is a demo group's `{ number, count }`, or null.
    heading: (count, clock, part) => `${part ? `Part ${part.number}/${part.count}: ` : ''}${counted(count, 'highlight', 'highlights')} after the damage at ${clock}. Repair the demo to use ${count === 1 ? 'it' : 'them'}.`,
    HEADING_TITLE: 'What the repaired demo would hold. Kills in the damaged part are lost, so a highlight can have fewer than it had.',
    STARTS_BEFORE: 'Starts before the damage',
    REPAIR: 'Repair',
    REPAIRING: 'Repairing…',
    REPAIR_TITLE: 'Repairs the demo. Then you can watch, mark and capture this highlight.',
    repairFor: (time) => `Repair the demo to use the highlight at ${time}`,
  },
};
