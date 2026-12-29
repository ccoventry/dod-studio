# Wind

Blows the rain, snow and smoke.

A strong wind, so rain slants:

```
ds_map_wind "1500 0"
```

Calm:

```
ds_map_wind "0 0"
```

- **Values:** two numbers in quotes, `"x y"`: how fast it blows along the map's x and its y, in units a second. `"0 0"` is calm, and `0` is the map's own
- **Default:** `0`, the map's own

## Good to know

- `ds_debug_position` helps you find which way x and y run.
- Drops and smoke already in the air keep the old wind.
- It stays when the next map loads.

## Related

- [`ds_map_weather`](ds_map_weather.md)
- [`ds_debug_position`](ds_debug_position.md)
