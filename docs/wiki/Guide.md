# Guide

DoD Studio turns your Day of Defeat 1.3 demos into highlight clips. This page takes you from a folder of demos to a finished clip, then says what the other pages are for.

## Before you start

**Never join a game server from a game that DoD Studio started: you risk a VAC ban.** It loads HLAE and its own DLL into the game, which is what VAC looks for. Use that game for demos only. To play, close it and start Day of Defeat from Steam. More in [VAC safety](https://github.com/ccoventry/dod-studio/blob/main/docs/vac_safety.md).

You need:

- **Day of Defeat on Steam.** The pre-Anniversary and the 25th Anniversary versions both work.
- **[HLAE](https://www.advancedfx.org/)**, which captures the game.
- **[FFmpeg](https://ffmpeg.org/)**, which makes the finished videos. You can capture without it, but not render.
- **Room on a drive.** Captures are large, many gigabytes a minute at the default settings. DoD Studio also leaves 50 GB free on the Windows drive and 15 GB on others.

## Set up

Setup opens the first time you start DoD Studio. You can open it again from **Help > Setup…**. It has six steps:

1. **Day of Defeat.** Pick your Half-Life's `hl.exe`, then the game folder. **Make a movie copy…** makes a second `dod` folder for movies, so your movie configs, models and sounds stay out of the game you play online.
2. **HLAE.** Pick `HLAE.exe`.
3. **FFmpeg.** Pick `ffmpeg.exe`, or press **Use HLAE's FFmpeg** if it's offered. If Setup says HLAE can't find FFmpeg, press **Point HLAE at FFmpeg**.
4. **Where captures go.** Add a folder on a drive with room.
5. **Where finished clips go.**
6. **Your demos.** Pick a folder of demos. **Finish** scans it.

## Your first clip

1. **Find highlights.** On **Studio > Highlights**, press **+ Add Folder** or **+ Add Demo Files**. DoD Studio reads each demo and lists every life with kills as a highlight. For a demo you recorded, those are your own kills. For an HLTV demo, they are everyone's.
2. **Review them (optional).** Press **Review highlights** to watch them one after another in the game. Answer with **Y** for Yes, **M** for Maybe and **N** for No. The answers show as Keep, Maybe and Skip. For HLTV demos, set the **HLTV** box to **Everyone**, or pick the players you want.
3. **Tick the ones you want.** Highlights you answered Yes are ticked already. To tick others, click a demo and tick them in its list.
4. **Press Start Capture Batch.** The game opens behind your other windows, jumps from clip to clip, captures each one and closes at the end. You can keep using your PC.
5. **Get your videos.** With **Finish clips automatically** on (it is in a new install), your clips become videos when the batch ends. That needs FFmpeg and a folder for finished clips. Otherwise, go to **Studio > Render**, press **Scan for Takes**, then **Start Render Batch**.

DoD Studio doesn't save your work by itself: press **File > Save Session**. The file holds your demo list, your answers and notes, not the demos themselves.

## Make clips look right

Everything here is on **Studio > Configuration**.

- **Size and frame rate:** **Output Format** has the width, the height and the Capture FPS.
- **How much shows before and after the kills:** **Timing**.
- **Hide the scoreboard, command and voice menus and other extras:** pick the **Clean clips** profile on **Commands**.
- **What kind of video you get:** the codec on **Render Settings**. ProRes, the default, suits an editing program. H.264 makes smaller files that are easier to share.
- **Sprays and crosshairs:** **Players** gives each player their own.

To try a look on one highlight before you capture a batch, press **Watch in Game** on its card. Nothing is captured. **Test Capture**, beside it, captures one second with your real settings.

DoD Studio adds its own commands to the game, which all start with `ds_`. The wiki's [Commands](Commands-A-to-Z) page lists every one.

## The other pages

- **Demo Auditor** finds duplicate demos and renames demos. After version 0.2.1 it is switched off for now while it is being tested, so its tab is greyed out. Demos you renamed or converted with it stay as they are, and its Undo comes back with the page. To repair a damaged demo, or split one that holds more than one map, press **Repair** or **Split** on its row in **Studio > Highlights**.
- **Demo Analyzer** shows a match: scoreboard, flags, rounds, chat, and the kills on the map. You can also use it [in your browser](https://ccoventry.github.io/dod-studio/), without the kill map and with nothing to install.
- **HD Textures** makes sharper versions of the game's textures, models and icons.
- **Overviews** makes the picture the game shows as a map's overview.
- **Commands** says what each command that changes how a clip looks or sounds does, with a line to copy.
- **Blender** rebuilds a highlight as a 3D scene. Capture it with **Capture Mode** set to **AGR for Blender** first. It needs Blender and a few extra tools, which the page lists.

## When something goes wrong

- **Start Capture Batch is greyed out.** The line under the button says why, one thing at a time: no highlight ticked, no capture folder, `hl.exe` or HLAE not set, a command DoD Studio refuses, or too little room on the drive.
- **A clip looks wrong.** On **Studio > Render**, each take has a chip under its picture: **OK** or a warning count. Point at it to see what is wrong and whether capturing the clip again would help.
- **The game closed or froze during a batch.** Clips captured before that are kept. If it stays frozen, press **Cancel Batch**.
- **You want to see what happened.** **Help > View Logs** opens today's activity log.
- **You found a bug or have an idea.** **Help > Report a problem / Suggest something…** You see what it would send before you send it.
