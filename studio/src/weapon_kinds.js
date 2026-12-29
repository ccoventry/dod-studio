// weapon_kinds.js
// What sort of weapon a kill's weapon name is, for the highlight tags
// (highlight_tags.js). A highlight's kills carry the display name the scan
// wrote (`analysis::weapon_display_name`, from the `weapon.*` lines of
// localizations/dod_studio_english.txt), so the names below are that file's;
// weapon_kinds.test.js fails when a weapon there has no kind here.

/** @typedef {'rifle' | 'automatic' | 'pistol' | 'melee' | 'grenade' | 'rocket'} WeaponKind */

// `rifle` is every gun that fires one bullet per trigger pull and can't fire
// two within a frame: the bolt and scoped rifles and the semi-automatic ones.
// The FG42 is `automatic` with or without its scope, since it fires both ways
// and the demo doesn't say which.
const KINDS = {
  rifle: ['Garand', 'K98', 'K43', 'Enfield', 'Carbine', 'Scoped K98', 'Springfield', 'Scoped Enfield'],
  automatic: ['Thompson', 'STG44', 'BAR', 'MP40', 'MG42', '30 CAL', 'MG34', 'Grease', 'FG42', 'Scoped FG42', 'Sten', 'Bren'],
  pistol: ['Colt', 'Luger', 'Webley'],
  melee: ['Knife', 'Spade', 'Bayonet', 'Buttstock'],
  grenade: ['Grenade', 'Stick'],
  rocket: ['Bazooka', 'Panzerschreck', 'PIAT', 'Mortar'],
};

/** The rifles with a scope. Not the Scoped FG42, an automatic. */
const SNIPER_RIFLES = new Set(['scoped k98', 'springfield', 'scoped enfield']);

/** The guns, grenades and rockets by the names a scan writes: every weapon but the melee ones. */
export const RANGED_WEAPONS = Object.entries(KINDS).filter(([kind]) => kind !== 'melee').flatMap(([, names]) => names);

const nameKey = (name) => String(name || '').replace(/^Weapon::/, '').trim().toLowerCase();

const KIND_OF = new Map(Object.entries(KINDS).flatMap(([kind, names]) => names.map((name) => [name.toLowerCase(), kind])));

/** The kind of the weapon named `name`, or `null` for one this list doesn't
 *  know (the scan's "Unknown" included): such a kill gets no weapon tag. */
export function weaponKind(name) {
  return KIND_OF.get(nameKey(name)) ?? null;
}

/** Whether two names are the same weapon, however each was written. */
export function isSameWeapon(a, b) {
  return nameKey(a) === nameKey(b);
}

/** Whether the weapon named `name` is a bolt rifle with a scope. */
export function isSniperRifle(name) {
  return SNIPER_RIFLES.has(nameKey(name));
}
