# Rename a player

Changes a player's name everywhere it shows while a demo plays: the kill feed, the scoreboard, the chat and the lines about joining. The demo file stays as it is.

The recorder of a POV demo:

`ds_player_change_name add id self to "New name"`

A player by SteamID, in every demo:

`ds_player_change_name add id STEAM_0:1:5550002 to "New name"`

- `ds_player_change_name add id <player> to <name>`: rename a player. The player is a number from 1 to 32, a SteamID, or `self` for the recorder of a POV demo.
- `ds_player_change_name add id <player> in <demo> to <name>`: only in that demo. Leave `.dem` off its file name. `*` stands for anything, like `in wsod25_r03_*`.
- `ds_player_change_name list`: your renames, with a number for each.
- `ds_player_change_name remove 1`: drop rename 1.
- `ds_player_change_name clear`: drop them all.

## Good to know

- Put the name in quotes if it has spaces or any of `: , ( ) { } '`. It can be up to 63 characters, and can't have a `%`.
- `self` or a number is a different player in each demo, so add `in` or use a SteamID.
- `ds_hud_deathmsg players` lists every player's number and SteamID.

## Related

- [`ds_hud_deathmsg`](ds_hud_deathmsg.md)
- [`ds_spec_show_player_info`](ds_spec_show_player_info.md)
