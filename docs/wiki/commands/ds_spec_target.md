# Watch a player

Puts the camera on a player by their number, 1 to 32.

Watch player 5:

```
ds_spec_target 5
```

List every player's number, in the console:

```
ds_hud_deathmsg players
```

- **Values:** a player's number, 1 to 32. With no number, it says who the camera is on
- **Works in:** HLTV demos

## Good to know

- Works while a demo plays, so a config that runs before the demo is too early. When Studio captures an HLTV demo, it does this itself at every clip.
- It doesn't change the camera mode. For their first-person view, type `spec_mode 4` too.
- The numbers belong to one demo: the same player has another number in the next one.

## Related

- [`ds_spec_lock`](ds_spec_lock.md)
- [`ds_demo_seek_to`](ds_demo_seek_to.md)
- [`ds_hud_deathmsg`](ds_hud_deathmsg.md)
