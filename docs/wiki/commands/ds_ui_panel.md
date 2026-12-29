# Open the DoD Studio window

Opens DoD Studio's own window in the game, or closes it.

Open or close it:

```
ds_ui_panel
```

Open it on one tab:

```
ds_ui_panel highlights
```

These go after `ds_ui_panel`:

- `1`, `0`: open it, close it.
- A tab's name: open it on that tab. The tabs are `playback`, `demos`, `highlights`, `review`, `console`, `settings`, `commands` and `studio`.
- `reset`: put the window's layout back to how it came.

## Good to know

- The window sits with the game's own menus, so press ESC to see it.
- A setting you click on its Settings tab is saved for the next time the game starts. Studio's Initial Commands win over it.

## Related

- [`ds_ui_viewdemo_in_panel`](ds_ui_viewdemo_in_panel.md)
- [`ds_ui_console_in_panel`](ds_ui_console_in_panel.md)
- [`ds_demo_review`](ds_demo_review.md)
