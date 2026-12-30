DoD Studio adds these commands and settings to the game while it's running with DoD Studio's hook DLL. Every name starts with `ds_`, and the word after that is its section.

## Sections

{sections}

Looking for one by name? [Commands A to Z](Commands-A-to-Z) has them all on one page.

## How to use them

Most are settings: a name and a value.

```
ds_hud_crosshair_scale 2
```

- **In the console:** type the line. A name alone shows its value now.
- **In Studio:** add the line to Initial Commands, and every capture batch runs it.
- **In a config of yours:** a line in `autoexec.cfg` runs when the game starts.
- **In the game:** the DoD Studio window's Settings tab has most of them. A click there lasts until the game closes. **Copy as commands** copies your changes, for `autoexec.cfg` or Initial Commands.

Settings you type aren't saved: the game forgets them when it closes. The rest are commands that do something once, like `ds_map_clear_decals`.

## Good to know

- With every setting at its default, a demo looks and sounds as the game plays it, apart from a few fixes for clear faults and any HD textures, map configs or light files of yours.
- They're for demos. Never join a server from a game that DoD Studio started: [you risk a VAC ban](https://github.com/ccoventry/dod-studio/blob/main/docs/vac_safety.md).
- No demo you record ever holds a `ds_` command.
- Version 0.2.0 renamed every command from `dodstudio_` to `ds_`. The old names no longer work, and a renamed command's page says what it used to be called.
- To hide something that has no `ds_` setting, see [Hide parts of the HUD](Hide-parts-of-the-HUD).
