# Log who the camera follows

Writes to the hook log which player the spectator camera follows, each time it changes.

```
ds_debug_log_spectator_target 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- The hook log is a text file in `%APPDATA%\dod-studio\logs`, named `dodstudio_goldsrc_hooks_` and the date.

## Related

- [`ds_spec_target`](ds_spec_target.md)
