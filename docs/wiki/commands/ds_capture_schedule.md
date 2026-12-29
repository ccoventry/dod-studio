# Run commands at set times

Runs the commands in a text file at their times in the demo. It's an experiment: Studio's Scheduled Commands are the usual way.

Read a file:

`ds_capture_schedule load "C:/clips/my.txt"`

Drop it:

```
ds_capture_schedule clear
```

The file's first line is `dodstudio-schedule 1`. Each line after it is a time in seconds, a tab, then a command.

Type it alone to see how far it got.

## Good to know

- Works with demos you open with `viewdemo`.
- Studio refuses it in Initial and Scheduled Commands.

## Related

- [`ds_demo_seek_to`](ds_demo_seek_to.md)
- [`ds_capture_batch`](ds_capture_batch.md)
