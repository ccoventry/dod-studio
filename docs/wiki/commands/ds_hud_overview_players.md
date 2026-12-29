# Players on the overview map

Which players the overview map shows.

```
ds_hud_overview_players 1
```

- **Values:**
  - `0`: The game's own: the team of the player you're watching
  - `1`: Everyone
  - `2`: The other team
  - `3`: The player you're watching
  - `4`: Nobody
- **Default:** `0`, the game's own: the team of the player you're watching
- **Works in:** HLTV demos

## Good to know

- To open the map, type `_cl_minimap 1` for the full one or `_cl_minimap 2` for the small one.
- A POV demo draws the overview map only with `ds_hud_overview_in_pov 1`.

## Related

- [`ds_hud_overview_layout`](ds_hud_overview_layout.md)
- [`ds_hud_overview_team_marker`](ds_hud_overview_team_marker.md)
- [`ds_hud_overview_hide_speaker`](ds_hud_overview_hide_speaker.md)
