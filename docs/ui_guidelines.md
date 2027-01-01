# Studio UI guidelines

How Studio's pages talk and behave, settled one decision at a time on real pages. Where a rule came out of a decision on a PR or issue, it names it, so a case it doesn't fit can be argued on its merits. App text itself lives in the catalogs (`studio/src/strings/`, CLAUDE.md "App text is a named constant"); this file is about what the text says and how a control behaves.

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
- **Grey out, don't explain after the click.** A control that can do nothing right now (a precondition is missing) is disabled with a tooltip saying why, rather than clickable and then showing a small note. The same for a control whose state isn't final yet: don't show it until it is (Split Maps lists a card only once its lengths are read). Hide a control that is irrelevant to the current mode altogether (the OBS review). The one exception is the next rule.
- **A control whose state is set by something else on the page stays enabled and points at it.** Unticking a map that a pattern chip picked flashes that chip and changes nothing (`studio/src/hd_pane.js`): greying the box would hide where the state comes from, and a note after the click would say in words what the flash shows.
- **Warn, don't restrict, on performance and quality choices.** A setting that ran badly on one PC (300 fps for OBS) stays selectable with a warning, made specific to the person's own result when they have run the relevant test: what one machine can do is that machine's business (the owner's decision on the OBS capture settings). This is about speeds, sizes and quality trade-offs. Commands that would break a capture or the pipeline are refused by tier (`command_tiers.md`), and nothing that `vac_safety.md` rules out is offered at all.

## Lists of things to fix (#2065, PR #2136)

Not a box that grows inside the queue: a compact warning bar with counts ("⚠ N demos need attention: ...") and a prominent primary button that opens a window like Find by Player's. In it, one scrolling table per issue (Demo · Problem · Action · ×, about 8 rows), plain action labels ("Split", not the row badge text), an "all" button per heading where each item is safe to act on alone (Split all, Repair all, Dismiss all, Remove all) and none where each item is a guess to look at (no Group all). Remove from project is the queue's garbage-can icon. The bar makes clear that these should be resolved. The unfinished new look says it in one plain line with "Fix…" as a text button (`demos_page.js`): its list has one main button, Review.

## What a feature may decide for the user

- **Never treat a newer capture as a replacement for an older one** (#1525). The same sheet row is captured more than once for different versions (another angle, other settings, another length), not only to fix a broken one. Features that relink, export, clean up or pick "the" render of a highlight act only on what the user chose or on facts (a file moved: same content), never on "newer = replacement". Offer the choice; don't infer it.
- **A keyboard shortcut is a decision, not a convenience** (PR #780). Backspace bound to the Demos tab's Up "as in Explorer" also went up a folder on every character deleted in Search: vgui2 text boxes pass Backspace on to the page after using it. A new shortcut goes on the owner's standing list (#1936) before it is built, with the key, what it does, how it stays out of text boxes (check focus or intercept the key before it reaches the tab, and what else that intercept could break) and the risks. The engine's own behaviour (Enter on a selected list row) is not a new shortcut.

## Trying a change

When two layouts are both defensible, show them side by side rather than describe them: the agent kit's throwaway Studio runs a second copy from another worktree on its own ports (`tools/agent-kit/README.md`, "A throwaway Studio").
