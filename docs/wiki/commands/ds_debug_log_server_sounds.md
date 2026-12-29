# Log the server's sounds

Writes to the hook log every sound the server sends, and whether one of the mute settings silenced it.

```
ds_debug_log_server_sounds 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- The hook log is a text file in `%APPDATA%\dod-studio\logs`, named `dodstudio_goldsrc_hooks_` and the date.

## Related

- [`ds_sound_mute_victory_music`](ds_sound_mute_victory_music.md)
- [`ds_sound_mute_flag_capture`](ds_sound_mute_flag_capture.md)
