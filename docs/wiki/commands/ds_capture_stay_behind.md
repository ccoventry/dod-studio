# Stay behind your other windows

The game stays behind your other windows while it captures, instead of coming to the front.

```
ds_capture_stay_behind 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- Studio sets this itself for every batch, from Configuration > Pipeline > Keep the Game Behind Your Windows While Capturing.
- A minimised game moves off the screen instead, because a minimised one captures black. Click its taskbar button to bring it back.

## Related

- [`ds_capture_run_in_background`](ds_capture_run_in_background.md)
