# Move the chat

Draws the in-game chat higher or lower.

```
ds_hud_chat_move_up 200
```

- **Values:** pixels, -4096 to 4096. A negative number moves it down
- **Default:** `0`, where the game has it
- **Works in:** POV demos, HLTV demos and live play

## Good to know

- Chat already on screen moves too.
- The line you type on in live play stays where it is.
- To hide the chat, use the game's own `hud_saytext_internal 0`.
