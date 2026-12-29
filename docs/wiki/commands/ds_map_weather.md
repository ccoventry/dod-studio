# Weather

Rain or snow on any map, or none.

```
ds_map_weather 1
```

- **Values:**
  - `0`: The map's own
  - `1`: Rain
  - `2`: Snow
  - `3`: None
- **Default:** `0`, the map's own

## Good to know

- Needs `cl_particlefx 2`.
- It falls only under open sky.
- Most maps have no wind, so rain falls straight. `ds_map_wind` slants it.

## Related

- [`ds_map_wind`](ds_map_wind.md)
