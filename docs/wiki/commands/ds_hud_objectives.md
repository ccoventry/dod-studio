# Objective icons

Makes the flag icons and their timer bigger, or moves them.

Twice the size:

```
ds_hud_objectives scale 2
```

- **Works in:** POV and HLTV demos, and live play

Type `ds_hud_objectives` alone to see what's set now.

- `ds_hud_objectives scale 2`: the icons, their player counts and the timer, 1 to 8 times bigger.
- `ds_hud_objectives count_scale 3`: only the player count under a flag, like 1/2, 1 to 8 times its own size.
- `ds_hud_objectives offset 200`: how far down the icons are, in pixels.
- `ds_hud_objectives xoffset 400`: how far across the row of icons starts, in pixels.
- `ds_hud_objectives timer 200`: how far down the timer is, in pixels.

`default` in place of the number puts one back, like `ds_hud_objectives scale default`.

## Good to know

- The places are the same in a POV demo and while spectating. The game's own aren't.
- The timer can't move sideways.
- To hide them, use the game's own `cl_hud_objectives 0` and `cl_hud_objtimer 0`.

## Related

- [`ds_spec_hud_below_bar`](ds_spec_hud_below_bar.md)
- [`ds_hud_overview_layout`](ds_hud_overview_layout.md)
