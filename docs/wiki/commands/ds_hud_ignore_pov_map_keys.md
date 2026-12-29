# Ignore a POV demo's map keys

The recorder's map key presses can't hide the crosshair and the flag row, in this demo or the ones after it.

```
ds_hud_ignore_pov_map_keys 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** POV demos

## Good to know

- The map itself draws in a POV demo only with `ds_hud_overview_in_pov 1`. Without this setting, the key presses switch your own `_cl_minimap`, which hides the crosshair and the flags.
- If they're already hidden, type `_cl_minimap 0`.

## Related

- [`ds_hud_overview_layout`](ds_hud_overview_layout.md)
- [`ds_hud_hide_crosshair`](ds_hud_hide_crosshair.md)
