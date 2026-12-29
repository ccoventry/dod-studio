# Show the overview map in POV demos

Shows the overview map in a POV demo too, where the game leaves it out.

```
ds_hud_overview_in_pov 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** POV demos

## Good to know

- To pick the map, type `_cl_minimap 1` for the full one or `_cl_minimap 2` for the small one.
- The recorder's own map keys can change it. `ds_hud_ignore_pov_map_keys 1` stops them.
- It shows on screen and in clips OBS records. Clips HLAE records leave it out.
- There's no map while a scope is zoomed in, as in the game.

## Related

- [`ds_hud_overview_layout`](ds_hud_overview_layout.md)
- [`ds_hud_overview_players`](ds_hud_overview_players.md)
- [`ds_hud_ignore_pov_map_keys`](ds_hud_ignore_pov_map_keys.md)
