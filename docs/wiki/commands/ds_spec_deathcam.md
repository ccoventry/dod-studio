# Show the player's death cam

When the player you're watching dies, shows the death cam their own recording shows, then their eyes again.

```
ds_spec_deathcam 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** HLTV demos

## Good to know

- The camera sits behind their body, pulls back and turns to the killer for 2.4 seconds. Then it's their own eyes until they respawn.
- Without it, the dead player's view rolls over and their dropped weapon fills the screen.
- Works while you watch in first person.

## Related

- [`ds_spec_lock`](ds_spec_lock.md)
- [`ds_spec_match_pov`](ds_spec_match_pov.md)
