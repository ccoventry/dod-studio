// strings/queue_attention.js: the app's text for the Master Demo Queue's
// "needs attention" panel (#2065), which lists every queued demo that needs
// something (maps, a split, a repair, a group) with its action.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

export const QUEUE_ATTENTION_STRINGS = {
  QUEUE_ATTENTION: {
    TITLE: 'Needs attention',
    DISMISS: '×',
    DISMISS_TITLE: 'Hide this until the project is opened again. The demo stays as it is.',
    splitLine: (name, maps) => `${name}: ${maps} maps in one file, only the first is used`,
    repairLine: (name) => `${name}: damaged partway, it plays only up to the first gap`,
    cameraLine: (name) => `${name}: no camera data, a capture or preview of it shows a frozen camera`,
    NO_ACTION_TITLE: 'Nothing can fix this: the file holds no view of the player.',
    // Names every demo file, so the question says which demos it means.
    groupLine: (names, player, map, server, sure) => `${names.join(', ')}: ${sure ? 'look like' : 'may be'} one half of a match`
      + ` (${player || 'unknown player'}, ${map}${server ? `, ${server}` : ''})`
      + `${sure ? '' : ', going by the server clock alone'}`,
    GROUP_NEVER_TITLE: 'Never offer to group these demos again. Right-click one in the queue to group them later.',
    GROUP_TITLE: 'Keep these demos together as one half in the queue. The files stay as they are.',
    // Activity log (#873): counts, not lists.
    shownLog: (counts) => `[attention] panel lists ${Object.entries(counts).map(([k, n]) => `${n} ${k}`).join(', ') || 'nothing'}`,
    dismissedLog: (kind, name) => `[attention] dismissed ${kind}: ${name}`,
  },
};
