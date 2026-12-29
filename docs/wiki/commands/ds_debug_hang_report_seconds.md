# Report a frozen game

When the game draws nothing for this long, writes where it's stuck to the hook log and saves a small file for a bug report. It never closes the game.

```
ds_debug_hang_report_seconds 60
```

- **Values:** seconds, 1 to 3600. `0` turns it off
- **Default:** `20`, 20 seconds

## Good to know

- The files are in `%APPDATA%\dod-studio\logs\dumps`. The newest 5 stay. The hook log is one folder up.
- A map that's still loading textures isn't counted as frozen.

## Related

- [`ds_debug_hang_test`](ds_debug_hang_test.md)
