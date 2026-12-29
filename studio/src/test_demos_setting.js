// test_demos_setting.js
// Configuration > Pipeline's "Show Test Demos" (#2135): whether folder scans
// also list the demos DoD Studio's own tests made. Which those are, and leaving
// them out, is the backend's (`hl_demo_auditor::test_demos`), which takes the
// saved setting; this is the checkbox, saved with the rest of the settings.

const BOX = '#config-show-test-demos';

/** The last value loaded or saved, for when the box isn't on the page. */
let saved = false;

/** What settings_sync.js saves (`show_test_demos`): the box, else the last value loaded. */
export function readShowTestDemos() {
  return document.querySelector(BOX)?.checked ?? saved;
}

/** What settings_sync.js loads into the box: off unless the file says on. */
export function applyShowTestDemos(value) {
  saved = value === true;
  const box = document.querySelector(BOX);
  if (box) box.checked = saved;
}

/**
 * Saves a change of the box. `persist()` saves the settings file (a promise);
 * `onSaved()` runs once it has, when the backend lists folders by the new value.
 */
export function startShowTestDemos({ persist, onSaved }) {
  const box = document.querySelector(BOX);
  box?.addEventListener('change', async () => {
    saved = box.checked;
    await persist();
    onSaved?.();
  });
}
