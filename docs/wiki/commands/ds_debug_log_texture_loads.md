# Log HD texture loads

Writes to the hook log each texture the game loads that could be HD: which file replaced it, or why none did.

```
ds_debug_log_texture_loads 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- The hook log is a text file in `%APPDATA%\dod-studio\logs`, named `dodstudio_goldsrc_hooks_` and the date.

## Related

- [`ds_debug_hd_misses`](ds_debug_hd_misses.md)
- [`ds_hd_enabled`](ds_hd_enabled.md)
