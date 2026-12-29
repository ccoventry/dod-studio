# Put back the game's detail textures bug

Turns off a fix, to compare. The game sometimes draws a wall without its detail texture, depending on where the camera stands. DoD Studio fixes that, and `1` brings it back.

```
ds_debug_keep_detail_cache 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off
