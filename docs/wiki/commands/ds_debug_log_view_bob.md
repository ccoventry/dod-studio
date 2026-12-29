# Log the view bob

Writes to the hook log the live bob and the recorded bob every frame.

```
ds_debug_log_view_bob 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- In a POV demo it needs `ds_view_follow_cl_bob 1`. An HLTV demo has only the live bob.
- The hook log is a text file in `%APPDATA%\dod-studio\logs`, named `dodstudio_goldsrc_hooks_` and the date.
- It's a line for every frame, so turn it off again soon.

## Related

- [`ds_view_follow_cl_bob`](ds_view_follow_cl_bob.md)
- [`ds_view_hide_screen_shake`](ds_view_hide_screen_shake.md)
