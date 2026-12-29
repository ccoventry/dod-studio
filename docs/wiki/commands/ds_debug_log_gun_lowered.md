# Log when the gun lowers

Writes to the hook log each time the first-person gun goes down or comes back up, with the demo's time.

```
ds_debug_log_gun_lowered 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** POV and HLTV demos

## Good to know

- In an HLTV demo it needs `ds_spec_match_pov 1`.
- The hook log is a text file in `%APPDATA%\dod-studio\logs`, named `dodstudio_goldsrc_hooks_` and the date.
- In a POV demo it misses the lowering on a jump.

## Related

- [`ds_spec_match_pov`](ds_spec_match_pov.md)
- [`ds_debug_log_weapon_model`](ds_debug_log_weapon_model.md)
