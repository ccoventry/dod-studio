# Skip the demo's gun resets

With Match the player's own view on, the gun no longer snaps back to idle in the middle of a draw, shot or reload.

Turn it off:

```
ds_spec_skip_recorded_gun_resets 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on
- **Works in:** HLTV demos

## Good to know

- Does nothing while `ds_spec_match_pov` is off.
- It matters for demos recorded by someone spectating on an HLTV server. Their game wrote a gun reset into the demo at every weapon switch of the player they watched.

## Related

- [`ds_spec_match_pov`](ds_spec_match_pov.md)
