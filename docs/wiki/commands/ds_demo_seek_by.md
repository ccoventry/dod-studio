# Jump forward or back

Jumps forward by this much, or back with a minus.

Forward 30 seconds:

```
ds_demo_seek_by 30
```

Back 30 seconds:

```
ds_demo_seek_by -0:30
```

- **Values:** seconds (`610`), minutes and seconds (`10:10`), or hours too (`1:02:03`)

## Good to know

- Works with demos you open with `viewdemo`, not `playdemo`, once the demo has loaded.
- Good on a key: `bind f5 "ds_demo_seek_by -10"`. Pressed twice, it goes back 20 seconds.

## Related

- [`ds_demo_seek_to`](ds_demo_seek_to.md)
- [`ds_demo_seek_skip_between`](ds_demo_seek_skip_between.md)
