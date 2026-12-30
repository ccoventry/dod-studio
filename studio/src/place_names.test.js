import { afterEach, describe, expect, it, vi } from 'vitest';
import { placesNow } from './place_names.js';
import { STRINGS } from './strings.js';

const look = (isNew) => vi.stubGlobal('document', { documentElement: { classList: { contains: () => isNew } } });
afterEach(() => vi.unstubAllGlobals());

const { CAPTURE, CFG, FINISH, HIGHLIGHTS, RENDER } = STRINGS;

describe('where a message says a setting is', () => {
  it.each([
    ['the game’s paths', CAPTURE.PATHS_MISSING_WARNING, 'hlae.exe in Settings, under Game (marked in red)'],
    // messages/capture.rs, `hook_dll_missing_for`, a build made from source.
    ['the hook DLL', "DoD Studio's hook DLL, hooks.dll, isn't in D:/repo, and more. Build it, then pick it in Configuration > Paths > GoldSrc Hooks DLL.", 'pick it in Settings, under Advanced > Hook DLL.'],
    ['the FFmpeg row', STRINGS.BATCH_CATCH_UP.noVideo(1), '(the HLAE FFmpeg row in Settings, under Game)'],
    ['a capture folder', CAPTURE.NO_CAPTURE_OUTPUT_DIR, 'folder in Settings, under Where files go first.'],
    ['an export folder', FINISH.SKIPPED_NO_EXPORT_DIR, 'folder in Settings, under Where files go first.'],
    ['Start Render’s export folder', RENDER.START_RENDER_NO_EXPORT_DIR_TITLE, 'folder in Settings, under Where files go first.'],
    ['the custom codec', FINISH.SKIPPED_CUSTOM_ARGS, 'Add them in Settings, under Rendering.'],
    ['the clip name template', STRINGS.CLIP_NAME.renderTemplateInvalid('Why.'), 'Fix it in Settings, under Clip names.'],
    ['OBS', CAPTURE.OBS_NOT_CONNECTED_WARNING, 'connection in Settings, under OBS before'],
    ['OBS and the resolution', STRINGS.OBS_DROP_RATE.fix(60), 'resolution (Settings, under OBS and Picture) and'],
    ['the capture rate', CFG.HAZARD_ADVICE, "from Picture's own Capture FPS"],
    ['the AGR rate', CAPTURE.AGR_FPS_REQUIRED_WARNING, 'set it in Settings, under Picture (marked in red)'],
    ['a tab with no Configuration', CFG.BANNED_REASONS.mirv_movie_filename, 'location in Settings, under Where files go instead'],
    ['a tab in brackets', CFG.FILTERED_ADVICE, 'Seek Between Clips (Settings, under Advanced) is off'],
    ['a setting by its tab', CFG.SETTING_FOR_CVAR.r_decals, 'Settings, Advanced → Flush Decals Between Clips'],
    ['Configuration alone', STRINGS.MAPS.NO_GAME_PATH, 'path in Settings to check'],
    ['the button to the renders', FINISH.VIEW_IN_RENDER_TAB, 'View in Clips'],
    ['the clips that failed', FINISH.doneSummary(3, 1, 0), 'see the Clips page.'],
    ['the takes to render by hand', FINISH.SKIPPED_CANCELLED, 'Render the takes from the Clips page if'],
    ['the failed rows', STRINGS.FINISH_NEEDS.toast({ failedRows: true, ffmpeg: true }, 1), 'the failed rows in the Clips page\'s Render list, press'],
    ['the new takes', STRINGS.FINISH_NEEDS.toast({ ffmpeg: true }, 1), 'Start Render Batch in the Clips page\'s Render list.'],
    ['clips to keep as recorded', STRINGS.FINISH_NEEDS.toast({ copy: true, folder: true }, 1), 'Scan for Takes in the Clips page\'s Render list, tick Skip'],
    // The backend's own (messages.rs, take_not_listed).
    ['a take that is no longer listed', "D:\\captures\\take0001 isn't in the Render tab's list, so it was not deleted", "isn't in the Clips page's Render list, so it"],
    ['the players', STRINGS.PLAYERS.POV_OWN_SPRAY_RETIRED, 'Change it in Players and sprays.'],
  ])('%s: the Settings page’s section in the new look, as written in today’s', (_, text, part) => {
    look(true);
    expect(placesNow(text)).toContain(part);
    look(false);
    expect(placesNow(text)).toBe(text);
  });

  it("names Configuration as Settings in the message after an older project's first save (#1085)", () => {
    const saved = { clips: 1, takesFound: 1, takesNotFound: 0, settingsCopied: true };
    const texts = [{ ...saved, snapshotDay: 'December 1, 2026' }, saved].map((one) => STRINGS.PROJECT_FILE.updatedToast(one, 'a.bak'));
    expect(texts.every((text) => text.includes('Configuration'))).toBe(true);
    look(true);
    expect(texts.map(placesNow).filter((text) => text.includes('Configuration'))).toEqual([]);
    expect(placesNow(texts[0])).toContain('the ones Settings had on December 1, 2026');
  });

  it('leaves no text naming a place that the new look lacks', () => {
    look(true);
    const texts = [];
    const walk = (value) => {
      if (typeof value === 'string') texts.push(value);
      else if (typeof value === 'function') {
        // Not every one takes plain values; those that don't are named above.
        try { walk(value(2, 2, 2, 2)); } catch { /* it wants an object */ }
      } else if (value && typeof value === 'object') Object.values(value).forEach(walk);
    };
    walk(STRINGS);
    expect(texts.length).toBeGreaterThan(1000);
    // Titles of today's own panels and tabs, which the new look doesn't show.
    const todays = [HIGHLIGHTS.SUBTAB_CONFIGURATION, STRINGS.CAPTURE_CONFIG.PANEL_TITLE, RENDER.TABLE_HEADER_SETTINGS_TITLE];
    const old = /\bConfiguration\b|(Paths|Destinations|Pipeline|Commands|Timing|Output Format|Render Output|Render|Players)('s| tab)\b/;
    expect(texts.filter((text) => !todays.includes(text) && old.test(placesNow(text)))).toEqual([]);
  });
});
