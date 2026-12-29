# Allow map shaders

Lets the engine draw a map's surfaces with its shaders while a demo plays.

```
ds_map_allow_shaders 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- 25th Anniversary game only. It does nothing on the pre-Anniversary game, and the console says so.
- Needs `gl_use_shaders 1` too.
- The game's own `gl_reloadshaders` reads the shader files again while you edit them.
