# Ride a grenade

Puts the view on a thrown grenade and keeps it there until it blows up. It looks where the grenade flies.

The next one by the player you're watching:

```
ds_spec_grenade_cam 1
```

The next one by a player, by name:

```
ds_spec_grenade_cam m00cat
```

Back to your own view:

```
ds_spec_grenade_cam 0
```

- **Values:** `1` the player you're watching, `2` anyone, a player's name or part of it, or `#` and a player's number, like `#5`. `0` off
- **Default:** `0`, off
- **Works in:** HLTV demos. A POV demo needs `dem_forcehltv 1`. `1` needs a player you're watching, in first person or from a chase camera: in Free Look use one of the others

## Good to know

- A live grenade that's picked up is followed too. The view sits at the grenade in the player's hand, then flies on when it's thrown again, whoever throws it.
- After the blast the view stays there. Set `0`, or jump to another moment for the next grenade.
- A grenade that's already in the air counts as the next one. To wait for a new throw, turn it on before the throw.
- For a key that takes the next grenade, put `wait` in between: `bind g "ds_spec_grenade_cam 0; wait; ds_spec_grenade_cam 1"`.
- With `mirv_camexport_mode 1`, HLAE saves the grenade's way as a camera file while you capture.
- `hud_draw 0` hides the HUD, which still belongs to the player you were watching.
- Demos often leave a grenade out just before it blows up. The view then waits where it was last seen. If the demo loses the grenade long before its fuse is out and never shows the blast, the console says so.
- On a map with very many things in it, like `dod_lennon5_b1`, an HLTV demo leaves out nearly every thrown grenade. There the view can only follow one in a player's hand: after the throw it waits where they threw it, and the console says that the demo doesn't show the rest.
- While a review runs, the review has the camera. The command waits until it's over.
- A POV demo only holds a grenade while the player's own game was sent it. In some of them the game doesn't know where the recording player is: while they hold the grenade, the view waits where they caught it. If they catch their own throw at once, the view only starts at their next throw.
- Put quotes around a name with a space: `ds_spec_grenade_cam "big joe"`.

## Related

- [`ds_spec_target`](ds_spec_target.md)
- [`ds_spec_deathcam`](ds_spec_deathcam.md)
- [`ds_hud_deathmsg`](ds_hud_deathmsg.md)
