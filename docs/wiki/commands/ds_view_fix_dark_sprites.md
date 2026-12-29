# Fix dark sprites

With `gl_spriteblend 0`, the crosshair and other sprites no longer draw dark and dotted.

Turn it off:

```
ds_view_fix_dark_sprites 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on

## Good to know

- It reaches only what loads after it's set, so set it before the first demo.

## Related

- [`ds_hud_crosshair_pixel_perfect`](ds_hud_crosshair_pixel_perfect.md)
