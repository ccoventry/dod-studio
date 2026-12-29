# Fix demos on an older map build

For a demo recorded on an older build of its map: draws each wall, door and water where it belongs, and hides what today's map no longer has.

Turn it off:

```
ds_map_fix_old_build 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on
- **Works in:** POV and HLTV demos

## Good to know

- Without it, such a demo can show black boxes, solid water or walls in the wrong place.
- A demo on the same build as your map doesn't change.
