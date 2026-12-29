# Measure frames per second

Times every frame while it's on. When you turn it off, the console prints the average, the 1% and 0.1% lows, and the longest frame.

```
ds_debug_record_frame_times 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- Every frame's time is saved in `%APPDATA%\dod-studio\frame_times.txt`.
