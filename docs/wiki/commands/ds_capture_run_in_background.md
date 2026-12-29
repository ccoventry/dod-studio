# Full speed in the background

The game keeps running at full speed while another window is in front.

```
ds_capture_run_in_background 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- Studio turns this on itself for every capture batch.
- Without it, the game slows to about 45 frames a second behind another window.

## Related

- [`ds_capture_stay_behind`](ds_capture_stay_behind.md)
