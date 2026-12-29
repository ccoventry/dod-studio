# Show how far a demo has loaded

The game's own demo bar shows a percent and a progress bar while a demo loads.

Turn it off:

```
ds_demo_show_load_progress 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on

## Good to know

- The DoD Studio window's Playback tab shows this too, so it's for when `ds_ui_viewdemo_in_panel` is `0`.
- Shows only when DoD Studio started the game.

## Related

- [`ds_ui_viewdemo_in_panel`](ds_ui_viewdemo_in_panel.md)
- [`ds_demo_fast_load`](ds_demo_fast_load.md)
