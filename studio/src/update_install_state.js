// update_install_state.js
// Whether an update is being downloaded and installed now: on Windows its
// installer closes Studio when it is ready, whatever Studio is doing, so work
// that must not be cut off asks before it starts. updater_pane.js sets it.

let installing = false;

/** Whether an update is downloading or installing. */
export function isUpdateInstalling() {
  return installing;
}

export function setUpdateInstalling(value) {
  installing = value === true;
}
