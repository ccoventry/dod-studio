# HD textures

Uses the HD textures you've built or downloaded.

Turn them off:

```
ds_hd_enabled 0
```

- **Values:** `1` on, `0` off
- **Default:** on if your game has HD textures, off if it doesn't

## Good to know

- Walls, detail and sky change from the next map, so in Initial Commands it misses a batch's first demo. Models and sprites already loaded change after a restart.

## Related

- [`ds_hd_style`](ds_hd_style.md)
- [`ds_debug_hd_misses`](ds_debug_hd_misses.md)
