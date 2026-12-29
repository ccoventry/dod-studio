// strings/pop_ups.js: the words a few of today's windows have in the new look
// (pop_ups.js). Part of the STRINGS catalog that ../strings.js assembles (#604).

const GAME_IS_OPEN = 'The game is already open';
const BRING_RENDERS_BACK = 'Bring back the last renders?';

export const POP_UPS_STRINGS = {
  // Each under the key of the words it stands in for, so the page's `data-str` finds it.
  POP_UPS: {
    PROCESS_DETECTOR_MODAL: {
      TITLE: GAME_IS_OPEN,
      BODY: "Day of Defeat or HLAE is open, and starting the game a second time can spoil what you're about to do. Close it yourself first, or let Studio close it and start again.",
      TITLE_BATCH: GAME_IS_OPEN,
      BODY_BATCH: "Day of Defeat or HLAE is open, and this batch can't run in it (the activity log says why). Close it yourself first, or let Studio close it and start again.",
      FORCE_RELAUNCH_BUTTON: 'Close it and start again',
    },
    RENDER_RECOVERY_MODAL: {
      TITLE: BRING_RENDERS_BACK,
      BODY: 'Studio closed before its last render batch was done.',
      COMPLETED_LABEL: 'Done:',
      PENDING_LABEL: 'Left:',
      CHOOSE: 'Bring them back or discard them to go on. If you close Studio first, it asks again at the next start.',
      RECOVER_BUTTON: 'Bring them back',
      DISCARD_BUTTON: 'Discard',
      // What a screen reader says, the window's name and its buttons'.
      DIALOG_LABEL: BRING_RENDERS_BACK,
      RECOVER_BUTTON_LABEL: 'Bring them back',
      DISCARD_BUTTON_LABEL: 'Discard them',
    },
    UNSAVED_CHANGES_MODAL: {
      TITLE: 'Save your changes?',
    },
  },
};
