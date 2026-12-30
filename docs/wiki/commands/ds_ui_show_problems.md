# Show problems on the game screen

When something goes wrong, like a refused command, a spray that can't be used or a damaged demo, the Problems tab of the DoD Studio window lists it. This also shows it on the game screen for a few seconds. It never shows in an HLAE or batch capture.

Turn it on:

```
ds_ui_show_problems 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- Off, nothing pops up. See what went wrong with `ds_ui_panel problems`.
- Nothing shows while DoD Studio or HLAE captures, or during Watch in Game. What came up meanwhile shows afterwards.
- The game can't see OBS or the NVIDIA app recording by its own hotkey. Leave it `0` when you record that way.

## Related

- [`ds_ui_panel`](ds_ui_panel.md)
- [`ds_ui_review_info`](ds_ui_review_info.md)
