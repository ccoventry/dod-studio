# Kill feed

Shows more kills in the kill feed, moves it, and changes how it looks. It can also hide some players' kills, or change one kill's line.

Show up to 8 lines:

```
ds_hud_deathmsg max 8
```

- **Works in:** POV and HLTV demos, and live play

Type `ds_hud_deathmsg` alone to see what's set now and everything it can do. `default` in place of a value puts most parts back to the game's own, like `ds_hud_deathmsg offset default`.

## Size and place

- `ds_hud_deathmsg max 8`: how many lines show at once, 4 to 127. The game's own is 4, and `max 4` puts it back.
- `ds_hud_deathmsg offset 200`: how far down the feed starts, in pixels.
- `ds_hud_deathmsg scale 2`: weapon icons this many times bigger, 1 to 8. The names keep their size.

## Names

- `ds_hud_deathmsg font Verdana 28 bold shadow`: a Windows font and its size, 4 to 200 pixels. `bold` and `shadow` are optional.
- `ds_hud_deathmsg fallback "Segoe UI"`: up to 4 more fonts, for letters the first one doesn't have.
- `ds_hud_deathmsg outline 2`: a border around the names, 0 to 4 pixels. A colour can follow, like `#0a286e`.

## Boxes

- `ds_hud_deathmsg background 150`: a dark box behind each line, 0 to 255, where 255 is solid. A colour can follow.
- `ds_hud_deathmsg background team 150`: a box behind each name instead, in a dark shade of their team's colour.
- `ds_hud_deathmsg background allies #0a286e`: the box colour for one team, `allies` or `axis`.

## Even lines

- `ds_hud_deathmsg layout even`: every weapon icon sits in a box of the same height, so the lines are evenly spaced. It needs `ds_hd_enabled 1` and the kill-feed icons that DoD Studio's HD Textures page builds.
- `ds_hud_deathmsg gap 16`: the space between each name and the icon, 0 to 64 pixels. Works with `layout even`.

## Show only some kills

- `ds_hud_deathmsg block 5`: hide every line that player 5 is in, as the killer or the victim.
- `ds_hud_deathmsg block !self`: show only the recorder's kills and deaths, in a POV demo.
- `ds_hud_deathmsg block clear`: stop hiding.
- `ds_hud_deathmsg players`: list each player's number and SteamID.

A player can be a number, a SteamID or `self`, the recorder of a POV demo. A number is good for one demo only. A SteamID works in every demo.

## Change or hide one kill

- `ds_hud_deathmsg replace killer self at 7:42 with hide`: hide the kill the recorder got at 7:42.
- `ds_hud_deathmsg replace killer 5 at 7:42 with killer 9`: show it as player 9's kill.
- `ds_hud_deathmsg replace list`, `ds_hud_deathmsg replace remove 1`, `ds_hud_deathmsg replace clear`: see your changes, drop one, or drop them all.

Before `with`, say which kill: `killer`, `victim`, `at` and `in` (a demo's file name), in any order. It needs a killer or a victim. `at` is the time on the demo bar, not the round clock, and matches within 2 seconds. After `with`, say what changes: `killer`, `victim`, `weapon`, or `hide` alone. Only the kill feed changes, not the scoreboard or the demo.

- `ds_hud_deathmsg fake 5 9 garand`: add a line that never happened.

## Empty the feed

- `ds_hud_deathmsg clear`: empty it now.
- `ds_hud_deathmsg clear_on restart 1`: empty it at every new round.
- `ds_hud_deathmsg clear_on death 1`: empty it when the player you're watching dies.

A number after either `1` waits that many seconds first, up to 600.

## Good to know

- A colour is three numbers, like `10 40 110`, or a hex colour, like `#0a286e`.
- Going from 4 lines to more swaps in a longer list, so the kills on screen go until new ones come.
- To hide the kill feed altogether, use the game's own `hud_deathnotice_time 0`.

## Related

- [`ds_player_change_name`](ds_player_change_name.md)
- [`ds_spec_hud_below_bar`](ds_spec_hud_below_bar.md)
- [`ds_hud_objectives`](ds_hud_objectives.md)
