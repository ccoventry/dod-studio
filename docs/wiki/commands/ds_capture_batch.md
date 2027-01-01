# Run a capture batch

Studio uses this to run a capture batch. You don't need to type it, but `stop` and `hold` can help while one runs.

End the batch:

```
ds_capture_batch stop
```

These words go after `ds_capture_batch`:

- `stop`: end the batch.
- `hold`: pause at the next clip, once this one is captured.
- `go`: carry on after a hold.
- `away`: put the game behind your other windows. Needs `ds_capture_stay_behind 1`.
- `start "<file>"` and `recording`: Studio's own.

Type `ds_capture_batch` alone to see where the batch is.

## Good to know

- Studio refuses it in Initial and Scheduled Commands.

## Related

- [`ds_capture_schedule`](ds_capture_schedule.md)
- [`ds_capture_stay_behind`](ds_capture_stay_behind.md)
