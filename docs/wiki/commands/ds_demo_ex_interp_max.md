# Raise the limit on ex_interp

Lets the game's `ex_interp` go above 100 milliseconds, for smoother movement between a demo's updates.

Raise the limit, then use it:

`ds_demo_ex_interp_max 200; ex_interp 0.2`

- **Values:** milliseconds, 51 to 1000
- **Default:** `100`, the game's own limit

## Good to know

- It only moves the limit. `ex_interp`, in seconds, is what changes the movement.
- The 25th Anniversary game already allows 200 for HLTV demos.
