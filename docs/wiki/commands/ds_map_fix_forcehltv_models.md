# Map models with dem_forcehltv

A POV demo played as HLTV draws the map's own models, like sandbags and banisters, which the game leaves out there.

Turn it off:

```
ds_map_fix_forcehltv_models 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on
- **Works in:** POV demos played with `dem_forcehltv 1`

## Good to know

- Turning it off takes effect from the next map.

## Related

- [`ds_demo_forcehltv_now`](ds_demo_forcehltv_now.md)
