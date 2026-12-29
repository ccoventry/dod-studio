# Stop models flickering

Strafing players no longer flicker round for a frame.

Turn it off:

```
ds_player_fix_model_flicker 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on
- **Works in:** HLTV demos

## Good to know

- The flicker comes when the game draws more frames than the demo holds.
