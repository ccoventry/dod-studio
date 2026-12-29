# Stay on the player who died

Keeps the camera on the player you're watching when they die. Without it, the game moves to the next player four seconds later.

```
ds_spec_lock 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** HLTV demos

## Good to know

- Studio turns this on itself when it captures an HLTV demo.
- Your own keys still change player, except during Review highlights.

## Related

- [`ds_spec_deathcam`](ds_spec_deathcam.md)
- [`ds_spec_target`](ds_spec_target.md)
