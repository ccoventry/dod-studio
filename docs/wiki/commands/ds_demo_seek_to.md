# Jump to a time

Jumps to a time in the demo, on the clock the demo bar shows.

```
ds_demo_seek_to 10:10
```

Jump, then watch player 5:

`ds_demo_seek_to 10:10 ds_spec_target 5`

- **Values:** seconds (`610`), minutes and seconds (`10:10`), or hours too (`1:02:03`)

## Good to know

- Works with demos you open with `viewdemo`, not `playdemo`.
- On the same line as `viewdemo`, it waits until the demo has loaded: `viewdemo mydemo; ds_demo_seek_to 10:05`.
- A command after the time runs once it's there. Put quotes around several: `"spec_mode 4; ds_spec_target 5"`.
- A long jump takes a second or two. Names, scores and flags are right where it lands.

## Related

- [`ds_demo_seek_by`](ds_demo_seek_by.md)
- [`ds_demo_seek_skip_between`](ds_demo_seek_skip_between.md)
- [`ds_spec_target`](ds_spec_target.md)
