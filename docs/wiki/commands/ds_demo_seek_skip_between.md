# Skip what a jump passes over

A jump no longer runs the events and commands in the part of the demo it passes over.

```
ds_demo_seek_skip_between 1
```

- **Values:** `1` on, `0` off
- **Default:** `0`, off

## Good to know

- Leave it off unless you need it. With it on, names, scores and flags can be wrong after a jump, and a POV demo's scoreboard can stay up.
- It doesn't change DoD Studio's own jumps between clips: a capture and Watch in Game always run what they pass over, so names and teams are right in your videos.
- The jump back that [`ds_demo_forcehltv_now`](ds_demo_forcehltv_now.md) makes always runs everything too.

## Related

- [`ds_demo_seek_to`](ds_demo_seek_to.md)
- [`ds_demo_seek_by`](ds_demo_seek_by.md)
