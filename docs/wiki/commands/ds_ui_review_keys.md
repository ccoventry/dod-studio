# Answer highlights with keys

While Review highlights plays, you answer on the game screen with keys.

Turn it off:

```
ds_ui_review_keys 0
```

- **Values:** `1` on, `0` off
- **Default:** `1`, on

The keys:

- **Y**, **M**, **N**: Yes, Maybe, No.
- **R**: play it again.
- **B**, **Space**: back, or on without an answer.
- **PgUp**, **PgDn**: the previous or the next demo.
- **Up**, **Down**: faster, slower.
- **E**: the kill range and the note.
- **X**: X-ray on or off.
- **S**: stop the review.
- **ESC**: the Review tab.

## Good to know

- With `0`, the Review tab opens at the end of each highlight instead.
- For the first second of a highlight, the answer keys do nothing, so a double press can't answer the next one.
- They aren't binds, so your own keys don't change.
- A key you bound to chat does nothing during a review: an open chat line would take every answer key. If the chat line opens anyway, because your key runs an alias, press ESC to close it.
- On any keyboard, each letter is the key that says it. With Greek or Cyrillic letters, the box shows the ones on your keys.

## Related

- [`ds_ui_review_info`](ds_ui_review_info.md)
- [`ds_demo_review`](ds_demo_review.md)
- [`ds_spec_xray_show`](ds_spec_xray_show.md)
