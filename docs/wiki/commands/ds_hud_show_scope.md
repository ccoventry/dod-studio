# Show the sniper scope

Shows the sniper scope while a demo plays. In a spectated view it's the watched player's rifle.

```
ds_hud_show_scope 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** POV and HLTV demos

## Good to know

- The game itself never draws the scope while a demo plays.
- It shows only while the player is zoomed in.

## Related

- [`ds_spec_match_pov`](ds_spec_match_pov.md)
- [`ds_view_gun_fov`](ds_view_gun_fov.md)
