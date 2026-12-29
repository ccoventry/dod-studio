# X-ray

Players behind walls, crates and doors show through them as soft shapes in their team's colour.

```
ds_spec_xray_show 1
```

- **Values:**
  - `0`: Off
  - `1`: Players behind something show through it
  - `2`: Also a thin outline around the players in view
- **Default:** `0`, off
- **Works in:** POV and HLTV demos

## Good to know

- In an HLTV demo everyone shows. A POV demo holds only the players its server sent, so not everyone may.
- Players don't show through fences, grates or leaves yet.
- It never works in a live game.
- During Review highlights, the X key turns it on and off.

## Related

- [`ds_spec_xray_allies_color`](ds_spec_xray_allies_color.md)
- [`ds_spec_xray_axis_color`](ds_spec_xray_axis_color.md)
- [`ds_spec_show_player_info`](ds_spec_show_player_info.md)
