# Studio UI guidelines

How Studio's pages talk and behave, settled one decision at a time on real pages. Each rule names the decision it came from so a case it doesn't fit can be argued on its merits. App text itself lives in the catalogs (`studio/src/strings/`, CLAUDE.md "App text is a named constant"); this file is about what the text says and how a control behaves.

## Copy

- **No internal mechanism names in UI text.** "Decals" is fine; "decal flush" and "decal ring" are not. Say what happens: "the app clears decals between clips".
- **Errors give a plain reason in the toast** ("File too short to be a demo", "Not a Half-Life demo (bad header)", "Demo is corrupt partway through"); the raw Rust error goes to the activity log (#457).
- **Counts are exact and not misleading:** "0 new or changed demos found, 12 already in the queue", never a count that hides what was skipped.
- **"Characters", not "bytes", for typed text.**
- **Players are written about without a gender** (CLAUDE.md, #2062): "their own spray", "when they die".

## Controls

Settled live on the HD map list (PR #422):

- **User-entered lists are chips** (label, count, ×) that wrap, not rows with Remove buttons or a scroll box.
- **State shows as colour on the control with a drawn legend,** not a sentence. A greyed checkbox reads as read-only, so grey means "can't change this", nothing else.
- **One matching rule everywhere:** a search reads text exactly as a list line would.
- **Merge boxes that do the same job** (search + add = one box with "Add as a line").
- **Explanations go in tooltips and short marks** (`∗`, `∗2`), not inline row text; a status line under Save is only for save results. Exception (#1487): a Configuration setting with trade-offs gets a short visible description under or next to the field, not a hover tooltip. Tooltips stay for row marks and dense lists.
- **A click that can't do the obvious thing points at why** (flash the chip that picked the map).
- **Dim a control when it is one precondition away from applying; hide it when it is irrelevant to the current mode** (the OBS review).
- **Grey out, don't explain after the click.** A button that can do nothing right now is disabled with a tooltip saying why, rather than clickable and then showing a small note. The same for a control whose state isn't final yet: don't show it until it is (Split Maps lists a card only once its lengths are read).
- **Warn, don't restrict.** A choice is blocked only when it can't work on any machine (an engine or file-format limit). A choice that ran badly on one PC stays available with a warning, made specific to the person's own result when they have run the relevant test (300 fps for OBS stays selectable; the owner's decision on the OBS capture settings).

## Lists of things to fix (#2065, PR #2136)

Not a box that grows inside the queue: a compact warning bar with counts ("⚠ N demos need attention: ...") and a prominent primary button that opens a window like Find by Player's. In it, one scrolling table per issue (Demo · Problem · Action · ×, about 8 rows), plain action labels ("Split", not the row badge text), an "all" button per heading where each item is safe to act on alone (Split all, Repair all, Dismiss all, Remove all) and none where each item is a guess to look at (no Group all). Remove from project is the queue's garbage-can icon. The bar makes clear that these should be resolved.

## What a feature may decide for the user

- **Never treat a newer capture as a replacement for an older one** (#1525). The same sheet row is captured more than once for different versions (another angle, other settings, another length), not only to fix a broken one. Features that relink, export, clean up or pick "the" render of a highlight act only on what the user chose or on facts (a file moved: same content), never on "newer = replacement". Offer the choice; don't infer it.
- **A keyboard shortcut is a decision, not a convenience** (PR #780). Backspace bound to the Demos tab's Up "as in Explorer" also went up a folder on every character deleted in Search: vgui2 text boxes pass Backspace on to the page after using it. A new shortcut goes on the owner's standing list (#1936) before it is built, with the key, what it does, how it stays out of text boxes (check focus or intercept the key before it reaches the tab, and what else that intercept could break) and the risks. The engine's own behaviour (Enter on a selected list row) is not a new shortcut.

## Trying a change

When two layouts are both defensible, show them side by side rather than describe them: a second worktree runs Studio on another Vite port (`npx tauri dev --config src-tauri/tauri.dev-5174.json`, or the agent kit's throwaway Studio, `tools/agent-kit/README.md`).
