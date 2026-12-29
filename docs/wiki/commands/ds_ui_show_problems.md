# Show problems on the game screen

When something goes wrong, like a refused command, a spray that can't be used or a damaged demo, a line shows on the game screen for a few seconds. It never shows in an HLAE or batch capture.

Turn it off:

```
ds_ui_show_problems 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on

## Good to know

- Nothing shows while DoD Studio or HLAE captures, or during Watch in Game. What came up meanwhile shows afterwards.
- The game can't see OBS or the NVIDIA app recording by its own hotkey. Set `0` before you record that way.
- Off, the lines still go to the console.

## Related

- [`ds_ui_panel`](ds_ui_panel.md)
- [`ds_ui_review_info`](ds_ui_review_info.md)
