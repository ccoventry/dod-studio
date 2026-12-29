# Pixel-perfect crosshair

Draws the crosshair at exactly its own pixels, where the game stretches and blends it a little.

```
ds_hud_crosshair_pixel_perfect 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- Leave it off for the bold look that `gl_spriteblend 0` gives.
- With it on at size 1, `gl_spriteblend` changes nothing on the crosshair. At a bigger `ds_hud_crosshair_scale`, `gl_spriteblend 1` softens it and `gl_spriteblend 0` keeps its edge crisp.

## Related

- [`ds_hud_crosshair_scale`](ds_hud_crosshair_scale.md)
- [`ds_view_fix_dark_sprites`](ds_view_fix_dark_sprites.md)
