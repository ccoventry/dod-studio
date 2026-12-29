# Apply map light files

Brightens or darkens parts of a map, or adds lamps, from a text file you write. The map file itself stays as it is.

Turn it off:

```
ds_map_apply_lighting 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on

The file is `dodstudio_maps\<map>_light.txt`, in your `dod_addon` or `dod` folder. Each line is one of these:

- `x1 y1 z1 x2 y2 z2 scale`: a box between two corners, made this many times brighter. Above 0, up to 16. 1.5 to 2.5 suits a dark underpass.
- `x1 y1 z1 x2 y2 z2 scale fade`: the same, fading out over this many units outside the box.
- `light x y z r g b strength radius`: a lamp of that colour. The strength is above 0, up to 4.
- `// note`: a line the game skips.

## Good to know

- `ds_debug_position` prints where the view is, for the numbers.
- A lamp has no shadows and lights through walls, so keep its radius inside the room.
- `ds_map_reload_lighting` reads the file again, so you can try values while a demo plays.
- Needs the game's own `r_dynamic 1`, which is its default.

## Related

- [`ds_map_reload_lighting`](ds_map_reload_lighting.md)
- [`ds_debug_position`](ds_debug_position.md)
- [`ds_map_run_cfgs`](ds_map_run_cfgs.md)
