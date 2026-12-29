# Review highlights

Answers the highlight that Studio's Review highlights is playing, or moves through them. The keys on screen do the same, so this is mostly for your own binds.

Answer Yes:

```
ds_demo_review yes
```

These words go after `ds_demo_review`. To answer the highlight:

- `yes`, `maybe`, `no`: answer and go on.
- `form`: open the small form for the kill range and the note, as E does.
- `range 2 4`: keep only kills 2 to 4.
- `note nice shot`: write the note.

To move around:

- `replay`: play it again.
- `next`, `back`: the next or the previous one. `next` leaves this one unanswered.
- `next demo`, `back demo`: the first highlight of the next or the previous demo.
- `faster`, `slower`: one step, from 0.25x to 4x.
- `stop`: end the review.

With no review running:

- `ask start`: ask Studio to review the demo that's playing, from its first highlight.
- `ask here`: the same, from now on.

Type `ds_demo_review` alone to see where the review is.

## Good to know

- Start a review in Studio with Review highlights, or in the game on the DoD Studio window's Review tab.
- While a review runs, the console refuses commands that move the demo or the camera.

## Related

- [`ds_ui_review_keys`](ds_ui_review_keys.md)
- [`ds_ui_review_info`](ds_ui_review_info.md)
- [`ds_ui_panel`](ds_ui_panel.md)
