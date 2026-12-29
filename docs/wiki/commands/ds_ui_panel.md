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
- A tab's name: open it on that tab. The tabs are `demos`, `highlights`, `settings`, `commands`, `review` and `problems`. `playback` and `console`, always in view, just open the window.
- `reset`: put the window's layout back to how it came.

## Good to know

- The window sits with the game's own menus, so press ESC to see it.
- A setting you click on its Settings tab lasts until the game closes. **Copy as commands** there copies your changes for `autoexec.cfg` or Studio's Initial Commands.
- The Problems tab lists what went wrong in this game, like a refused command or a damaged demo. Its name shows how many are new.

## Related

- [`ds_ui_viewdemo_in_panel`](ds_ui_viewdemo_in_panel.md)
- [`ds_ui_console_in_panel`](ds_ui_console_in_panel.md)
- [`ds_demo_review`](ds_demo_review.md)
- [`ds_ui_show_problems`](ds_ui_show_problems.md)
