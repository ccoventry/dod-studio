The game has settings of its own for much of the HUD, and DoD Studio adds one only for what they can't reach. This page has both.

## With the game's own settings

- **Everything:** `hud_draw 0`. The scoreboard, the spectator bars, the overview map, the hint box and the command menu still show.
- **Chat:** `hud_saytext_internal 0`
- **Kill feed:** `hud_deathnotice_time 0`. Lines already up stay until their time runs out.
- **Objective icons:** `cl_hud_objectives 0`
- **Objective timer:** `cl_hud_objtimer 0`
- **Reinforcement clock:** `cl_hud_reinforcements 0`
- **Icon over teammates' heads:** `cl_identiconmode 0`

The game saves the `cl_hud_` settings and `hud_deathnotice_time` when it closes, so they carry over into live play, also when Studio's Initial Commands set them. Set them back afterwards.

## With DoD Studio's

- **Crosshair:** [`ds_hud_hide_crosshair 1`](ds_hud_hide_crosshair)
- **Some players' kills:** [`ds_hud_deathmsg block`](ds_hud_deathmsg)
- **Scoreboard:** [`ds_hud_hide_scoreboard 1`](ds_hud_hide_scoreboard)
- **Teammate's name and health:** [`ds_hud_hide_teammate_info 1`](ds_hud_hide_teammate_info)
- **Weapon list:** [`ds_hud_hide_weapon_list 1`](ds_hud_hide_weapon_list)
- **Command and voice menus:** [`ds_hud_hide_command_menus 1`](ds_hud_hide_command_menus)
- **MG reload prompt:** [`ds_hud_hide_mg_hint 1`](ds_hud_hide_mg_hint)
- **Hint box, top left:** [`ds_hud_hints_follow_ah 1`](ds_hud_hints_follow_ah), then `_ah 0`
- **One icon or sprite:** [`ds_map_hide_asset add icon_bandage`](ds_map_hide_asset)

## Messages

- **The map's:** [`ds_hud_hide_map_text 1`](ds_hud_hide_map_text)
- **A clan match's:** [`ds_hud_hide_clan_text 1`](ds_hud_hide_clan_text)
- **Server plugins':** [`ds_hud_hide_plugin_text 1`](ds_hud_hide_plugin_text)
- **The server's, mid-screen:** [`ds_hud_hide_center_text 1`](ds_hud_hide_center_text)
- **HLTV's:** [`ds_spec_hide_hltv_messages 1`](ds_spec_hide_hltv_messages)
- **The camera mode's name:** [`ds_spec_hide_text 1`](ds_spec_hide_text)
- **Spectator bars:** [`ds_spec_hide_bars 1`](ds_spec_hide_bars)
