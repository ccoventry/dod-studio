# The game's own menus (GameUI, vgui2) and DoD Studio's window in them

What the hook DLL learned about `GameUI.dll` and `vgui2.dll` while building `ds_ui_panel` (DoD Studio's own window inside the game, #565) and the pieces around it. Offsets are per build (pre-Anniversary and 25th Anniversary); the code keeps them in tables (`goldsrc-hooks/src/studio_panel.rs` `BUILDS`) and `goldsrc-hooks/tools/verify_studio_panel.py` re-checks them. Count vftable slots from the disassembly, never from the Source SDK header: GoldSrc's interfaces differ by one slot here and there (`VGUI_Input004` slot 3 takes arguments, `GetFocus` is slot 4, and calling slot 3 bare crashed).

## 1. Where layouts come from

- `dod\resource` overrides `valve\resource`. `dod_addon\resource\*.res` overrides `dod\resource` **only with `-addons`**, which Studio passes on every HLAE launch (#412).
- The game's own `.res` files are the user's. Studio ships its layouts in `dod_addon`, or in `dod\dodstudio_ui` without `-addons`, never over `dod\resource` (`dod_addon\resource\GameMenu.res` and `dodstudio_ui\` are the pieces).
- **Build Mode** (Ctrl+Shift+Alt+B) can design a layout, but its Save writes over the user's own `.res`. It once added a `Button1` with the command `engine quit` to `DemoPlayerFileDialog.res`; with `engine_buttons` (#411) a double-click in the Load Demo window then quit the game. After a crash right after a Load Demo double-click, read the hook log for `engine_buttons: a window's button ran`.
- With `-addons`, both builds load `dod_addon\resource\background\800_*_loading.tga` over `dod\resource\background`; Anniversary at 16:9 uses the 800 set, not valve's `21_9_*`.

## 2. Menu items and commands

- A `GameMenu.res` item `engine <cmd>` runs the command, then GameUI hides the menu (`CTaskbar::OnCommand` calls `pfnClientCmd`, then `BaseUI001` slot 7 `HideGameUI`; slot 8 is `ActivateGameUI`). Neither is a toggle: call each only when the menu's shown state needs it.
- DoD Studio's own menu item is handled inside `CTaskbar::OnCommand` (vftable slot 87, on a per-object copy of the vftable), so the menu does not flash.
- `engine ...` buttons inside other windows did nothing until #411.
- `toggleconsole` (pre-Anniversary `hw.dll+0x2c690`) keys off `IGameConsole::IsConsoleVisible`.
- `ds_ui_panel <tab>` brings the menu up around the window; a bare `viewdemo`'s swap does not. A review closes its window and menu through a flag the next `studio_panel::poll` acts on, outside the review's mutex.
- Opening the game's own Load Demo window: type bare `viewdemo`. It opens the demo bar, whose Load button opens the stock window. `demoui` is a Source command; DoD 1.3 has none.

## 3. How the window is built (#565)

- `operator new` plus `Frame::Frame`, parented to `"TaskBar"` (a popup parented to an inner panel once never showed), then `LoadControlSettings`, `Activate` (slot 160) and `OnCommand` (slot 87) through a copied vftable.
- Tabs are a `PropertySheet`, as `COptionsDialog` does it, one `.res` per tab in `dodstudio_ui`. The playback controls and the console are two more pages of the same class, left out of the sheet and placed on the window over and under it (#899).
- **Loans:** other windows' live controls (the VCR bar's TimeSlider, TimeLabel and nine buttons, the console's history and entry) are reparented with `IPanel::SetParent` into `...Slot` controls on our window and handed back when it closes. The stock bar is parked off screen, not hidden, because hidden panels stop thinking.
- Settings-tab CheckButtons named `cvar_<name>` are polled in both directions.
- vgui2 slots (both builds, all in `verify_studio_panel.py`): Panel 47 `SetEnabled(bool)` (`ApplySettings` calls it with the `enabled` key), 58 `InvalidateLayout(bool layoutNow, bool reloadScheme)`; Menu 166 `SetFixedWidth(int)` (a ComboBox resets it to its own width at every open, so widen while it is open); ListPanel 99 `OnMouseWheeled(int)`, which is the scroll bar's `SetValue(GetValue() - 3 * delta)`.
- vgui2.dll's interfaces: `VGUI_Input004` (CInputWin32), `VGUI_Panel007`, `VGUI_Surface026` (in hw.dll, for the hook), `VGUI_ivgui006`, `VGUI_Scheme009`, `VGUI_System009`, `VGUI_Localize003`.

## 4. Traps

- **ESC** hides GameUI around our window but leaves the window's own visible flag set: check visibility up the parent chain.
- **Anniversary ESC** closes and deletes every GameUI `Frame` unless #396's `frame_esc` patch (2 bytes in the shared `Frame::OnKeyCodePressed`, vftable slot 100) is in. A kept `VPANEL` handle to a deleted panel crashes vgui2 on any call, so only use handles still listed as GameUI popups.
- **A page hears every button that was ever put on it** (#565, #899): a lent button's command goes to its own window, which acts on it, and to each page it was lent to, a page of the window from before `ds_ui_panel reset` included, and it still does once the button is back home. Drop the copy (`loans::is_copy`), or the press counts twice.
- Windows keep their position within a session, but the VCR bar re-centres when it reopens (#410 remembers layouts). The Anniversary VCR bar cannot be resized.
- Screen grabs come back blank while the display is off, and frames fade in over about a second.
- **The VCR bar's stale slider** (#663, #715): `CDemoPlayerDialog::Update` (which `OnThink` and `OnCommand` call; GameUI pre-Anniversary `+0x1f9f0`, Anniversary `+0x26b50`) seeks and pauses whenever the slider value differs from its own `m_iLastValue` (`+0x29c`, Anniversary `+0x2a4`; slider `+0x250` / `+0x258`), and it only thinks while shown. After a second `viewdemo` the first ESC therefore jumped to the demo's first whole second, paused. The hook keeps the hidden bar in step. Stock DoD's first ESC after a `viewdemo` stalls and may jump playback on its own.
- **Focus:** `VGUI_Input004` slot 4 `GetFocus()` returns the context's key focus (`+0x1c4` pre-Anniversary). The console dialog's Up/Down history step moves focus off a borrowed input line a frame later (#786), so refocus from the poll, not in the key handler.
- **Hiding rows** shrinks a list's scroll range but does not re-clamp the value: the list looks empty until a scroll. Lay the list out (slot 58 with `true`) before wheeling, or the clamp uses the old range and the bar sits above its top taking no clicks.
- A `TextEntry` passes Backspace and other keys up to its parent page after using them, so a page-level key handler fires while typing.
- **Anniversary GameUI has asserts compiled in** (pre-Anniversary's does not). A click on a `TextEntry` that shows no line raised `UtlVector.h` 184 and `UtlMemory.h` 155 dialogs per click: `TextEntry::PixelToCursorSpace` (GameUI `+0x65900`) reads `m_LineBreaks[0]` of an empty list (`+0xa4` memory, `+0xb0` count). The kill range and note form makes its boxes taller than their font so each shows a line (#1311, `text_entry_vftable` / `text_entry_font` in `studio_panel.rs`).

## 5. Load Demo (#409)

`CDemoPlayerFileDialog` fills its list once, in the constructor, through `IFileSystem` `FindFirst` / `FindNext` (`VFileSystem009` slots `+0x6c` / `+0x70`) filtered on GameUI's `"*.dem"` literal. "Load" posts `DemoSelected`, which runs `viewdemo` after cutting only at `;` or a newline, so subfolders and `../` work. A folder emoji draws as a box in the game's fonts; the squares and arrows U+25A0, U+25B6 and U+2191 draw on both builds.

Sorting (#790, #796): the list has sort column -1 yet sorts each row in as it is added, by whole path (quoted demos sort before `../`). `ApplyItemChanges` re-indexes a row but does not move it on screen; `OnSetSortColumn` (slot 190) on a new column sorts ascending and on the current one flips. `SetItemVisible` (slot 171) puts a row shown again at the **end** of the visible rows, so with no sort column refill the matching rows instead of hiding (#804). `AddItem` keeps its own `MakeCopy` of a row, so the Highlights tab frees each row it built straight after with `KeyValues::deleteThis` (slot 24, #812). The list's sort state sits at `+0xfc` / `+0x104` pre-Anniversary and `+0x100` / `+0x108` on Anniversary (#620).

## 6. Lists with pictures (#779)

GameUI's `ListPanel` has image columns: `AddColumnHeader` with flag 4, `SetImageList(ImageList *, bool)` at slot 174, and each row's `int` under the column key (`KeyValues::SetInt`, slot 18) indexes the list (0 is none). `ImageList` is a `CUtlVector<IImage *>` plus a delete flag (0x18 bytes). Our images are hand-made `IImage` objects (vftable: `Paint`, `SetPos`, `GetContentSize`, `GetSize`, `SetSize`, `SetColor`) painting through `VGUI_Surface026`: slot 8 `DrawSetColor(r,g,b,a)`, 26 `DrawSetTextureRGBA`, 27 `DrawSetTexture`, 29 `DrawTexturedRect`, 31 `CreateNewTextureID(bool)`, all read out of vgui2.dll's `Bitmap` / `MemoryBitmap` (`verify_list_icons.py`).

The RTTI class lists of GameUI.dll, vgui2.dll and ServerBrowser.dll (both builds) have `ListPanel`, `SectionedListPanel`, `ComboBox`, `ImagePanel`, `Menu`, `MenuButton`, `Divider`, `Tooltip` and `PanelListPanel`, but no `TreeView` and no `FileOpenDialog`: a tree has to be faked with indented rows.
