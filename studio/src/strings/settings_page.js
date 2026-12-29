// strings/settings_page.js: the app's text for the new look's Settings page
// (settings_page.js, settings_page_rows.js). A setting's longer explanation is today's
// own tooltip, which its label here carries too.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

export const SETTINGS_PAGE_STRINGS = {
  SETTINGS_PAGE: {
    NAV_LABEL: 'Settings sections',
    GROUPS: {
      PC: 'This PC',
      CLIPS: 'Your clips, in every project',
      REST: 'Rarely needed',
    },
    // Each section's title and the line beside it.
    SECTIONS: {
      game: { title: 'Game', sub: 'Found for you. Change it only if Studio picked the wrong one.' },
      files: { title: 'Where files go', sub: 'Folders on this PC' },
      obs: { title: 'OBS', sub: 'Studio keeps its own profile and scene in OBS, and never touches yours.' },
      app: { title: 'App' },
      picture: { title: 'Picture', sub: 'What the game records' },
      length: { title: 'Clip length', sub: 'Extra time around the kills' },
      commands: { title: 'Commands', sub: 'What the game runs for every clip' },
      render: { title: 'Rendering', sub: 'How takes become finished clips' },
      names: { title: 'Clip names' },
      advanced: { title: 'Advanced', sub: 'Fine as they are, unless something goes wrong.' },
    },
    // Each row's label and, under it, what it does.
    ROWS: {
      halfLife: { label: 'Half-Life', hint: 'The install that Studio starts' },
      gameFolder: { label: 'Game folder', hint: 'The dod folder beside hl.exe, or your movie copy of it' },
      hlae: { label: 'HLAE', hint: 'Records the game' },
      ffmpeg: { label: 'FFmpeg', hint: 'Needed to render, and to capture as Video. Leave it empty to use the one Windows finds.' },
      hlaeFfmpeg: { label: "HLAE's FFmpeg", hint: 'Video is recorded with the FFmpeg that HLAE finds.' },
      menuSize: { label: 'Smaller menus in the game', hint: 'The size the pre-Anniversary engine draws them' },
      gameBehind: { label: 'Keep the game behind your windows', hint: 'So you can keep working while it records. Off: it comes to the front for each clip.' },

      captureFolders: { label: 'Capture folders', hint: 'Takes go here, top of the list first. Render looks for takes in the same folders.' },
      clipFolders: { label: 'Finished clips', hint: 'Rendered videos go here, top of the list first.' },
      afterFinish: { label: 'After a clip is finished, its take' },
      windowsDrive: { label: 'Keep free on the Windows drive' },

      obsPath: { label: 'OBS Studio' },
      obsAddress: { label: 'Connection', hint: 'In OBS 28 or newer, tick Enable under Tools, WebSocket Server Settings.' },
      obsPassword: { label: 'Password' },
      obsRate: { label: 'Frame rate' },
      obsQuality: { label: 'Quality' },
      obsTest: { label: 'Try it', hint: 'Records a short test and shows how it went' },

      notifications: { label: 'Windows notifications' },
      demFiles: { label: '.dem files in Explorer', hint: 'Adds Studio to Open With. A double-click still opens what it opens today.' },
      demTarget: { label: 'Open .dem files in' },
      updates: { label: 'Updates', hint: 'Experimental builds are newer and less tested.' },
      updateChecks: { label: 'Look for updates' },
      log: { label: 'Activity log', hint: 'What Studio did today, for when something went wrong' },
      clearLogs: { label: 'Clear old logs automatically' },
      highlightTags: { label: 'Tags on highlights', hint: 'Untick one to leave it off the cards. No highlight is ever hidden by it.' },
      setupUse: { label: 'What you use Studio for', hint: 'Decides what Setup asks for. Nothing is hidden or switched off.' },
      newLook: { label: 'New look (unfinished)' },

      captureMode: { label: 'Capture with' },
      size: { label: 'Size', hint: 'In pixels, such as 2560 by 1440' },
      frameRate: { label: 'Frame rate', hint: 'Higher is smoother in slow motion and takes more disk space.' },
      captureCodec: { label: 'Video codec' },

      startLead: { label: 'Before the first kill', hint: 'Seconds. Start Lead in the older look.' },
      stopTrail: { label: 'After the last kill', hint: 'Seconds. Stop Trail in the older look.' },
      killGaps: { label: 'Long waits between kills' },
      preRoll: { label: 'Run-up, not recorded', hint: 'Seconds the game plays before recording starts. Pre-roll in the older look.' },
      postRoll: { label: 'Wait after recording', hint: 'Seconds before the game moves on. Post-roll in the older look.' },
      initialDelay: { label: 'Wait after a demo loads', hint: 'Seconds. Initial Delay in the older look.' },
      timeline: { label: 'How that plays out' },

      codec: { label: 'Codec' },
      sourceFps: { label: "Older takes' frame rate", hint: "Only for takes that don't say what they were captured at" },
      renderCount: { label: 'Renders at once' },
      preset: { label: 'Preset', hint: 'A saved codec, frame rate and number of renders' },
      whenBatchEnds: { label: 'When a batch finishes' },
      finishCodecs: { label: "Each kind of clip's codec", hint: 'For the clips that finish automatically' },
      whileCapturing: { label: 'Render while capturing' },
      resumable: { label: 'Pick up a stopped render' },

      nameTemplate: { label: 'Name clips like', hint: 'Click a word to add it.' },

      decals: { label: 'Clean the walls between clips', hint: "Bullet holes and blood from one clip don't show in the next." },
      seek: { label: 'Jump straight to each clip', hint: 'Off: Studio makes a patched copy of every demo first.' },
      scanWorkers: { label: 'Demos read at once' },
      tempDemos: { label: 'Clear temporary demos automatically' },
      testDemos: { label: 'Show test demos', hint: "Ones DoD Studio's own tests made. Off: scans and lists leave them out." },
      patchedCopy: { label: 'Keep a copy of each patched demo' },
      hookDll: { label: 'Hook DLL', hint: 'Only for testing another build of it' },
    },
    OBS_NOT_USED: 'Nothing to set up while you capture with something else. Pick OBS under Picture, Capture with, to use it.',
    OPEN_LOG: 'Open the activity log',
  },
};
