# Gun field of view

Draws the gun at its own field of view while the world keeps the view's. Lower is bigger.

```
ds_view_gun_fov 90
```

- **Values:** `0` for the view's own, or 10 to 170
- **Default:** `0`, the view's own, as the game draws it
- **Works in:** POV and HLTV demos, and live play

## Good to know

- `90` draws the gun as the game does at `fov 90`, so a wide `mirv_fov` no longer stretches it.
- While a sniper scope is zoomed in, the gun draws as the game has it.
- Far from the view's own number, the muzzle flash, shells and tracers sit off the gun.

## Related

- [`ds_hud_show_scope`](ds_hud_show_scope.md)
