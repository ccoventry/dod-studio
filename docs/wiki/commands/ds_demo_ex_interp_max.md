# Raise the limit on ex_interp

Lets the game's `ex_interp` go above 100 milliseconds, for smoother movement between a demo's updates.

Raise the limit:

```
ds_demo_ex_interp_max 200
```

Then, on a line of its own, use it:

```
ex_interp 0.2
```

- **Values:** milliseconds, 51 to 1000
- **Default:** `100`, the game's own limit

## Good to know

- It only moves the limit. `ex_interp`, in seconds, is what changes the movement.
- The 25th Anniversary game already allows 200 for HLTV demos. There, a number under 200 lowers it for them, apart from the default.
