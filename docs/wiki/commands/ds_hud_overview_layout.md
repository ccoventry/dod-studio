# Place the overview map

Moves and resizes the overview map: the small one or the full one.

A bigger small map, on a 1440p screen:

`ds_hud_overview_layout mini 1400 6 1152 648`

The full map over the whole screen, at 1440p:

`ds_hud_overview_layout full 0 0 2560 1440`

Back to the game's own places, from the next map load:

```
ds_hud_overview_layout default
```

- **Values:** `mini` or `full`, then four numbers in pixels: from the left, from the top, how wide, how tall
- **Works in:** HLTV demos and live play

## Good to know

- Type it alone to see where both maps are now.
- The map closes while the player you're watching looks through a scope. The game does that, not this command.

## Related

- [`ds_hud_overview_players`](ds_hud_overview_players.md)
- [`ds_hud_overview_team_marker`](ds_hud_overview_team_marker.md)
- [`ds_hud_overview_hide_speaker`](ds_hud_overview_hide_speaker.md)
- [`ds_spec_hud_below_bar`](ds_spec_hud_below_bar.md)
