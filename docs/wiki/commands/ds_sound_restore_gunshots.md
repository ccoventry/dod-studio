# Play gunshots a demo left out

Plays the gunshots a demo fired but holds no sound for.

```
ds_sound_restore_gunshots 1
```

- **Values:**
  - `0`: Off
  - `1`: On
  - `2`: On, and writes each one to the hook log in `%APPDATA%\dod-studio\logs`
- **Default:** `0`, off
- **Works in:** POV and HLTV demos

## Good to know

- The muzzle flash, the tracer and the impact come back too.
- HLTV demos leave out the most. In a POV demo it's mostly other players' shots.

## Related

- [`ds_spec_match_pov`](ds_spec_match_pov.md)
