# HUD below the spectator bar

Puts the objectives, their timer, the kill feed and the minimap just below the spectator bar, where the game draws them over it.

```
ds_spec_hud_below_bar 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** Spectating, in a demo or live

## Good to know

- With `ds_spec_hide_bars 1` they go to the top of the screen, where a POV demo has them.
- A place you set yourself with `ds_hud_objectives`, `ds_hud_deathmsg offset` or `ds_hud_overview_layout` wins.

## Related

- [`ds_spec_hide_bars`](ds_spec_hide_bars.md)
- [`ds_hud_objectives`](ds_hud_objectives.md)
- [`ds_hud_deathmsg`](ds_hud_deathmsg.md)
- [`ds_hud_overview_layout`](ds_hud_overview_layout.md)
