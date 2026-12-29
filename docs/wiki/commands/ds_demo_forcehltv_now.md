# Switch a POV demo to HLTV at once

`dem_forcehltv 1`, typed while a POV demo plays, switches it there and then. The demo loads again as HLTV and goes back to the same time, on the recorder in first person.

```
ds_demo_forcehltv_now 1
```

Then, while the demo plays:

```
dem_forcehltv 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** POV demos opened with `viewdemo`

## Good to know

- `dem_forcehltv 0` switches it back to POV.
- The reload takes 10 seconds or more.
- With it off, `dem_forcehltv` waits for the next `viewdemo`, as in the game itself.
- It does nothing during a review or a capture batch.

## Related

- [`ds_map_fix_forcehltv_models`](ds_map_fix_forcehltv_models.md)
- [`ds_spec_target`](ds_spec_target.md)
