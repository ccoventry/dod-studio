# Hide names behind walls

With `ds_spec_show_player_info` on, shows names and health only over the players the camera can see, not the ones behind a wall, a door or a crate.

```
ds_spec_hide_info_behind_walls 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** HLTV demos

## Good to know

- Does nothing while `ds_spec_show_player_info` is `0`.
- Glass, fences, grates and leaves don't hide a name, and neither does a model like a tank.

## Related

- [`ds_spec_show_player_info`](ds_spec_show_player_info.md)
- [`ds_spec_xray_show`](ds_spec_xray_show.md)
