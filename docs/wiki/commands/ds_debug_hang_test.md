# Freeze the game on purpose

Stops the game for this many seconds, to check that `ds_debug_hang_report_seconds` works.

Report a freeze after 2 seconds:

```
ds_debug_hang_report_seconds 2
```

Then freeze for 5:

```
ds_debug_hang_test 5
```

- **Values:** seconds, 1 to 120

## Good to know

- Works only at the main menu, in a game started with the launch option `-ds_hang_test`.
- Set the report at least 2 seconds shorter than the freeze.
- Studio refuses it in Initial and Scheduled Commands.

## Related

- [`ds_debug_hang_report_seconds`](ds_debug_hang_report_seconds.md)
