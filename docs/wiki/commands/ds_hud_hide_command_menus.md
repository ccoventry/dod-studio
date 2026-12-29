# Hide the command and voice menus

Hides the four menus the recorder gave commands from: the command menu, and the three voice-command menus. By default their keys are X, and C, V and B.

```
ds_hud_hide_command_menus 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** POV demos

## Good to know

- While it's on, these menus don't show in live play either.
- A hidden voice menu still takes the recorded number presses, so weapons switch as they did.
- Server plugins' menus and votes are `ds_hud_hide_plugin_text`.

## Related

- [`ds_hud_hide_plugin_text`](ds_hud_hide_plugin_text.md)
- [`ds_sound_mute_voice_commands`](ds_sound_mute_voice_commands.md)
- [`ds_player_hide_hand_signals`](ds_player_hide_hand_signals.md)
