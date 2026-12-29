# Load demos faster

Reads more of the demo in each frame when you open it with `viewdemo`, so it loads about twice as fast.

The game's own pace:

```
ds_demo_fast_load 0
```

- **Values:**
  - `0`: The game's own pace
  - `1`: Fast: 8 milliseconds of each frame
  - `2 to 100`: Your own number of milliseconds
- **Default:** `1`, fast

## Good to know

- More than 8 loads barely faster and plays choppy until the demo has loaded.
- `playdemo` doesn't change.
- With `0`, a long demo can take minutes to load.

## Related

- [`ds_demo_show_load_progress`](ds_demo_show_load_progress.md)
