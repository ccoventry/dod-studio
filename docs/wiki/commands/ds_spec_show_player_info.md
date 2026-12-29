# Names over players' heads

Shows a name, a health bar or both over every player, through walls too, except the one you're watching.

```
ds_spec_show_player_info 3
```

- **Values:**
  - `0`: Off
  - `1`: The name
  - `2`: A health bar
  - `3`: Name and health bar
- **Default:** `0`, off
- **Works in:** HLTV demos

## Good to know

- It shows the names on the scoreboard, so `ds_player_change_name` changes them here too.
- POV demos show nothing.

## Related

- [`ds_spec_xray_show`](ds_spec_xray_show.md)
- [`ds_player_change_name`](ds_player_change_name.md)
