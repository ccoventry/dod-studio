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
- The game shows textures at its own `gl_max_size` at most, and its default of 256 shrinks them. Studio's HD Textures page gives the line to raise it.

## Related

- [`ds_hd_style`](ds_hd_style.md)
- [`ds_debug_hd_misses`](ds_debug_hd_misses.md)
