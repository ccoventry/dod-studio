# Gamma changes relight the map

A brightness, gamma or lightgamma change relights the map at once, so the world matches the players.

Turn it off:

```
ds_map_relight_on_gamma 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on

## Good to know

- Pre-Anniversary game only.
- Without it, the map keeps the light it loaded with, and players end up brighter than the world.
- `texgamma` still needs a map reload.

## Related

- [`ds_map_fix_dark_first_load`](ds_map_fix_dark_first_load.md)
- [`ds_map_run_cfgs`](ds_map_run_cfgs.md)
