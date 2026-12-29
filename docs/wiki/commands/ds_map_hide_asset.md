# Hide one sprite or model

Stops the game drawing a sprite, a model or a HUD icon, by its file path or its name in the game's `hud.txt`.

Hide the bandage icon:

```
ds_map_hide_asset add icon_bandage
```

- `ds_map_hide_asset add <path>`: hide it. More than one can follow.
- `ds_map_hide_asset del <path>`: show it again.
- `ds_map_hide_asset list`: what's hidden, whether the game has drawn it, and the HUD's sprites so far with the names each holds.
- `ds_map_hide_asset clear`: hide nothing.

Some names to hide:

- `icon_mg_deploy`, `icon_blood`, `icon_bandage`: HUD icons.
- `hud_mapmarker`: the marker arrow.
- `sprites/tnt.spr`: the TNT icon.
- `sprites/mapsprites/flames.spr`: a sprite in the map.

## Good to know

- There's no way to hide everything at once: `all` is refused.
- The crosshair has a switch of its own, `ds_hud_hide_crosshair`.

## Related

- [`ds_hud_hide_crosshair`](ds_hud_hide_crosshair.md)
- [`ds_hud_hide_teammate_info`](ds_hud_hide_teammate_info.md)
