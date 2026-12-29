# Moving POV crosshair

The red crosshair opens while the recorder runs, as it did when they played.

```
ds_hud_crosshair_follow_dynamic 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
- **Works in:** POV demos

## Good to know

- Works with the red crosshair (`cl_xhair_style 0`) and `cl_dynamic_xhair 1`.
- In an HLTV demo, `ds_spec_match_pov` does this.

## Related

- [`ds_spec_match_pov`](ds_spec_match_pov.md)
