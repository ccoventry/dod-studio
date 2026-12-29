# Match the player's own view

Makes a spectated first-person view look like the player's own recording: the gun's animations, the crosshair, and the camera as they crouch, go prone or crawl.

```
ds_spec_match_pov 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** HLTV demos

## Good to know

- One switch for several things: the gun's firing, reloading and drawing animations, the crosshair, the camera going down as they crouch or go prone, where they look while they crawl, and the gun lowering while they sprint, jump or climb.
- The crosshair is your own (`cl_xhair_style`), drawn as it is in a POV demo. For a crosshair per player, use Studio's Players table with `ds_player_overrides 1`.
- It hides when theirs would: while sprinting, jumping, crawling, going prone, reloading, switching weapons or on a ladder, and with a knife, a sniper rifle or a machine gun that isn't deployed.
- Their sniper scope is a setting of its own, `ds_hud_show_scope`, and so are gunshots the demo left out, `ds_sound_restore_gunshots`.

## Related

- [`ds_spec_skip_recorded_gun_resets`](ds_spec_skip_recorded_gun_resets.md)
- [`ds_hud_show_scope`](ds_hud_show_scope.md)
- [`ds_sound_restore_gunshots`](ds_sound_restore_gunshots.md)
- [`ds_spec_deathcam`](ds_spec_deathcam.md)
- [`ds_player_overrides`](ds_player_overrides.md)
