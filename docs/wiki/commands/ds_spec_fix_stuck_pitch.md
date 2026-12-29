# Fix the view stuck level

First person looks up and down whatever demo played before. Without it, the view can stay level until the game restarts.

Turn it off:

```
ds_spec_fix_stuck_pitch 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on
- **Works in:** HLTV demos

## Good to know

- It can happen after a POV demo that ended while its player was dead.
- A POV demo played with `dem_forcehltv 1` counts as an HLTV demo here.

## Related

- [`ds_spec_fix_chase_culling`](ds_spec_fix_chase_culling.md)
- [`ds_map_fix_forcehltv_models`](ds_map_fix_forcehltv_models.md)
