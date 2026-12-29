# Hide the voice-command menus

Hides the numbered voice-command and hand-signal menus the recorder opened.

```
ds_hud_hide_voice_menus 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** POV demos

## Good to know

- While it's on, +commandmenu doesn't open in live play either.
- The recorded number presses still work, so weapons switch as they did.
- Server plugins' menus and votes are `ds_hud_hide_plugin_text`.

## Related

- [`ds_hud_hide_plugin_text`](ds_hud_hide_plugin_text.md)
- [`ds_sound_mute_voice_commands`](ds_sound_mute_voice_commands.md)
- [`ds_player_hide_hand_signals`](ds_player_hide_hand_signals.md)
