// strings/watch_in_game.js: the app's text for Watch in Game and Test Capture
// (#2113), the two buttons on each Highlight Details row that show a look
// change without a capture and a render.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

export const WATCH_IN_GAME_STRINGS = {
  WATCH_IN_GAME: {
    COL_TRY: 'Try',
    COL_TRY_TITLE: 'See this highlight with your capture settings without capturing it: watch it in the game, or capture 1 s of it',
    WATCH_BUTTON: '▶',
    TEST_BUTTON: '●',
    /** The Watch button's hint; `recordingOnly` names the commands that show only in a recording. */
    watchTitle: (recordingOnly, obsMode) => [
      'Watch in Game: plays this highlight in the game, in front with its sound, from its pre-roll, with your Initial and Scheduled Commands, without capturing it. At the clip\'s end the demo pauses: the play button on the demo bar, or dem_pause 0 in the console, plays on.',
      'Runs in the open game when Studio started it; otherwise starts one.',
      recordingOnly.length > 0
        ? `These show only in a recording, not on screen: ${recordingOnly.join(', ')}. Use Test Capture to see them.`
        : '',
      obsMode ? 'Nothing records, so OBS mode needs no fresh game here.' : '',
    ].filter(Boolean).join('\n'),
    /** The Test Capture button's hint. */
    testTitle: (obsMode) => [
      'Test Capture: captures 1 s of this highlight at its first kill with your capture settings, into a test_capture folder beside your sessions, and opens it. No render, nothing marked captured; the next Test Capture replaces it.',
      obsMode
        ? 'OBS mode starts a fresh game for it, so close the open game first.'
        : 'Runs in the open game when Studio started it; otherwise starts one.',
    ].join('\n'),
    BUSY: 'A Watch in Game or Test Capture is still starting.',
    CAPTURE_WAITS_FOR_TRY: 'Capture not started: a Watch in Game or Test Capture is still starting. Start again once it plays or lands.',
    CAPTURE_RUNNING: 'Watch in Game and Test Capture wait for the capture batch to end.',
    DEMOS_MOVING: 'The Demo Auditor is moving demos. Try again once it has finished.',
    STILL_RUNNING_IN_GAME: 'A batch from before Studio restarted is still capturing in the game: wait for it to end.',
    // Each step, from the click to the clip's pre-roll.
    STEP_PLANNING: 'Watch in Game: planning the highlight as a capture…',
    STEP_STARTING_GAME: 'Watch in Game: starting the game…',
    STEP_SENDING: 'Watch in Game: sending the highlight to the open game…',
    STEP_LOADING: 'Watch in Game: the game is loading the demo…',
    STEP_SEEKING: 'Watch in Game: seeking to the clip…',
    atPreRoll: (seconds) => `Watch in Game: the clip plays in the game (${seconds.toFixed(1)} s). The demo pauses at the clip\'s end.`,
    problem: (why) => `Watch in Game: the game did not play the highlight: ${why}`,
    failed: (why) => `Watch in Game did not start: ${why}`,
    GAVE_UP: 'Watch in Game: no word from the game that the clip plays. Look at the game, or try again.',
    GAME_CLOSED: 'Watch in Game: the game closed before the clip played.',
    STOPPED: 'Watch in Game: stopped following the game, which a capture or review now uses.',
    // Test Capture.
    TEST_STARTING: 'Test Capture: starting a 1 s capture at the first kill…',
    testRecording: (status) => `Test Capture: ${status}`,
    testLanded: (folder) => `Test Capture landed: ${folder}`,
    TEST_NO_TAKE: 'Test Capture: the 1 s capture did not land. The capture line and View Logs say why.',
    testFailed: (why) => `Test Capture did not start: ${why}`,
    TEST_GAME_OPEN: 'Test Capture needs a game Studio can use: close the open game, then try again.',
    TEST_OBS_GAME_OPEN: 'OBS mode starts a fresh game for Test Capture: close the open game, then try again.',
    TEST_CANCELLED: 'Test Capture cancelled.',
    MAPS_NOT_STARTED: 'Not started: you chose not to go ahead at the map check.',
    /** The activity log's word for how a Test Capture ended. */
    TEST_OUTCOME: { NOT_STARTED: 'not started', LANDED: 'landed', NO_TAKE: 'no take', CANCELLED: 'cancelled', FAILED: 'failed' },
    TEST_NO_HIGHLIGHT_KILLS: 'This highlight has no kills to capture.',
    testLog: (demo) => `Test Capture clicked: ${demo}, 1 s at the first kill`,
    testEndLog: (outcome, seconds) => `Test Capture ended (${outcome}) after ${seconds.toFixed(1)} s`,
  },
};
