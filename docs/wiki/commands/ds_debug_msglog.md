# Log game messages

Writes the game messages you name to the hook log.

Log one:

```
ds_debug_msglog DeathMsg
```

Log everything, which makes a large file:

```
ds_debug_msglog all
```

Stop:

```
ds_debug_msglog clear
```

## Good to know

- The hook log is a text file in `%APPDATA%\dod-studio\logs`, named `dodstudio_goldsrc_hooks_` and the date.
- Type it alone to see what's being logged.
