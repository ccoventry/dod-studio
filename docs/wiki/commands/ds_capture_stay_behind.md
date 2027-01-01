# Stay behind your other windows

The game stays behind your other windows while it captures, instead of coming to the front.

```
ds_capture_stay_behind 1
```

- **Values:** `1` stays behind, `2` comes to the front as a recording starts, `0` leaves it to HLAE
- **Default:** `0`, HLAE's own way

## Good to know

- Studio sets this itself for every batch, from Configuration > Pipeline > Keep the Game Behind Your Windows While Capturing.
- With `0`, HLAE moves the window and takes its title bar off as a recording starts, and the first few frames often come out shifted to the right and down, with a black edge. `1` and `2` leave the window alone, so that doesn't happen.
- With `1` and `2`, a minimised game moves off the screen instead, because a minimised one captures black. Click its taskbar button to bring it back. Setting `2` shows a game that was minimised before.
- With `2`, a window you resize goes back to the size the game was started with, which is what gets captured. The game leaves your keyboard alone.

## Related

- [`ds_capture_run_in_background`](ds_capture_run_in_background.md)
