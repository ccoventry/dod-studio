/**
 * Tests for the timeline audit script's checks, its guess at the footage tracks
 * and what it remembers (part of #2067), which need no VEGAS to run. Built and
 * run by vegas\tests\run.ps1 with the script, against VEGAS's own
 * ScriptPortal.Vegas.dll (the script's other code needs it to compile); exits
 * non-zero when a case fails. The cases with files write only under a fresh
 * folder in %TEMP%.
 */

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;

public static class TimelineAuditTest
{
    const double FRAME = 1.0 / 60;
    const EntryPoint.Kind CLIP = EntryPoint.Kind.Clip;
    const EntryPoint.Kind TITLE = EntryPoint.Kind.Generated;

    static int failures;

    static void Check(string name, object expected, object got)
    {
        if (Equals(expected, got)) { Console.WriteLine("ok    " + name); return; }
        failures++;
        Console.WriteLine("FAIL  " + name + ": expected " + expected + ", got " + got);
    }

    // ---- Building timelines ----------------------------------------------

    /// A movie with a ticked track 2, "Main", under an overlay track 1, a
    /// "Nameplates" track 3 and a sound track 4. The order of the first three
    /// is only so that "above" and "under" can be tested.
    static EntryPoint.Movie NewMovie()
    {
        EntryPoint.Movie movie = new EntryPoint.Movie();
        AddTrack(movie, "HUD", true);
        AddTrack(movie, "Main", true).Footage = true;
        AddTrack(movie, "Nameplates", true);
        AddTrack(movie, "Game sound", false);
        return movie;
    }

    static EntryPoint.TrackInfo AddTrack(EntryPoint.Movie movie, string name, bool video)
    {
        EntryPoint.TrackInfo track = new EntryPoint.TrackInfo();
        track.Number = movie.Tracks.Count + 1;
        track.Name = name;
        track.Video = video;
        movie.Tracks.Add(track);
        return track;
    }

    /// An event of a 10 s file; a title has no file.
    static EntryPoint.EventInfo Put(EntryPoint.TrackInfo track, EntryPoint.Kind kind, string file, double start, double length)
    {
        EntryPoint.EventInfo ev = new EntryPoint.EventInfo();
        ev.Track = track;
        ev.Kind = kind;
        ev.File = file;
        ev.Start = start;
        ev.Length = length;
        ev.MediaLength = 10;
        track.Events.Add(ev);
        return ev;
    }

    static EntryPoint.EventInfo Film(EntryPoint.Movie movie, string file, double start, double length)
    {
        return Put(movie.Tracks[1], CLIP, file, start, length);
    }

    static EntryPoint.EventInfo Sound(EntryPoint.Movie movie, string file, double start, double length)
    {
        return Put(movie.Tracks[3], EntryPoint.Kind.Sound, file, start, length);
    }

    /// The results of the checks with these ids, as "<seconds> <text>|...",
    /// one probably on purpose with a ? in front.
    static string Results(EntryPoint.Movie movie, params string[] checks)
    {
        List<string> texts = new List<string>();
        foreach (EntryPoint.Finding finding in Run(movie, checks)) texts.Add((finding.OnPurpose ? "?" : "") + finding.At.ToString("0.00", CultureInfo.InvariantCulture) + " " + finding.Text);
        return string.Join("|", texts.ToArray());
    }

    static List<EntryPoint.Finding> Run(EntryPoint.Movie movie, params string[] checks)
    {
        EntryPoint.Notes notes = new EntryPoint.Notes();
        notes.Ticked.AddRange(checks);
        return EntryPoint.RunChecks(movie, notes);
    }

    // ---- Gaps and slivers ------------------------------------------------

    static void GapCases()
    {
        EntryPoint.Movie movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 5, 5);
        Check("clips end to start leave no gap", "", Results(movie, "gaps", "slivers"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 5 + 3 * FRAME, 5);
        Check("a gap of three frames", "5.00 Nothing shows for 3 frames.", Results(movie, "gaps", "slivers"));
        EntryPoint.TrackInfo second = AddTrack(movie, "B-roll", true);
        second.Footage = true;
        Put(second, CLIP, "c.mov", 4, 2);
        Check("another footage track fills it", "", Results(movie, "gaps", "slivers"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 7, 5);
        Put(movie.Tracks[0], CLIP, "hud.mov", 0, 12);
        Put(movie.Tracks[2], EntryPoint.Kind.Still, "plate.png", 0, 12);
        Check("a HUD pass and a nameplate don't fill a gap", "5.00 Nothing shows for 2 seconds.", Results(movie, "gaps"));
        EntryPoint.EventInfo bars = Put(movie.Tracks[0], TITLE, null, 0, 12);
        Check("letterbox bars over the whole movie don't either", "5.00 Nothing shows for 2 seconds.", Results(movie, "gaps"));
        bars.Start = 4.5;
        bars.Length = 3;
        Check("a title card between two clips does, crossfades included", "", Results(movie, "gaps"));

        movie = NewMovie();
        Film(movie, "a.mov", 1, 4).FadeOut = 0.5;
        Film(movie, "b.mov", 6, 4);
        Film(movie, "c.mov", 11, 4);
        Check("black at the start and after a fade out come last, as on purpose",
            "10.00 Nothing shows for 1 second.|?0.00 Black for 1 second at the start.|?5.00 Black for 1 second after a fade out.", Results(movie, "gaps"));
        movie.Tracks[1].Events[1].Muted = true;
        Check("a muted clip is a gap, and named",
            "?0.00 Black for 1 second at the start.|?5.00 Black for 6 seconds after a fade out. A clip is there on 2: Main, but it's muted.", Results(movie, "gaps"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        Put(movie.Tracks[0], CLIP, "hud.mov", 0, 6);
        Check("black at the end, under an overlay that runs on", "5.00 Nothing shows for 1 second.", Results(movie, "gaps"));
        Plate(movie, "ann.png", 0, 9);
        Check("... but not under a nameplate that does", "5.00 Nothing shows for 1 second.", Results(movie, "gaps"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 6, 5);
        movie.Tracks[1].Plays = false;
        Check("a solo on another track is named as the reason", "?0.00 Black for 11 seconds at the start. A clip is there on 2: Main, but it's left out while another track is soloed.",
            Results(Soloed(movie), "gaps"));
    }

    /// `movie` with a soloed title at its end.
    static EntryPoint.Movie Soloed(EntryPoint.Movie movie)
    {
        EntryPoint.TrackInfo track = AddTrack(movie, "Solo", true);
        track.Soloed = true;
        Put(track, TITLE, null, 11, 2);
        return movie;
    }

    static void SliverCases()
    {
        EntryPoint.Movie movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 5 + 0.4 * FRAME, 5);
        Check("a gap under a frame is a sliver, not a gap", "", Results(movie, "gaps"));
        Check("... and is listed once", "5.00 Nothing shows for less than a frame.", Results(movie, "gaps", "slivers"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 5 + FRAME, 5);
        Check("a gap of a frame is the gap check's", "5.00 Nothing shows for 1 frame.", Results(movie, "gaps", "slivers"));
        Check("... and the sliver check's when that one is off", "5.00 Nothing shows for 1 frame.", Results(movie, "slivers"));
        EntryPoint.TrackInfo lower = AddTrack(movie, "Lower", true);
        lower.Footage = true;
        EntryPoint.EventInfo under = Put(lower, CLIP, "c.mov", 0, 10);
        Check("the track under it flashes up", "5.00 A gap of 1 frame: the track under it shows for a moment.", Results(movie, "gaps", "slivers"));
        movie.Tracks[0].Footage = true;
        Put(movie.Tracks[0], CLIP, "d.mov", 4, 2);
        Check("not where a track above hides it", "", Results(movie, "gaps", "slivers"));
        under.Start = 20;
        under.Length = 1.5 * FRAME;
        Check("a bit of clip under two frames", "20.00 A bit of clip, 1 frame long.", Results(movie, "slivers"));
        under.Length = 2 * FRAME;
        Check("two frames are no sliver", "", Results(movie, "slivers"));

        movie = NewMovie();
        EntryPoint.TrackInfo low = AddTrack(movie, "Lower", true);
        low.Footage = true;
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 5, 5);
        Put(low, CLIP, "c.mov", 2, FRAME);
        Put(low, CLIP, "c.mov", 3, 2 - FRAME / 4);
        Put(low, CLIP, "c.mov", 5 + FRAME / 4, 2);
        Check("a leftover frame and a gap under other clips aren't seen", "", Results(movie, "slivers"));
        Put(movie.Tracks[0], CLIP, "hud.mov", 1, FRAME);
        Check("a leftover frame over them is", "1.00 A bit of clip, 1 frame long.", Results(movie, "slivers"));

        movie = NewMovie();
        Film(movie, "a.mov", 0.4 * FRAME, 5).FadeOut = 1;
        Film(movie, "b.mov", 5 + 0.8 * FRAME, 5);
        Check("a sliver at the start or after a fade out is on purpose too",
            "?0.00 Black for less than a frame at the start.|?5.01 Black for less than a frame after a fade out.", Results(movie, "slivers"));
    }

    // ---- Nameplates ------------------------------------------------------

    static EntryPoint.EventInfo Plate(EntryPoint.Movie movie, string file, double start, double length)
    {
        return Put(movie.Tracks[2], EntryPoint.Kind.Still, file, start, length);
    }

    static void NameplateCases()
    {
        EntryPoint.Movie movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        EntryPoint.Notes notes = new EntryPoint.Notes();
        notes.Ticked.Add("nameplates");
        Check("a movie without nameplates has no results", 0, EntryPoint.RunChecks(movie, notes).Count);
        Check("... and says so once", 1, notes.Lines.Count);

        Film(movie, "b.mov", 5, 5);
        Put(movie.Tracks[1], TITLE, null, 10, 3);
        Put(movie.Tracks[1], EntryPoint.Kind.Still, "logo.png", 13, 3);
        Plate(movie, "ann.png", 0, 5);
        Check("a clip without one, but no title card or picture", "5.00 No nameplate over this clip.", Results(movie, "nameplates"));
        Film(movie, "b.mov", 16, 2);
        Film(movie, "b.mov", 18 + 3 * FRAME, 2);
        Check("a cut clip counts once", "5.00 No nameplate over this clip.|16.00 No nameplate over this clip (2 pieces).", Results(movie, "nameplates"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        EntryPoint.EventInfo plate = Plate(movie, "ann.png", 0, 5 - 4 * FRAME);
        Check("four frames short is fine", "", Results(movie, "nameplates"));
        plate.Length = 4;
        Check("a second short isn't", "4.00 No nameplate over 1 second of this clip.", Results(movie, "nameplates"));
        plate.Length = 7;
        Check("one that runs past its clip", "0.00 No clip under 2 seconds of this nameplate.", Results(movie, "nameplates"));
        plate.Length = 5;
        Plate(movie, "ann.png", 8, 1);
        Check("one with no clip", "8.00 This nameplate has no clip under it.", Results(movie, "nameplates"));
        movie.Tracks[2].Plays = false;
        Check("muted nameplates are none", "", Results(movie, "nameplates"));
        notes = new EntryPoint.Notes();
        notes.Ticked.Add("nameplates");
        EntryPoint.RunChecks(movie, notes);
        Check("... said as it is", "Nameplates weren't checked: they are left out while another track is soloed.", notes.Lines[0]);
        movie.Tracks[2].Muted = true;
        notes.Lines.Clear();
        EntryPoint.RunChecks(movie, notes);
        Check("... or this", "Nameplates weren't checked: they are muted.", notes.Lines[0]);

        movie = NewMovie();
        Film(movie, "a.mov", 0, 3 * FRAME);
        Film(movie, "a.mov", 3 * FRAME, 5);
        plate = Plate(movie, "ann.png", 3 * FRAME, 5);
        Check("four frames of slack over a clip cut in pieces", "", Results(movie, "nameplates"));
        plate.Start = 2;
        plate.Length = 3 + 3 * FRAME;
        Check("... and no more", "0.00 No nameplate over 2 seconds of this clip.", Results(movie, "nameplates"));
        Put(movie.Tracks[0], TITLE, null, 0, 8);
        Plate(movie, "ann.png", 6, 1);
        Check("a caption over the whole movie is nothing under a nameplate", "0.00 No nameplate over 2 seconds of this clip.|6.00 This nameplate has no clip under it.", Results(movie, "nameplates"));

        movie = NewMovie();
        Plate(movie, "ann.png", 0, 10);
        Film(movie, "a.mov", 0, 10);
        EntryPoint.EventInfo muted = Film(movie, "b.mov", 20, 15);
        Sound(movie, "b.mov", 20, 10).MediaStart = 1;
        muted.Muted = true;
        Check("a muted clip is only the muted check's", "", Results(movie, "nameplates", "loops", "sync"));
        muted.Muted = false;
        muted.Track = AddTrack(movie, "Old cut", true);
        muted.Track.Footage = muted.Track.Muted = true;
        muted.Track.Plays = false;
        movie.Tracks[1].Events.Remove(muted);
        muted.Track.Events.Add(muted);
        Check("so is one on a muted track", "", Results(movie, "nameplates", "loops", "sync"));

        // VEGAS keeps times to a ten-millionth of a second, so four frames can
        // come out a hair longer.
        foreach (double at in new double[] { 1.0, 1 + FRAME, 1 + 2 * FRAME })
        {
            movie = NewMovie();
            double start = Math.Round(at, 7), late = Math.Round(at + 4 * FRAME, 7);
            Film(movie, "a.mov", start, 5);
            Plate(movie, "ann.png", late, start + 5 - late);
            Check("exactly four frames late", "", Results(movie, "nameplates"));
            movie.Tracks[2].Events[0].Start = start;
            movie.Tracks[2].Events[0].Length = 5.0666668;
            Check("... or past its clip", "", Results(movie, "nameplates"));
        }

        movie = NewMovie();
        for (int i = 0; i < 3; i++)
        {
            Film(movie, "a.mov", 3 * i, 3).MediaStart = 3 * i;
            Plate(movie, "ann.png", 3 * i + 3 * FRAME, 3 - 3 * FRAME);
        }
        Check("each piece's own nameplate three frames late", "", Results(movie, "nameplates"));
        movie.Tracks[2].Events[1].Start = 4;
        movie.Tracks[2].Events[1].Length = 1;
        movie.Tracks[1].Events[2].Start = 5.5;
        movie.Tracks[1].Events[2].Length = 3.5;
        List<EntryPoint.Finding> bare = Run(movie, "nameplates");
        Check("each place without one, a crossfade counted once", "3.00 No nameplate over 1 second of this clip.|5.00 No nameplate over 1.1 seconds of this clip.", Results(movie, "nameplates"));
        string ignored = bare[0].Key;
        movie.Tracks[2].Events[1].Start = 3;
        movie.Tracks[2].Events[1].Length = 0.5;
        Check("another bare place in the same piece isn't the ignored one", false, Run(movie, "nameplates")[0].Key == ignored);
        movie.Tracks[2].Events.RemoveRange(0, 3);
        Plate(movie, "ann.png", 20, 1);
        ignored = Run(movie, "nameplates")[0].Key;
        Film(movie, "a.mov", 9, 1);
        Check("nor is the clip with a piece added", false, Run(movie, "nameplates")[0].Key == ignored);

        movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        EntryPoint.EventInfo most = Plate(movie, "ann.png", 0, 4);
        ignored = Run(movie, "nameplates")[0].Key;
        most.Start = 1;
        Check("nor is as long a place elsewhere in the clip", false, Run(movie, "nameplates")[0].Key == ignored);

        movie = NewMovie();
        Film(movie, "a.mov", 0, 4 * FRAME);
        Film(movie, "b.mov", 5, 5);
        EntryPoint.EventInfo half = Plate(movie, "ann.png", 0, FRAME);
        Plate(movie, "bob.png", 5, 5);
        Check("a short clip gets half of it for slack", "0.02 No nameplate over 3 frames of this clip.", Results(movie, "nameplates"));
        half.Length = 2 * FRAME;
        Check("... and no less", "", Results(movie, "nameplates"));
        EntryPoint.TrackInfo low = AddTrack(movie, "Lower", true);
        low.Footage = true;
        Put(low, CLIP, "b.mov", 10, 5);
        Check("the same file on another track is a clip of its own", "10.00 No nameplate over this clip.", Results(movie, "nameplates"));
    }

    const string CLIP_LIST = "{\"format\":\"dodstudio-clip-manifest\",\"version\":1,\"clips\":["
        + "{\"path\":\"D:\\\\Clips\\\\a.mov\",\"player\":{\"steam_id\":\"76561197972576011\",\"name\":\"Ann\"},\"nameplate\":\"D:\\\\Plates\\\\ann.png\"},"
        + "{\"path\":\"D:\\\\Clips\\\\b.mov\",\"player\":{\"steam_id\":\"76561197972576012\",\"name\":\"Bob\"},\"nameplate\":\"D:\\\\Plates\\\\bob.png\"},"
        + "{\"path\":\"D:\\\\Clips\\\\a2.mov\",\"player\":{\"steam_id\":\"76561197972576011\",\"name\":\"Annie\"},\"nameplate\":\"D:\\\\Plates\\\\annie.png\"},"
        + "{\"path\":\"D:\\\\Clips\\\\hud.mov\",\"player\":{\"steam_id\":\"76561197972576011\",\"name\":\"Ann\"},\"nameplate\":null,\"hud\":true},"
        + "{\"path\":\"D:\\\\Clips\\\\who.mov\",\"player\":null,\"nameplate\":null}]}";

    static EntryPoint.Movie ListedMovie()
    {
        EntryPoint.Movie movie = NewMovie();
        EntryPoint.ReadClipList(CLIP_LIST, movie.Lists);
        return movie;
    }

    static void PlayerCases()
    {
        EntryPoint.Movie movie = ListedMovie();
        Film(movie, "D:/Clips/a.mov", 0, 5);
        EntryPoint.EventInfo plate = Plate(movie, "D:/Plates/ann.png", 0, 5);
        Check("the player's own nameplate", "", Results(movie, "nameplates"));
        plate.File = "D:/Plates/bob.png";
        Check("another player's", "0.00 This clip is Ann's, but the nameplate over it is Bob's.", Results(movie, "nameplates"));
        plate.File = "E:/Moved/bob.png";
        Check("... moved since", "0.00 This clip is Ann's, but the nameplate over it is Bob's.", Results(movie, "nameplates"));
        plate.File = "D:/Plates/annie.png";
        Check("the same player's other nameplate", "", Results(movie, "nameplates"));
        plate.File = "D:/Plates/handmade.png";
        Check("one in no list may be theirs", "", Results(movie, "nameplates"));

        movie = ListedMovie();
        Film(movie, "D:/Clips/a.mov", 0, 5);
        Film(movie, "D:/Clips/b.mov", 4.5, 5);
        Plate(movie, "D:/Plates/ann.png", 0, 5);
        Plate(movie, "D:/Plates/bob.png", 4.5, 5);
        Check("both nameplates over a crossfade", "", Results(movie, "nameplates"));
        Film(movie, "D:/Clips/hud.mov", 10, 5);
        Check("a HUD pass on a ticked track needs none", "", Results(movie, "nameplates"));
        Film(movie, "D:/Clips/who.mov", 15, 5);
        Check("a clip of nobody's needs one", "15.00 No nameplate over this clip.", Results(movie, "nameplates"));
        Plate(movie, "D:/Plates/bob.png", 15, 5);
        Check("... and any will do", "", Results(movie, "nameplates"));
        EntryPoint.ReadClipList("{\"format\":\"something else\",\"clips\":[{\"path\":\"D:/Clips/who.mov\",\"hud\":true}]}", movie.Lists);
        Check("a list of another kind is left alone", false, movie.Lists.IsHud("D:/Clips/who.mov"));

        movie = ListedMovie();
        EntryPoint.TrackInfo low = AddTrack(movie, "Lower", true);
        low.Footage = true;
        Film(movie, "D:/Clips/a.mov", 0, 10);
        EntryPoint.EventInfo under = Put(low, CLIP, "D:/Clips/b.mov", 8, 8);
        Plate(movie, "D:/Plates/ann.png", 0, 10);
        plate = Plate(movie, "D:/Plates/bob.png", 10, 6);
        Check("nameplates follow the clip on top where two overlap", "", Results(movie, "nameplates"));
        plate.File = "D:/Plates/ann.png";
        Check("... and the lower one's is wrong where it is seen", "10.00 This clip is Bob's, but the nameplate over it is Ann's.", Results(movie, "nameplates"));
        plate.Length = 0;
        under.Length = 2;
        Check("a clip wholly under another needs none", "", Results(movie, "nameplates"));
        movie.Tracks[1].Events[0].Length = 9;
        Film(movie, "D:/Clips/a.mov", 9 + FRAME, 1);
        Check("... nor one that only flashes up", "", Results(movie, "nameplates"));

        movie = ListedMovie();
        Film(movie, "D:/Clips/a.mov", 0, 5);
        Film(movie, "D:/Clips/b.mov", 4, 5);
        Plate(movie, "D:/Plates/ann.png", 0, 4.5);
        Plate(movie, "D:/Plates/bob.png", 4.5, 4.5);
        Check("nameplates that meet in the middle of a crossfade", "", Results(movie, "nameplates"));
        foreach (string nobodys in new string[] { "D:/Clips/who.mov", "D:/Clips/unlisted.mov" })
        {
            movie.Tracks[1].Events[1].File = nobodys;
            Check("... with a clip of nobody known: " + nobodys, "", Results(movie, "nameplates"));
        }

        movie = ListedMovie();
        Film(movie, "D:/Clips/a.mov", 0, 5);
        Film(movie, "D:/Clips/b.mov", 5, 5);
        Plate(movie, "D:/Plates/ann.png", 0, 5 + 3 * FRAME);
        plate = Plate(movie, "D:/Plates/bob.png", 5 + 3 * FRAME, 5 - 3 * FRAME);
        Check("another's that runs on for three frames is fine", "", Results(movie, "nameplates"));
        EntryPoint.ReadClipList(CLIP_LIST.Replace("a2.mov", "c.mov").Replace("76561197972576011\",\"name\":\"Annie", "76561197972576013\",\"name\":\"Carl").Replace("annie.png", "carl.png"), movie.Lists);
        plate.File = "D:/Plates/carl.png";
        Check("... and the one named is the wrong one", "5.05 This clip is Bob's, but the nameplate over it is Carl's.", Results(movie, "nameplates"));
        plate.Length = 2;
        Plate(movie, "D:/Plates/ann.png", 7 + 3 * FRAME, 3 - 3 * FRAME);
        List<EntryPoint.Finding> wrong = Run(movie, "nameplates");
        Check("two wrong ones are two results", "5.05 This clip is Bob's, but the nameplate over it is Carl's.|7.05 This clip is Bob's, but the nameplate over it is Ann's.", Results(movie, "nameplates"));
        Check("... to ignore apart", false, wrong[0].Key == wrong[1].Key);

        movie = ListedMovie();
        Film(movie, "D:/Clips/a.mov", 0, 5);
        Film(movie, "D:/Clips/a.mov", 6, 5);
        Plate(movie, "D:/Plates/ann.png", 0, 5);
        EntryPoint.TrackInfo hud = AddTrack(movie, "Second pass", true);
        hud.Footage = true;
        hud.Number = 0;
        Put(hud, CLIP, "D:/Clips/hud.mov", 0, 11);
        Check("a HUD pass on a ticked track hides no clip and fills no gap",
            "5.00 Nothing shows for 1 second.|6.00 No nameplate over this clip.", Results(movie, "nameplates", "gaps"));

        EntryPoint.ListedClip one = new EntryPoint.ListedClip(), two = new EntryPoint.ListedClip();
        one.Player = two.Player = "Ann";
        one.SteamId = "76561197972576011";
        Check("with an id on one side only, the name decides", true, one.IsSamePlayer(two) && two.IsSamePlayer(one));

        movie = NewMovie();
        EntryPoint.ReadClipList(CLIP_LIST.Replace("\"steam_id\":\"76561197972576011\"", "\"steam_id\":\"BOT\"").Replace("\"steam_id\":\"76561197972576012\"", "\"steam_id\":\"BOT\""), movie.Lists);
        Film(movie, "D:/Clips/a.mov", 0, 5);
        Plate(movie, "D:/Plates/bob.png", 0, 5);
        Check("placeholder ids don't make two players one", 1, Run(movie, "nameplates").Count);
        movie = NewMovie();
        EntryPoint.ReadClipList(CLIP_LIST.Replace("Bob", "Ann"), movie.Lists);
        Film(movie, "D:/Clips/a.mov", 0, 5);
        Plate(movie, "D:/Plates/bob.png", 0, 5);
        Check("nor does one name", 1, Run(movie, "nameplates").Count);
    }

    // ---- Loops -----------------------------------------------------------

    static void LoopCases()
    {
        EntryPoint.Movie movie = NewMovie();
        EntryPoint.EventInfo clip = Film(movie, "a.mov", 100, 10 + 0.9 * FRAME);
        Check("under a frame past the end is rounding", "", Results(movie, "loops"));
        clip.Length = 10 + 0.2 * FRAME;
        clip.MediaStart = 0.6 * FRAME;
        Check("... off the frame grid too", "", Results(movie, "loops"));
        clip.MediaStart = 0;
        clip.Length = 10 + FRAME;
        Check("a frame past it shows the first picture again", "110.00 Runs 1 frame past its video's end, so it starts over here.", Results(movie, "loops"));
        clip.Length = 12;
        Check("two seconds past it", "110.00 Runs 2 seconds past its video's end, so it starts over here.", Results(movie, "loops"));
        clip.Rate = 0.5;
        Check("not at half speed", "", Results(movie, "loops"));
        clip.MediaStart = 5;
        Check("but it does from the middle on", "110.00 Runs 2 seconds past its video's end, so it starts over here.", Results(movie, "loops"));
        clip.Loops = false;
        Check("not with Loop off", "", Results(movie, "loops"));
        clip.Loops = true;
        clip.MediaLength = null;
        Check("nor when the length isn't known", "", Results(movie, "loops"));

        clip.MediaLength = 10;
        clip.MediaStart = -1;
        clip.Rate = 1;
        clip.Length = 5;
        Check("drawn out before its start", "100.00 Starts before its file does, so the file's end shows here.", Results(movie, "loops"));

        // As VEGAS keeps a start a tenth of a frame before the file's.
        clip.MediaStart = 10 - 0.1 * FRAME;
        Check("pulled back a little too far", "100.02 Starts on its video's last picture, then starts over: its start is a little too early.", Results(movie, "loops"));
        clip.Rate = 4;
        clip.MediaStart = 10 - 2.5 * FRAME;
        Check("... at speed 4 too", "100.02 Starts on its video's last picture, then starts over: its start is a little too early.", Results(movie, "loops"));
        clip.MediaStart = 10 - 6 * FRAME;
        Check("... but not from two frames before the end", "100.03 Runs 5 seconds past its video's end, so it starts over here.", Results(movie, "loops"));
        clip.Rate = 1;
        clip.MediaStart = 10;
        Check("split off where its file ends", "100.00 Starts at its video's end or after it, so VEGAS starts it over.", Results(movie, "loops"));
        clip.Velocity = delegate(double t) { return t < 1 ? -1 : 1; };
        Check("... but not one that rewinds from there first", "102.00 Runs 3 seconds past its video's end, so it starts over here.", Results(movie, "loops"));
        clip.Velocity = null;
        clip.Steps = null;

        clip.MediaStart = 0;
        clip.Length = 8;
        // From 100% to 200%: 12 s of the file in 8 s. 10 s of it are gone after
        // t + t * t / 16 = 10, so t is 6.97.
        clip.Velocity = delegate(double t) { return 1 + t / 8; };
        Check("sped up by a curve", "106.98 Runs 1 second past its video's end, so it starts over here.", Results(movie, "loops"));
        clip.Steps = null;
        clip.Velocity = delegate(double t) { return t < 4 ? 1 : -2; };
        clip.Length = 7;
        // 4 s forwards, then back at twice the speed: at the start again after 6 s.
        Check("played back past its start", "106.00 Runs backwards past its file's start, so the file's end shows from here.", Results(movie, "loops"));
        clip.Steps = null;
        clip.Velocity = delegate(double t) { return t < 4 ? 1 : 0; };
        clip.Length = 60;
        Check("frozen, it never gets there", "", Results(movie, "loops"));
        clip.Steps = null;
        clip.Rate = 0.5;
        clip.Velocity = delegate(double t) { return 2; };
        clip.Length = 9.5;
        Check("the rate and the curve multiply", "", Results(movie, "loops"));
        clip.Steps = null;
        clip.Length = 11;
        Check("... past the end too", 1, Run(movie, "loops").Count);
        clip.Steps = null;
        clip.MediaStart = -1;
        clip.Length = 5;
        Check("a curved clip that starts before its file", "100.00 Starts before its file does, so the file's end shows here.", Results(movie, "loops"));
    }

    // ---- Sync ------------------------------------------------------------

    static void SyncCases()
    {
        EntryPoint.Movie movie = NewMovie();
        EntryPoint.EventInfo clip = Film(movie, "a.mov", 0, 6);
        EntryPoint.EventInfo sound = Sound(movie, "a.mov", 0, 6);
        Check("in sync", "", Results(movie, "sync"));
        sound.Start = FRAME;
        Check("a frame off is let through", "", Results(movie, "sync"));
        sound.Start = 5 * FRAME;
        Check("five frames late", "0.08 The sound is 5 frames late.", Results(movie, "sync"));
        sound.MediaStart = 10 * FRAME;
        Check("five frames early", "0.08 The sound is 5 frames early.", Results(movie, "sync"));
        movie.Tracks[3].Plays = false;
        Check("a muted sound is none", "", Results(movie, "sync"));
        movie.Tracks[3].Plays = true;
        sound.File = "music.mp3";
        Check("music isn't the clip's sound", "", Results(movie, "sync"));

        sound.File = "a.mov";
        sound.Start = 0;
        sound.MediaStart = 0;
        clip.Rate = 0.5;
        Check("only the picture is slowed", "0.05 The sound drifts from the picture here, up to 3 seconds out.", Results(movie, "sync"));
        sound.Rate = 0.5;
        Check("both are", "", Results(movie, "sync"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 3).MediaStart = 1;
        EntryPoint.EventInfo late = Film(movie, "a.mov", 3, 3);
        late.MediaStart = 6;
        Sound(movie, "a.mov", 0, 4).MediaStart = 1;
        EntryPoint.EventInfo second = Sound(movie, "a.mov", 4, 2);
        second.MediaStart = 7;
        Check("sound that runs on under the next piece of the file", "", Results(movie, "sync"));
        second.MediaStart = 7.5;
        Check("... whose own sound is off", "4.00 The sound is 30 frames early.", Results(movie, "sync"));

        foreach (string group in new string[] { null, "together" })
        {
            string how = group == null ? "" : ", grouped";
            movie = NewMovie();
            Film(movie, "a.mov", 0, 3).Group = group;
            clip = Film(movie, "a.mov", 3, 3);
            clip.MediaStart = 3.5;
            clip.Group = group;
            Sound(movie, "a.mov", 0, 6).Group = group;
            Check("a piece cut out of the picture over sound left whole" + how, "3.00 The sound is 30 frames late.", Results(movie, "sync"));
            clip.MediaStart = 3;
            clip.Rate = 0.4;
            Sound(movie, "a.mov", 20, 3).Group = group;
            Check("the second piece slowed, its sound not" + how, "3.03 The sound drifts from the picture here, up to 1.8 seconds out.", Results(movie, "sync"));

            movie = NewMovie();
            Film(movie, "a.mov", 0, 3.2).Group = group;
            clip = Film(movie, "a.mov", 3, 3);
            clip.MediaStart = 3.5;
            clip.Group = group;
            Sound(movie, "a.mov", 0, 6).Group = group;
            Check("... crossfaded" + how, "3.20 The sound is 30 frames late.", Results(movie, "sync"));
            Sound(movie, "a.mov", 0, 6).Group = group;
            movie.Tracks[1].Events[0].Length = 3;
            Check("... with two sounds" + how, "3.00 The sound is 30 frames late.", Results(movie, "sync"));

            movie = NewMovie();
            for (int i = 0; i < 3; i++)
            {
                clip = Film(movie, "a.mov", 2 * i, 2);
                clip.MediaStart = 2 * i + (i == 1 ? 0.5 : 0);
                clip.Group = group;
            }
            Sound(movie, "a.mov", 0, 3).Group = group;
            sound = Sound(movie, "a.mov", 3, 3);
            sound.MediaStart = 3;
            sound.Group = group;
            Check("a slipped middle piece with the sound cut under it" + how, "2.00 The sound is 30 frames late.", Results(movie, "sync"));
        }

        movie = NewMovie();
        Film(movie, "a.mov", 0, 3.2);
        Film(movie, "a.mov", 3, 3).MediaStart = 3;
        Sound(movie, "a.mov", 0, 3.2);
        sound = Sound(movie, "a.mov", 3, 3);
        sound.MediaStart = 3 + 12 * FRAME;
        Check("off by as much all along is no drift", "3.20 The sound is 12 frames early.", Results(movie, "sync"));
        string ignored = Run(movie, "sync")[0].Key;
        sound.MediaStart = 5;
        Check("sound slipped further isn't the ignored one", false, Run(movie, "sync")[0].Key == ignored);

        movie = NewMovie();
        EntryPoint.TrackInfo glow = AddTrack(movie, "Glow", true);
        glow.Footage = true;
        Film(movie, "a.mov", 0, 5).MediaStart = 10;
        Film(movie, "a.mov", 5, 5).MediaStart = 50;
        Put(glow, CLIP, "a.mov", 5, 5).MediaStart = 50;
        Sound(movie, "a.mov", 0, 5.2).MediaStart = 10;
        Sound(movie, "a.mov", 5.2, 4.8).MediaStart = 50.2;
        foreach (EntryPoint.TrackInfo each in movie.Tracks) foreach (EntryPoint.EventInfo ev in each.Events) ev.MediaLength = 100;
        Check("a doubled picture under the end of the last clip's sound", "", Results(movie, "sync"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 6);
        Sound(movie, "a.mov", 0, 3);
        sound = Sound(movie, "a.mov", 3, 3);
        sound.MediaStart = 3.5;
        Check("one of two sounds off, the other over before it", "3.00 The sound is 30 frames early.", Results(movie, "sync"));
        movie.Tracks[1].Events[0].Length = 14;
        sound.Start = 10.5;
        sound.MediaStart = 0;
        Check("past the file's end nothing is known", "", Results(movie, "sync"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 6).Rate = 1.005;
        sound = Sound(movie, "a.mov", 0, 6);
        Check("a little slower, it starts out in sync", "3.52 The sound drifts from the picture here, up to 1 frame out.", Results(movie, "sync"));
        movie.Tracks[1].Events[0].Rate = 1.002;
        sound.MediaStart = -3 * FRAME;
        Check("... or not", "0.05 The sound is 3 frames late.", Results(movie, "sync"));
        movie.Tracks[1].Events[0].Rate = 1.01;
        Check("... and drifts on", "0.05 The sound drifts from the picture here, up to 6 frames out.", Results(movie, "sync"));

        movie = NewMovie();
        clip = Film(movie, "a.mov", 0, 6);
        clip.Velocity = delegate(double t) { return t < 4 ? 1 : 0.5; };
        sound = Sound(movie, "a.mov", 0, 6);
        Check("a clip slowed at its end drifts from there", "4.07 The sound drifts from the picture here, up to 59 frames out.", Results(movie, "sync"));
        clip.Steps = null;
        clip.Velocity = delegate(double t) { return t > 1 && t < 2 ? 0.5 : t > 4 && t < 5 ? 1.5 : 1; };
        Check("out in the middle and back", 1, Run(movie, "sync").Count);
        clip.Velocity = null;
        sound.Start = 2.5 * FRAME;
        Check("two and a half frames late", "0.04 The sound is 2 frames late.", Results(movie, "sync"));
        clip.Steps = null;
        clip.Velocity = delegate(double t) { return 1; };
        Check("... is too much with a curve as well", 1, Run(movie, "sync").Count);
        sound.Start = 1.8 * FRAME;
        Check("... which gets two frames", "", Results(movie, "sync"));
        clip.Velocity = null;
        clip.Rate = sound.Rate = 4;
        clip.Length = sound.Length = 2;
        sound.Start = FRAME;
        Check("a frame off is a frame at any speed", "", Results(movie, "sync"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 3).Group = "first";
        late = Film(movie, "a.mov", 3, 3);
        late.MediaStart = 5;
        Sound(movie, "a.mov", 0, 6).Group = "first";
        Check("sound grouped with another clip isn't this one's", "", Results(movie, "sync"));
        movie = NewMovie();
        Film(movie, "a.mov", 0, 3);
        Sound(movie, "a.mov", 20, 3).MediaStart = 1;
        Check("nor is the same file's sound elsewhere", "", Results(movie, "sync"));

        movie = NewMovie();
        clip = Film(movie, "a.mov", 0, 6);
        sound = Sound(movie, "a.mov", 0, 6);
        sound.MediaStart = 0.5;
        Sound(movie, "a.mov", 0, 6);
        Check("a second copy of the sound, in sync", "", Results(movie, "sync"));
        clip.Group = sound.Group = "together";
        Check("... but the one grouped with it isn't", "0.00 The sound is 30 frames early.", Results(movie, "sync"));

        movie = NewMovie();
        clip = Film(movie, "a.mov", 0, 4);
        clip.Velocity = delegate(double t) { return t < 2 ? 1 : 0.5; };
        Sound(movie, "a.mov", 0, 2);
        sound = Sound(movie, "a.mov", 2, 2);
        sound.MediaStart = 2;
        sound.Rate = 0.5;
        Check("sound cut up to follow a curve", "", Results(movie, "sync"));
        clip.Reversed = true;
        Check("a reversed picture over sound that isn't", 1, Run(movie, "sync").Count);

        movie = NewMovie();
        clip = Film(movie, "a.mov", 0, 4);
        sound = Sound(movie, "a.mov", 0, 4);
        clip.Reversed = sound.Reversed = true;
        clip.MediaLength = 8;
        clip.WholeLength = sound.WholeLength = 10;
        Check("both reversed, with more sound than picture in the file", "", Results(movie, "sync"));

        movie = NewMovie();
        clip = Film(movie, "a.mov", 0, 4);
        clip.PartStart = 3;
        sound = Sound(movie, "a.mov", 0, 4);
        sound.MediaStart = 3;
        Check("a subclip and the whole file's sound", "", Results(movie, "sync"));
        clip.PartStart = null;
        sound.MediaStart = 4;
        Check("a subclip VEGAS can't say the start of", "", Results(movie, "sync"));
    }

    // ---- Missing media, muted and soloed ---------------------------------

    static void OtherCases()
    {
        EntryPoint.Movie movie = NewMovie();
        Film(movie, "D:/Clips/a.mov", 0, 5).Missing = true;
        Sound(movie, "D:/Clips/a.mov", 0, 5).Missing = true;
        Film(movie, "D:/Clips/b.mov", 5, 5);
        Check("a missing file is listed once", "0.00 VEGAS can't find a.mov (2 events play it).", Results(movie, "missing"));

        movie = NewMovie();
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 5, 5);
        Sound(movie, "a.mov", 0, 5).Muted = true;
        movie.Tracks[1].Muted = true;
        Check("a muted track and a muted clip", "0.00 This clip is muted, so it won't be heard.|0.00 This track is muted: its 2 clips won't show.", Results(movie, "muted"));
        movie.Tracks[1].Muted = false;
        movie.Tracks[3].Events[0].Muted = false;
        movie.Tracks[3].Soloed = true;
        Check("solo on the only sound track leaves nothing out", "", Results(movie, "muted"));
        AddTrack(movie, "Muted music", false).Muted = true;
        Put(movie.Tracks[4], EntryPoint.Kind.Sound, "song.mp3", 0, 10);
        Check("nor when the others are muted anyway", "0.00 This track is muted: its clip won't be heard.", Results(movie, "muted"));
        movie.Tracks.RemoveAt(4);
        Put(AddTrack(movie, "Music", false), EntryPoint.Kind.Sound, "song.mp3", 0, 10);
        Check("with music it does", "0.00 This track is soloed: the other sound tracks won't be heard.", Results(movie, "muted"));
    }

    // ---- Which tracks hold footage ---------------------------------------

    static string Ticked(EntryPoint.Movie movie)
    {
        List<string> names = new List<string>();
        foreach (EntryPoint.TrackInfo track in movie.Tracks) if (track.Footage) names.Add(track.Label);
        return string.Join("|", names.ToArray());
    }

    static EntryPoint.ProjectFile Unsaved()
    {
        return new EntryPoint.ProjectFile("");
    }

    static void TrackCases()
    {
        EntryPoint.Movie movie = NewMovie();
        Put(movie.Tracks[0], CLIP, "x.mov", 0, 20);
        Film(movie, "a.mov", 0, 10);
        Film(movie, "b.mov", 10, 10);
        Put(movie.Tracks[2], CLIP, "plate.mov", 0, 10);
        EntryPoint.TickTracks(movie, Unsaved());
        Check("nameplates and a track called HUD aren't footage", "2: Main", Ticked(movie));
        movie.Tracks[0].Name = "";
        movie.Tracks[2].Events.Clear();
        EntryPoint.TickTracks(movie, Unsaved());
        Check("nor is one that lies on the clips", "2: Main", Ticked(movie));
        movie.Tracks[0].Events[0].Start = 15;
        EntryPoint.TickTracks(movie, Unsaved());
        Check("one that is over them now and then is", "Track 1|2: Main", Ticked(movie));
        movie.Tracks[1].Name = "Title";
        movie.Tracks[0].Name = "Text";
        EntryPoint.TickTracks(movie, Unsaved());
        Check("with none left, the one with most clips", "1: Text", Ticked(movie));
        movie.Tracks[1].Name = "Hudson";
        EntryPoint.TickTracks(movie, Unsaved());
        Check("a word that only starts like an overlay's isn't one", "2: Hudson", Ticked(movie));
        movie.Tracks[1].Name = "HUD_2";
        movie.Tracks[0].Name = "Ann";
        EntryPoint.TickTracks(movie, Unsaved());
        Check("one with a number after it is", "1: Ann", Ticked(movie));
        movie.Tracks[1].Name = "Clean (no HUD)";
        movie.Tracks[0].Name = "HUD pass";
        EntryPoint.TickTracks(movie, Unsaved());
        Check("nor is one without it", "2: Clean (no HUD)", Ticked(movie));

        movie.Tracks[0].Name = "Without HUD";
        movie.Tracks[1].Name = "Casino HUD";
        EntryPoint.TickTracks(movie, Unsaved());
        Check("\"without\" counts too, but not a word that ends in \"no\"", "1: Without HUD", Ticked(movie));

        movie.Tracks[1].Name = "Clean";
        EntryPoint.TickTracks(movie, Unsaved());
        Check("... beside another track", "1: Without HUD|2: Clean", Ticked(movie));

        movie = NewMovie();
        movie.Tracks[0].Name = "Movie";
        Put(movie.Tracks[0], CLIP, "new.mov", 0, 20);
        Film(movie, "old.mov", 0, 20);
        movie.Tracks[1].Muted = true;
        EntryPoint.TickTracks(movie, Unsaved());
        Check("a muted old cut under the clips isn't the footage", "1: Movie", Ticked(movie));
    }

    // ---- What is remembered ----------------------------------------------

    static EntryPoint.Session SessionOf(EntryPoint.Movie movie, string folder)
    {
        EntryPoint.Session session = new EntryPoint.Session();
        session.Movie = movie;
        session.Project = new EntryPoint.ProjectFile(movie.Path);
        session.Settings = new EntryPoint.Settings(Path.Combine(Path.Combine(folder, "settings"), "check.txt"));
        EntryPoint.TickTracks(movie, session.Project);
        return session;
    }

    static EntryPoint.Movie SavedMovie(string folder)
    {
        EntryPoint.Movie movie = NewMovie();
        movie.Path = Path.Combine(folder, "My movie.veg");
        Film(movie, "a.mov", 0, 5);
        Film(movie, "b.mov", 6, 5);
        Film(movie, "c.mov", 12, 5);
        return movie;
    }

    /// A HUD pass over the clips of the second track, a third with clips of
    /// its own, none of them named.
    static EntryPoint.Movie UnnamedMovie(string folder)
    {
        EntryPoint.Movie movie = new EntryPoint.Movie();
        movie.Path = Path.Combine(folder, "Unnamed.veg");
        for (int i = 0; i < 3; i++) AddTrack(movie, "", true);
        Put(movie.Tracks[0], CLIP, "hud.mov", 0, 5);
        Put(movie.Tracks[1], CLIP, "a.mov", 0, 5);
        Put(movie.Tracks[2], CLIP, "b.mov", 5, 5);
        return movie;
    }

    static void MemoryCases(string folder)
    {
        EntryPoint.Movie movie = SavedMovie(folder);
        EntryPoint.Session session = SessionOf(movie, folder);
        movie.Tracks[0].Footage = true;
        movie.Tracks[1].Footage = false;
        session.Settings.Tick(EntryPoint.CHECKS[1], false);
        session.RunTicked();
        Check("the file is beside the project", true, File.Exists(Path.Combine(folder, "My movie.audit.txt")));

        movie = SavedMovie(folder);
        AddTrack(movie, "New", true).Number = 0;
        movie.Tracks.Insert(0, movie.Tracks[4]);
        movie.Tracks.RemoveAt(5);
        Put(movie.Tracks[0], CLIP, "n.mov", 30, 5);
        session = SessionOf(movie, folder);
        Check("the ticks come back, and a new track is guessed", "0: New|1: HUD", Ticked(movie));
        Check("... which the window has nothing to say about", false, session.Prompt().Contains("new guess"));
        Check("so do the ticked checks", "True False", session.Settings.IsTicked(EntryPoint.CHECKS[0]) + " " + session.Settings.IsTicked(EntryPoint.CHECKS[1]));

        movie = UnnamedMovie(folder);
        session = SessionOf(movie, folder);
        Check("an unnamed movie's guess", "Track 2|Track 3", Ticked(movie));
        movie.Tracks[2].Footage = false;
        session.RunTicked();
        Check("a tick on an unnamed track comes back", "Track 2", Ticked(SessionOf(UnnamedMovie(folder), folder).Movie));
        movie = UnnamedMovie(folder);
        EntryPoint.TrackInfo title = AddTrack(movie, "", true);
        Put(title, TITLE, null, 0, 1);
        movie.Tracks.Remove(title);
        movie.Tracks.Insert(0, title);
        for (int i = 0; i < movie.Tracks.Count; i++) movie.Tracks[i].Number = i + 1;
        EntryPoint.Movie same = UnnamedMovie(folder);
        AddTrack(same, "", false);
        Check("an unnamed sound track changes nothing", false, SessionOf(same, folder).Prompt().Contains("new guess"));
        session = SessionOf(movie, folder);
        Check("an unnamed track added on top moves no tick", "Track 3|Track 4", Ticked(movie));
        session.RunTicked();
        Check("... and the window says they are guessed", "True True", session.Prompt().Contains("new guess") + " " + session.Summary().Contains("new guess"));
        session.Tick(movie.Tracks[2], false);
        Check("... until a tick is changed", false, session.Prompt().Contains("new guess"));

        File.Delete(Path.Combine(folder, "My movie.audit.txt"));
        movie = SavedMovie(folder);
        session = SessionOf(movie, folder);
        session.RunTicked();
        Check("two gaps", 2, session.Results.Count);
        session.Ignore(session.Results[0]);
        movie = SavedMovie(folder);
        foreach (EntryPoint.EventInfo ev in movie.Tracks[1].Events) ev.Start += 2;
        session = SessionOf(movie, folder);
        session.RunTicked();
        Check("an ignored gap stays ignored when the clips move", "13.00 1", session.Problems().ConvertAll<string>(delegate(EntryPoint.Finding f) { return f.At.ToString("0.00", CultureInfo.InvariantCulture); })[0] + " " + session.Ignored);
        Check("the line above the results", "1 problem, 1 probably on purpose.", session.Summary());
        session.IgnoreNone();
        Check("all shown again", "3 0", session.Results.Count + " " + session.Ignored);

        session.Settings.WentToProject = movie.Path;
        session.Settings.WentToTime = session.Results[0].At;
        session.Settings.WentToKey = session.Results[0].Key;
        session.Settings.Save();
        session = SessionOf(movie, folder);
        session.RunTicked();
        Check("the next run goes on from the result gone to", session.Results[1], session.Next());
        session.Settings.WentToKey = "fixed since";
        Check("or from its place, when it is fixed", session.Results[0], session.Next());
        session.Settings.WentToOnPurpose = true;
        session.Settings.WentToTime = 100;
        Check("and starts again after the last", session.Results[0], session.Next());
        session.Settings.WentToProject = "another.veg";
        session.Settings.WentToOnPurpose = false;
        session.Settings.WentToTime = session.Results[0].At;
        Check("another project's doesn't count", session.Results[0], session.Next());
    }

    /// An audit file another program holds is left as it is.
    static void HeldFileCases(string folder)
    {
        EntryPoint.Session held;
        string path = Path.Combine(folder, "My movie.audit.txt");
        File.WriteAllText(path, "ignore\tsomething\r\n");
        using (File.Open(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
        {
            held = SessionOf(SavedMovie(folder), folder);
            Check("a file that is held can't be read", true, held.Project.IsUnreadable);
        }
        held.RunTicked();
        held.Ignore(held.Results[0]);
        Check("... and isn't written over later", "ignore\tsomething\r\n", File.ReadAllText(path));
        Check("... which is said", true, held.Summary().Contains("couldn't be read"));
    }

    static void KeyCases(string folder)
    {
        EntryPoint.Movie movie = NewMovie();
        Plate(movie, "ann.png", 20, 1);
        EntryPoint.EventInfo first = Film(movie, "a.mov", 0, 3), second = Film(movie, "a.mov", 5, 3);
        Film(movie, "c.mov", 20, 1);
        first.PartStart = 1;
        second.PartStart = 4;
        List<EntryPoint.Finding> found = Run(movie, "nameplates");
        Check("two subclips of a file have keys of their own", "nameplates|none|a.mov@1000+3000 nameplates|none|a.mov@4000+3000", found[0].Key + " " + found[1].Key);
        second.PartStart = 1;
        string ignored = Run(movie, "nameplates")[0].Key;
        Plate(movie, "ann.png", 0, 3);
        Check("fixing an ignored result doesn't hide the next one like it", false, Run(movie, "nameplates")[0].Key == ignored);

        movie = NewMovie();
        first = Film(movie, "a.mov", 0, 3);
        second = Film(movie, "b.mov", 3, 3);
        first.Muted = true;
        ignored = Run(movie, "muted")[0].Key;
        first.Muted = false;
        second.Muted = true;
        Check("another muted clip isn't the ignored one", false, Run(movie, "muted")[0].Key == ignored);

        movie = NewMovie();
        Put(movie.Tracks[1], TITLE, null, 0, 2);
        first = Film(movie, "a.mov", 3, 3);
        ignored = Run(movie, "gaps")[0].Key;
        movie.Tracks[1].Events[0].Start += 5;
        first.Start += 5;
        movie.Tracks[1].Number = 7;
        Check("a gap beside a title keeps its key when both move", ignored, Run(movie, "gaps")[0].Key);
    }

    /// Half a millisecond, or half a frame, comes out a hair up or down with
    /// the place on the timeline.
    static void MovedKeyCases()
    {
        const double NTSC = 1001 / 60000.0;
        Dictionary<string, bool> keys = new Dictionary<string, bool>();
        for (int i = 0; i < 40; i++)
        {
            EntryPoint.Movie movie = NewMovie();
            movie.Frame = NTSC;
            double at = Math.Round(i * 7 * NTSC, 7);
            Film(movie, "a.mov", at, 5);
            Plate(movie, "ann.png", Math.Round(at + 30 * NTSC, 7), 5 - 30 * NTSC);
            Sound(movie, "a.mov", Math.Round(at + 1.5 * NTSC, 7), 4);
            foreach (EntryPoint.Finding finding in Run(movie, "nameplates", "sync")) keys[finding.Key] = true;
        }
        Check("a bare place and slipped sound keep their keys when moved", 2, keys.Count);
    }

    static void NextCases()
    {
        EntryPoint.Session session = SessionOf(NewMovie(), Path.GetTempPath() + "none");
        session.Movie.Tracks[1].Footage = true;
        EntryPoint.EventInfo clip = Film(session.Movie, "gone.mov", 0, 5);
        clip.Missing = true;
        clip.MediaLength = null;
        Plate(session.Movie, "ann.png", 5, 5);
        Film(session.Movie, "b.mov", 5, 5);
        session.Results = Run(session.Movie, "nameplates", "missing");
        session.Settings.WentToProject = "";
        session.Settings.WentToKey = session.Results[0].Key;
        Check("two results at one time are both gone to", session.Results[1], session.Next());
        session.Results.RemoveAt(0);
        Check("... with the first fixed too", session.Results[0], session.Next());
        List<EntryPoint.Finding> three = new List<EntryPoint.Finding>(new EntryPoint.Finding[] { At(3, "One."), At(3, "Two."), At(3, "Three."), At(9, "Purpose.") });
        for (int i = 0; i < 4; i++) three[i].Key = "abcd".Substring(i, 1);
        three[3].OnPurpose = true;
        session.Results = three;
        session.Settings.WentToKey = "d";
        session.Settings.WentToOnPurpose = true;
        Check("after the last comes the first", three[0], session.Next());
        session.Settings.WentToKey = "b";
        session.Settings.WentToTime = 3;
        session.Settings.WentToOnPurpose = false;
        three.RemoveAt(1);
        Check("the second of three at one time, fixed", three[1], session.Next());
        three.RemoveAt(1);
        Check("... and the last problem, fixed", three[1], session.Next());
        session.Settings.WentToKey = "c#1 of 2";
        three.Insert(1, At(3, "Three again."));
        three[1].Key = "c";
        Check("one of two alike at one time, fixed", three[1], session.Next());
        three.RemoveAt(1);
        three[1].At = 1;
        session.Settings.WentToTime = 5;
        Check("... with what is on purpose earlier in the movie", three[1], session.Next());
        Check("Go to without a result does nothing", false, session.Choose(EntryPoint.Act.GoTo, null));
        Check("... and leaves the window's answer alone", EntryPoint.Act.Close, session.Act);
    }

    static void SmallCases()
    {
        EntryPoint.Movie movie = NewMovie();
        Film(movie, "a.mov", 0, 2);
        Film(movie, "a.mov", 3, 2);
        Film(movie, "a.mov", 6, 2);
        Film(movie, "a.mov", 9, 2);
        List<EntryPoint.Finding> gaps = Run(movie, "gaps");
        Check("gaps between the same pieces are told apart", 3, new Dictionary<string, bool> { { gaps[0].Key, true }, { gaps[1].Key, true }, { gaps[2].Key, true } }.Count);
        string ignored = gaps[0].Key;
        movie.Tracks[1].Events.RemoveAt(3);
        Check("... by how many there are too", false, Run(movie, "gaps").Exists(delegate(EntryPoint.Finding gap) { return gap.Key == ignored; }));
        Check("an end box with nothing to undo", "3 problems got none: there are too many markers of yours in that place.", EntryPoint.MarkText(0, 0, 3, 0));
        Check("... and with something", true, EntryPoint.MarkText(0, 0, 0, 2).EndsWith("Ctrl+Z undoes this."));
        Dictionary<long, bool> taken = new Dictionary<long, bool>();
        taken[300] = taken[301] = true;
        List<EntryPoint.Finding> problems = new List<EntryPoint.Finding>(new EntryPoint.Finding[] { At(5, "One."), At(5, "Two."), At(9, "Three.") });
        int left;
        List<string> marks = new List<string>();
        foreach (KeyValuePair<long, string> mark in EntryPoint.MarksFor(problems, taken, FRAME, out left)) marks.Add(mark.Key + " " + mark.Value);
        Check("markers: one a frame, beside the user's own", "302 One. Two.|540 Three.", string.Join("|", marks.ToArray()));
        for (int i = 530; i < 560; i++) taken[i] = true;
        EntryPoint.MarksFor(problems, taken, FRAME, out left);
        Check("a problem with no free frame near is counted", 1, left);
    }

    static EntryPoint.Finding At(double seconds, string text)
    {
        EntryPoint.Finding finding = new EntryPoint.Finding();
        finding.At = seconds;
        finding.Text = text;
        return finding;
    }

    public static int Main()
    {
        GapCases();
        SliverCases();
        NameplateCases();
        PlayerCases();
        LoopCases();
        SyncCases();
        OtherCases();
        TrackCases();
        SmallCases();
        string folder = Path.Combine(Path.GetTempPath(), "dodstudio-timeline-audit-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        try
        {
            MemoryCases(folder);
            HeldFileCases(folder);
            KeyCases(folder);
            MovedKeyCases();
            NextCases();
        }
        finally { Directory.Delete(folder, true); }
        Console.WriteLine(failures == 0 ? "All passed." : failures + " failed.");
        return failures == 0 ? 0 : 1;
    }
}
