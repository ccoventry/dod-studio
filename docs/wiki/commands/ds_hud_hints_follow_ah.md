# Demo hints follow my _ah

Lets your own `_ah` decide whether a demo shows its hint box, top left. With this on, `_ah 0` hides it.

Hide the hint box:

```
ds_hud_hints_follow_ah 1; _ah 0
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- The game saves `_ah` and tells servers about it, so `_ah 0` turns off hints in live play too.

## Related

- [`ds_hud_hide_mg_hint`](ds_hud_hide_mg_hint.md)
