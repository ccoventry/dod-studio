# Log the watched player's gun

Writes to the hook log the weapon model the player you're spectating holds, and each change of the first-person gun's animation.

```
ds_debug_log_weapon_model 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** HLTV demos, in first person

## Good to know

- Needs `ds_spec_match_pov 1`.
- The hook log is a text file in `%APPDATA%\dod-studio\logs`, named `dodstudio_goldsrc_hooks_` and the date.

## Related

- [`ds_spec_match_pov`](ds_spec_match_pov.md)
- [`ds_debug_log_gun_lowered`](ds_debug_log_gun_lowered.md)
