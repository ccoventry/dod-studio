# Run per-map configs

Before a demo's map loads, runs two configs of your own, for settings like brightness that differ by map.

Turn it off:

```
ds_map_run_cfgs 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on

It looks in `dodstudio_maps`, in your `dod_addon` or `dod` folder:

1. `all_maps.cfg` runs first, for every map.
2. `<map>.cfg` runs next, like `dod_anzio.cfg`.

Put the values every map starts from in the first, and only a map's differences in its own.

## Good to know

- Set it before the demo starts. Studio's Initial Commands run once the map has loaded, which is too late.
- A demo you name on the game's command line doesn't run them.

## Related

- [`ds_map_apply_lighting`](ds_map_apply_lighting.md)
- [`ds_map_relight_on_gamma`](ds_map_relight_on_gamma.md)
