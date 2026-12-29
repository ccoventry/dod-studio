# List textures with no HD version

Lists every texture that kept its original this session, map by map, and why.

Every map:

```
ds_debug_hd_misses
```

One map:

```
ds_debug_hd_misses dod_anzio
```

Forget the list:

```
ds_debug_hd_misses clear
```

## Good to know

- Needs HD textures on, with `ds_hd_enabled 1`.

## Related

- [`ds_hd_enabled`](ds_hd_enabled.md)
- [`ds_debug_log_texture_loads`](ds_debug_log_texture_loads.md)
