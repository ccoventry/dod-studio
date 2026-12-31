# Stay behind your other windows

The game stays behind your other windows while it captures, instead of coming to the front.

```
ds_capture_stay_behind 1
```

- **Values:** `1` stays behind, `2` comes to the front as a recording starts, `0` leaves it to HLAE
- **Default:** `0`, off

## Good to know

- Studio sets this itself for every batch, from Configuration > Pipeline > Keep the Game Behind Your Windows While Capturing.
- With `0`, HLAE takes the window's title bar off as a recording starts, and the first frame or two can come out a little to the right and down, with a black edge. `1` and `2` leave the title bar on, so that doesn't happen.
- A minimised game moves off the screen instead, because a minimised one captures black. Click its taskbar button to bring it back.

## Related

- [`ds_capture_run_in_background`](ds_capture_run_in_background.md)
