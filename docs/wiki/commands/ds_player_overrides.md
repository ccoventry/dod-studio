# Use Studio's sprays and crosshairs

Sprays and crosshairs in demos follow Studio's Players table (Configuration > Players).

```
ds_player_overrides 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- Studio sets this itself when it starts the game, from "Use in the game" on that tab.
- In a POV demo, the crosshairs need your own `cl_xhair_style` at 1 to 16. At 0, the game's default, you get the red crosshair.
- A crosshair changes on the next frame. A spray already on a wall stays until you load the demo again.

## Related

- [`ds_player_spray`](ds_player_spray.md)
