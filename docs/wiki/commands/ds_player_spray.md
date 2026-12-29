# Pick your spray

Makes a PNG from the game's logos folder your own spray for live play, from the next connect.

Use `logos\myspray.png`:

```
ds_player_spray myspray
```

List the PNGs, in the console:

```
ds_player_spray
```

List what each player in the demo gets, in the console:

```
ds_player_spray players
```

## Good to know

- It writes `tempdecal.wad`, the game's spray file, and keeps a backup of yours the first time.
- A demo that's already playing keeps the sprays it recorded. For sprays in demos, use Studio's Players table.
- Type it in the game's console. Studio refuses it in Initial and Scheduled Commands.

## Related

- [`ds_player_overrides`](ds_player_overrides.md)
