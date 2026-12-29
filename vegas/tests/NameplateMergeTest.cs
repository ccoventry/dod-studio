/**
 * Tests for the nameplate script's rules that need no VEGAS to run: the
 * joining rule (EntryPoint.GroupPieces), whose nameplate is whose, and how a
 * nameplate comes in and goes out. Build and run (from the repo root):
 *
 *   powershell -ExecutionPolicy Bypass -File vegas\tests\run.ps1
 *
 * It compiles this file together with the script against VEGAS's own
 * ScriptPortal.Vegas.dll (the script's other code needs it to compile) and
 * exits non-zero when a case fails.
 */

using System;
using System.Collections.Generic;

public static class NameplateMergeTest
{
    static int failures;

    static EntryPoint.Piece P(int track, string key, double start, double end)
    {
        return PP(track, key, null, start, end);
    }

    // A piece with a nameplate picture (its player's).
    static EntryPoint.Piece PP(int track, string key, string plate, double start, double end)
    {
        EntryPoint.Piece p = new EntryPoint.Piece();
        p.Track = track; p.Key = key; p.Plate = plate; p.Start = start; p.End = end;
        return p;
    }

    static string Show(List<List<int>> groups)
    {
        List<string> parts = new List<string>();
        foreach (List<int> g in groups) parts.Add("[" + string.Join(",", g.ConvertAll<string>(delegate(int i) { return i.ToString(); }).ToArray()) + "]");
        return string.Join(" ", parts.ToArray());
    }

    static void Check(string name, string expected, params EntryPoint.Piece[] pieces)
    {
        CheckWith(name, true, expected, pieces);
    }

    static void CheckWith(string name, bool samePlayer, string expected, params EntryPoint.Piece[] pieces)
    {
        string got = Show(EntryPoint.GroupPieces(new List<EntryPoint.Piece>(pieces), 67, samePlayer)); // 4 frames at 60 fps
        if (got == expected) { Console.WriteLine("ok    " + name); return; }
        failures++;
        Console.WriteLine("FAIL  " + name + ": expected " + expected + ", got " + got);
    }

    // All pieces in one group; counts its same-player joins.
    static void CheckCount(string name, int expected, params EntryPoint.Piece[] pieces)
    {
        List<EntryPoint.Piece> list = new List<EntryPoint.Piece>(pieces);
        List<int> group = new List<int>();
        for (int i = 0; i < list.Count; i++) group.Add(i);
        int got = EntryPoint.SamePlayerJoins(list, group);
        if (got == expected) { Console.WriteLine("ok    " + name); return; }
        failures++;
        Console.WriteLine("FAIL  " + name + ": expected " + expected + ", got " + got);
    }

    static EntryPoint.PlateEntry PE(string picture, string identity)
    {
        EntryPoint.PlateEntry e = new EntryPoint.PlateEntry();
        e.Picture = picture; e.Identity = identity;
        return e;
    }

    static void InAndOutStyles()
    {
        CheckBool("each style is known by its name", true, EntryPoint.StyleNamed("Fade") == EntryPoint.PlateStyle.Fade && EntryPoint.StyleNamed("Cut") == EntryPoint.PlateStyle.Cut && EntryPoint.StyleNamed("Slide") == EntryPoint.PlateStyle.Slide);
        CheckBool("a style's case and outer spaces don't matter", true, EntryPoint.StyleNamed(" slide ") == EntryPoint.PlateStyle.Slide);
        CheckBool("a style that isn't one is nothing", true, EntryPoint.StyleNamed("Slied") == null && EntryPoint.StyleNamed("") == null && EntryPoint.StyleNamed("0") == null);

        CheckBool("known styles and corners are no problem", true, EntryPoint.SettingsProblem("Fade", "cut", "topright") == null && EntryPoint.SettingsProblem("Slide", "Fade", "BottomLeft") == null && EntryPoint.SettingsProblem("Cut", "Cut", "BottomRight") == null && EntryPoint.SettingsProblem("Cut", "Cut", "TopLeft") == null);
        string badOut = EntryPoint.SettingsProblem("Fade", "Wipe", "TopLeft");
        CheckBool("only the wrong setting is named", true, badOut.Contains("OUT_STYLE is \"Wipe\"") && !badOut.Contains("IN_STYLE") && !badOut.Contains("CORNER"));
        CheckBool("what a style can be is said", true, badOut.Contains("Fade, Cut, Slide"));
        string badAll = EntryPoint.SettingsProblem("", "Wipe", "BottomRigth");
        CheckBool("every wrong setting is named", true, badAll.Contains("IN_STYLE is \"\"") && badAll.Contains("OUT_STYLE is \"Wipe\"") && badAll.Contains("CORNER is \"BottomRigth\""));

        CheckBool("a fade takes its time", true, EntryPoint.SecondsFor(EntryPoint.PlateStyle.Fade, EntryPoint.PlateStyle.Fade, 0.25, 4) == 0.25);
        CheckBool("a cut never fades or slides", true, EntryPoint.SecondsFor(EntryPoint.PlateStyle.Fade, EntryPoint.PlateStyle.Cut, 0.25, 4) == 0 && EntryPoint.SecondsFor(EntryPoint.PlateStyle.Slide, EntryPoint.PlateStyle.Cut, 0.25, 4) == 0);
        CheckBool("a slide doesn't fade as well", true, EntryPoint.SecondsFor(EntryPoint.PlateStyle.Fade, EntryPoint.PlateStyle.Slide, 0.25, 4) == 0);
        CheckBool("a short clip gives it a third at most", true, Math.Abs(EntryPoint.SecondsFor(EntryPoint.PlateStyle.Slide, EntryPoint.PlateStyle.Slide, 0.25, 0.3) - 0.1) < 1e-9);
        CheckBool("no time or less is a cut", true, EntryPoint.SecondsFor(EntryPoint.PlateStyle.Slide, EntryPoint.PlateStyle.Slide, 0, 4) == 0 && EntryPoint.SecondsFor(EntryPoint.PlateStyle.Slide, EntryPoint.PlateStyle.Slide, -1, 4) == 0);
    }

    // Where a 400x100 picture is in a frame `width` by `height` square pixels
    // large: its left, right, top and bottom.
    static string Where(EntryPoint.PanBox box, double width, double height)
    {
        double across = width / box.Width, down = height / box.Height;
        List<string> parts = new List<string>();
        foreach (double at in new double[] { -box.Left * across, (400 - box.Left) * across, -box.Upper * down, (100 - box.Upper) * down })
        {
            parts.Add(Math.Round(at, 2).ToString(System.Globalization.CultureInfo.InvariantCulture));
        }
        return string.Join(" ", parts.ToArray());
    }

    // The nameplate's resting place, and off the frame. `columns` is the
    // frame's width in its own pixels, `width` in square ones.
    static void CheckPlaces(string corner, int columns, double width, double height, string rests, string away)
    {
        EntryPoint.PanBox rest = EntryPoint.RestingBox(width, height, 400, 100, corner);
        CheckText(corner + " at " + columns + "x" + height + ": rests", rests, Where(rest, width, height));
        CheckText(corner + " at " + columns + "x" + height + ": off the frame", away, Where(EntryPoint.AwayBox(rest, columns, 400, corner), width, height));
    }

    static void SlidePath()
    {
        CheckPlaces("BottomLeft", 1920, 1920, 1080, "43.2 907.2 820.8 1036.8", "-865 -1 820.8 1036.8");
        CheckPlaces("TopLeft", 1920, 1920, 1080, "43.2 907.2 43.2 259.2", "-865 -1 43.2 259.2");
        CheckPlaces("BottomRight", 1920, 1920, 1080, "1012.8 1876.8 820.8 1036.8", "1921 2785 820.8 1036.8");
        CheckPlaces("TopRight", 1920, 1920, 1080, "1012.8 1876.8 43.2 259.2", "1921 2785 43.2 259.2");
        // A tall frame, and one whose pixels are a third wider than high.
        CheckPlaces("BottomLeft", 1080, 1080, 1920, "76.8 1612.8 1459.2 1843.2", "-1537 -1 1459.2 1843.2");
        CheckPlaces("TopRight", 1440, 1920, 1080, "1012.8 1876.8 43.2 259.2", "1921.33 2785.33 43.2 259.2");

        EntryPoint.PanBox stay = new EntryPoint.PanBox(), off = new EntryPoint.PanBox();
        CheckSteps("no slide holds one place", "0 rest", EntryPoint.PanSteps(stay, off, 4, 0, 0), stay);
        CheckSteps("a slide in only", "0 away, 0.25 rest", EntryPoint.PanSteps(stay, off, 4, 0.25, 0), stay);
        CheckSteps("a slide out only", "0 rest, 3.75 rest, 4 away", EntryPoint.PanSteps(stay, off, 4, 0, 0.25), stay);
        CheckSteps("a slide in and a longer one out", "0 away, 0.25 rest, 3.5 rest, 4 away", EntryPoint.PanSteps(stay, off, 4, 0.25, 0.5), stay);
    }

    static void CheckSteps(string name, string expected, List<EntryPoint.PanStep> steps, EntryPoint.PanBox rest)
    {
        List<string> parts = new List<string>();
        foreach (EntryPoint.PanStep step in steps) parts.Add(step.Seconds.ToString(System.Globalization.CultureInfo.InvariantCulture) + (step.Box == rest ? " rest" : " away"));
        CheckText(name, expected, string.Join(", ", parts.ToArray()));
    }

    static void CheckBool(string name, bool expected, bool got)
    {
        if (got == expected) { Console.WriteLine("ok    " + name); return; }
        failures++;
        Console.WriteLine("FAIL  " + name + ": expected " + expected + ", got " + got);
    }

    static string Who(EntryPoint.Manifests m, string mediaPath)
    {
        EntryPoint.ClipEntry e = EntryPoint.Find(m, mediaPath);
        return e == null ? "none" : e.Player + ":" + (string.IsNullOrEmpty(e.Nameplate) ? "no plate" : e.Nameplate);
    }

    static void CheckText(string name, string expected, string got)
    {
        if (got == expected) { Console.WriteLine("ok    " + name); return; }
        failures++;
        Console.WriteLine("FAIL  " + name + ": expected " + expected + ", got " + got);
    }

    /// A clip list as the relink script leaves it after a rename pass that
    /// reused names (#1526): x and y keep their paths, their nameplates set
    /// aside; w and v in another folder have the same file names.
    static void ClipListLookup()
    {
        string file = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "dodstudio-nameplate-test-" + Guid.NewGuid().ToString("N") + ".dodstudio.json");
        System.IO.File.WriteAllText(file, @"{ ""format"": ""dodstudio-clip-manifest"", ""version"": 1, ""clips"": [
  { ""path"": ""H:\\m\\R02.mov"", ""player"": { ""name"": ""x"" }, ""nameplate_unsure"": ""P:\\x.png"" },
  { ""path"": ""H:\\m\\R03.mov"", ""player"": { ""name"": ""y"" }, ""nameplate_unsure"": ""P:\\y.png"" },
  { ""path"": ""H:\\n\\R03.mov"", ""player"": { ""name"": ""w"" }, ""nameplate"": ""P:\\w.png"" },
  { ""path"": ""H:\\n\\R04.mov"", ""player"": { ""name"": ""v"" }, ""nameplate"": ""P:\\v.png"" },
  { ""path"": ""H:\\o\\R09.mov"", ""player"": { ""name"": ""u"" }, ""nameplate"": ""P:\\u.png"" } ] }");
        try
        {
            EntryPoint.Manifests m = new EntryPoint.Manifests();
            EntryPoint.ReadManifest(file, m);
            CheckText("the project's clip at the reused R03 finds y's entry, with no nameplate, never w's", "y:no plate", Who(m, @"H:\m\R03.mov"));
            CheckText("after the settle, y's clip at R04 in a folder the list knows gets none, never v's", "none", Who(m, @"H:\m\R04.mov"));
            CheckText("x's clip at R02 finds x's entry, with no nameplate", "x:no plate", Who(m, @"H:\m\R02.mov"));
            CheckText("w and v keep their own", "w:" + @"P:\w.png" + "|v:" + @"P:\v.png", Who(m, @"H:\n\R03.mov") + "|" + Who(m, @"H:\n\R04.mov"));
            CheckText("a folder moved since the list was saved is still found by file name", "u:" + @"P:\u.png", Who(m, @"G:\moved\R09.mov"));
        }
        finally
        {
            System.IO.File.Delete(file);
        }
    }

    public static int Main()
    {
        Check("one clip stays one", "[0]", P(1, "a", 0, 3000));
        Check("three touching pieces of one clip join", "[0,1,2]",
            P(1, "a", 0, 1000), P(1, "a", 1000, 4000), P(1, "a", 4000, 4500));
        // Speed changes change length and offset only: the key is the media.
        Check("a slowed piece (longer) still joins", "[0,1]", P(1, "a", 0, 1000), P(1, "a", 1000, 9000));
        Check("a gap of a few frames joins", "[0,1]", P(1, "a", 0, 1000), P(1, "a", 1050, 2000));
        Check("a gap past the tolerance splits", "[0] [1]", P(1, "a", 0, 1000), P(1, "a", 1100, 2000));
        Check("a crossfade overlap joins", "[0,1]", P(1, "a", 0, 1000), P(1, "a", 900, 2000));
        Check("another clip in between splits the run", "[0] [1] [2]",
            P(1, "a", 0, 1000), P(1, "b", 1000, 2000), P(1, "a", 2000, 3000));
        Check("back-to-back different clips stay apart", "[0] [1]", P(1, "a", 0, 1000), P(1, "b", 1000, 2000));
        Check("same clip on two tracks is two runs", "[0] [1]", P(1, "a", 0, 1000), P(2, "a", 1000, 2000));
        Check("events out of order are sorted by start", "[1,0]", P(1, "a", 1000, 2000), P(1, "a", 0, 1000));
        Check("a piece inside the earlier one's end joins", "[0,1,2]",
            P(1, "a", 0, 5000), P(1, "a", 1000, 2000), P(1, "a", 5000, 6000));
        Check("nothing", "");

        // Same player (same nameplate picture), different media files (#1440).
        Check("two clips of one player back to back join", "[0,1]",
            PP(1, "a", "x", 0, 1000), PP(1, "b", "x", 1000, 2000));
        Check("same player with a gap don't join", "[0] [1]",
            PP(1, "a", "x", 0, 1000), PP(1, "b", "x", 1100, 2000));
        Check("same player with another player between don't join", "[0] [1] [2]",
            PP(1, "a", "x", 0, 1000), PP(1, "b", "y", 1000, 2000), PP(1, "c", "x", 2000, 3000));
        Check("a split clip then another clip of the same player is one run", "[0,1,2]",
            PP(1, "a", "x", 0, 1000), PP(1, "a", "x", 1000, 3000), PP(1, "b", "x", 3000, 4000));
        Check("a clip with no nameplate never joins by player", "[0] [1]",
            PP(1, "a", null, 0, 1000), PP(1, "b", null, 1000, 2000));
        Check("a clip with no nameplate between breaks the run", "[0] [1] [2]",
            PP(1, "a", "x", 0, 1000), PP(1, "b", null, 1000, 2000), PP(1, "c", "x", 2000, 3000));
        Check("same player on two tracks stays two runs", "[0] [1]",
            PP(1, "a", "x", 0, 1000), PP(2, "b", "x", 1000, 2000));
        Check("same player crossfading joins", "[0,1]",
            PP(1, "a", "x", 0, 1000), PP(1, "b", "x", 900, 2000));
        CheckWith("same player joining off keeps one nameplate per clip", false, "[0] [1]",
            PP(1, "a", "x", 0, 1000), PP(1, "b", "x", 1000, 2000));
        CheckWith("same player joining off still joins pieces of one clip", false, "[0,1]",
            PP(1, "a", "x", 0, 1000), PP(1, "a", "x", 1000, 2000));

        CheckCount("a, a, b: one same-player join", 1, P(1, "a", 0, 1000), P(1, "a", 1000, 2000), P(1, "b", 2000, 3000));
        CheckCount("pieces of one clip: no same-player join", 0, P(1, "a", 0, 1000), P(1, "a", 1000, 2000));
        CheckCount("a, b, c: two same-player joins", 2, P(1, "a", 0, 1000), P(1, "b", 1000, 2000), P(1, "c", 2000, 3000));
        CheckCount("a single piece: none", 0, P(1, "a", 0, 1000));

        CheckBool("a nameplate over a joined run covers its middle clip", true, EntryPoint.Covers(0, 3000, 1000, 2000));
        CheckBool("an exact span is covered", true, EntryPoint.Covers(1000, 2000, 1000, 2000));
        CheckBool("a longer run is not covered by a shorter nameplate", false, EntryPoint.Covers(1000, 2000, 1000, 3000));
        CheckBool("a run starting before the nameplate is not covered", false, EntryPoint.Covers(1000, 3000, 500, 2000));

        // #1647: an event over the span covers it unless it is another listed player's nameplate.
        string A = EntryPoint.IdentityOf("1", "A"), C = EntryPoint.IdentityOf("2", "C");
        string M = EntryPoint.IdentityOf("3", "m"), D = EntryPoint.IdentityOf("4", "d");
        string P1 = EntryPoint.IdentityOf("5", "P1"), P2 = EntryPoint.IdentityOf("6", "P2");
        List<EntryPoint.PlateEntry> given = new List<EntryPoint.PlateEntry>();
        given.Add(PE("G:/p/a.png", A));
        given.Add(PE("G:/p/c.png", C));
        given.Add(PE("G:/p/a.png", A));
        given.Add(PE(null, "x"));
        given.Add(PE("G:/p/a_old.png", A));
        given.Add(PE("G:/m00cat/nameplate.png", M));
        given.Add(PE("G:/dyelife/nameplate.png", D));
        given.Add(PE("G:/x/shared.png", P1));
        given.Add(PE("G:/y/shared.png", P2));
        EntryPoint.PlateSet known = EntryPoint.PlatesOf(given);
        CheckBool("PlatesOf lists each picture of a player once and skips no picture", true, known.Entries.Count == 7);
        CheckBool("one picture listed for two players gives two entries", true, EntryPoint.PlatesOf(new List<EntryPoint.PlateEntry>(new EntryPoint.PlateEntry[] { PE("G:/p/t.png", A), PE("G:/p/t.png", C) })).Entries.Count == 2);
        CheckBool("an empty list gives no entries", true, EntryPoint.PlatesOf(new List<EntryPoint.PlateEntry>()).Entries.Count == 0);
        CheckBool("IdentityOf prefers the SteamID", true, EntryPoint.IdentityOf("STEAM_0:1:2", "x") != EntryPoint.IdentityOf("", "x"));
        CheckBool("IdentityOf falls back to the name, then to nobody", true, EntryPoint.IdentityOf(null, "x") == "name:x" && EntryPoint.IdentityOf("", "") == "");
        CheckBool("the run's own picture is not another player's", false, EntryPoint.IsOtherPlayersPicture("G:/p/a.png", "G:/p/a.png", A, known));
        CheckBool("the same picture in another spelling is not another player's", false, EntryPoint.IsOtherPlayersPicture("g:" + (char)92 + "P" + (char)92 + "A.PNG", "G:/p/a.png", A, known));
        CheckBool("another listed player's picture is", true, EntryPoint.IsOtherPlayersPicture("G:/p/c.png", "G:/p/a.png", A, known));
        CheckBool("another player's picture at a moved path (same file name) is", true, EntryPoint.IsOtherPlayersPicture("H:/moved/c.png", "G:/p/a.png", A, known));
        CheckBool("the run's own picture at a moved path is not", false, EntryPoint.IsOtherPlayersPicture("H:/moved/a.png", "G:/p/a.png", A, known));
        CheckBool("a picture in no clip list is not", false, EntryPoint.IsOtherPlayersPicture("G:/p/mine.png", "G:/p/a.png", A, known));
        CheckBool("generated media (no file) is not", false, EntryPoint.IsOtherPlayersPicture(null, "G:/p/a.png", A, known));
        CheckBool("no file name is not", false, EntryPoint.IsOtherPlayersPicture("", "G:/p/a.png", A, known));
        CheckBool("another listed player's picture with the same file name in another folder is", true, EntryPoint.IsOtherPlayersPicture("G:/m00cat/nameplate.png", "G:/dyelife/nameplate.png", D, known));
        CheckBool("a moved picture whose name two listed players share is not (ours or unknown)", false, EntryPoint.IsOtherPlayersPicture("H:/moved/shared.png", "G:/x/shared.png", P1, known));
        CheckBool("one player's older picture, still listed, is not another player's", false, EntryPoint.IsOtherPlayersPicture("G:/p/a_old.png", "G:/p/a_new.png", A, known));
        CheckBool("a listed picture is another's when the run has no player identity", true, EntryPoint.IsOtherPlayersPicture("G:/p/c.png", "G:/p/a.png", "", known));
        CheckBool("two players sharing one picture: not another's for either", false, EntryPoint.IsOtherPlayersPicture("G:/x/shared.png", "G:/p/a.png", P1, known));

        // Identity is the SteamID (#1647 review): names can repeat or differ.
        List<EntryPoint.PlateEntry> two = new List<EntryPoint.PlateEntry>();
        string s1 = EntryPoint.IdentityOf("STEAM_0:0:1", "Player"), s2 = EntryPoint.IdentityOf("STEAM_0:0:2", "Player");
        two.Add(PE("G:/p/one.png", s1)); two.Add(PE("G:/p/two.png", s2));
        EntryPoint.PlateSet twoKnown = EntryPoint.PlatesOf(two);
        CheckBool("two players with one name and different SteamIDs are two players", true, EntryPoint.IsOtherPlayersPicture("G:/p/one.png", "G:/p/two.png", s2, twoKnown));
        string sa = EntryPoint.IdentityOf("STEAM_0:0:9", "dicE | m00cat"), sb = EntryPoint.IdentityOf("STEAM_0:0:9", "m00cat");
        List<EntryPoint.PlateEntry> one = new List<EntryPoint.PlateEntry>();
        one.Add(PE("G:/p/a_old.png", sa)); one.Add(PE("G:/p/a_new.png", sb));
        CheckBool("one SteamID under two names is one player", true, sa == sb && !EntryPoint.IsOtherPlayersPicture("G:/p/a_old.png", "G:/p/a_new.png", sb, EntryPoint.PlatesOf(one)));
        string n1 = EntryPoint.IdentityOf("", "Pat"), n2 = EntryPoint.IdentityOf(null, "Sam");
        List<EntryPoint.PlateEntry> named = new List<EntryPoint.PlateEntry>();
        named.Add(PE("G:/p/pat.png", n1)); named.Add(PE("G:/p/sam.png", n2));
        EntryPoint.PlateSet namedKnown = EntryPoint.PlatesOf(named);
        CheckBool("without a SteamID the name decides: another name is another player", true, EntryPoint.IsOtherPlayersPicture("G:/p/pat.png", "G:/p/sam.png", n2, namedKnown));
        CheckBool("without a SteamID the same name is one player", false, EntryPoint.IsOtherPlayersPicture("G:/p/pat.png", "G:/p/pat2.png", n1, namedKnown));

        // Placeholder SteamIDs in a hand-made list fall back to the name (#1688).
        string[] placeholders = new string[] { "BOT", "STEAM_ID_LAN", "0", " ", "STEAM_0:0:0", "STEAM_ID_PENDING", "1234", "7656119797257601", "76561197972576011x", "00000000000000000", "STEAM_0:2:5", "STEAM_0:1:",
            "76561197960265728", "11111111111111111", "99999999999999999", "00000000000000001", "76561202255233024", "90071996842377216",
            "STEAM_x:1:5", "STEAM_00:1:5", "STEAM_ID:1:5", "STEAM_0:1:2147483648", "STEAM_0:1:-5", "STEAM_0: 1:5", "STEAM_2:1:5", "STEAM_9:1:5" };
        foreach (string ph in placeholders) CheckBool("placeholder steam_id '" + ph + "' is not an identity", true, EntryPoint.IdentityOf(ph, "Rex") == "name:Rex");
        CheckBool("a space-padded 17-digit id is an identity", true, EntryPoint.IdentityOf(" 76561197972576011 ", "x") == "id:76561197972576011");
        CheckBool("STEAM_0:1:5 and STEAM_1:1:5 are one player, and not the 17-digit text of another", true, EntryPoint.IdentityOf("STEAM_0:1:5", "a") == EntryPoint.IdentityOf("steam_1:1:5", "b") && EntryPoint.IdentityOf("STEAM_0:1:5", "a") == "id:76561197960265739");
        CheckBool("a 17-digit id and its STEAM_x:y:z spelling are one player", true, EntryPoint.IdentityOf("76561197960265739", "a") == EntryPoint.IdentityOf("STEAM_0:1:5", "b"));
        // The classic spelling is chosen by content, not length: a 7-digit account makes it 17 characters too.
        CheckBool("STEAM_0:1:6155141 (17 characters) is the player 76561197972576011", true, EntryPoint.IdentityOf("STEAM_0:1:6155141", "a") == "id:76561197972576011" && EntryPoint.IdentityOf("STEAM_0:1:6155141", "a") == EntryPoint.IdentityOf("76561197972576011", "b"));
        CheckBool("a 6-digit account converts", true, EntryPoint.IdentityOf("STEAM_0:0:999999", "a") == "id:" + (76561197960265728L + 999999L * 2));
        CheckBool("an 8-digit account converts", true, EntryPoint.IdentityOf("STEAM_0:1:10000000", "a") == "id:" + (76561197960265728L + 10000000L * 2 + 1));
        CheckBool("the top account converts, and is the same as its 17-digit id", true, EntryPoint.IdentityOf("STEAM_0:1:2147483647", "a") == "id:76561202255233023" && EntryPoint.IdentityOf("76561202255233023", "b") == "id:76561202255233023");
        CheckBool("the first account is an identity", true, EntryPoint.IdentityOf("76561197960265729", "a") == "id:76561197960265729");
        string bot1 =EntryPoint.IdentityOf("BOT", "Rex"), bot2 = EntryPoint.IdentityOf("BOT", "Fido");
        List<EntryPoint.PlateEntry> bots = new List<EntryPoint.PlateEntry>();
        bots.Add(PE("G:/p/rex.png", bot1)); bots.Add(PE("G:/p/fido.png", bot2));
        CheckBool("two BOT players with different names are two players", true, bot1 != bot2 && EntryPoint.IsOtherPlayersPicture("G:/p/rex.png", "G:/p/fido.png", bot2, EntryPoint.PlatesOf(bots)));

        // One player with a SteamID in one list and only a name in another is two players (documented, #1688).
        string withId = EntryPoint.IdentityOf("76561197972576011", "Chris"), nameOnly = EntryPoint.IdentityOf("", "Chris");
        List<EntryPoint.PlateEntry> mixed = new List<EntryPoint.PlateEntry>();
        mixed.Add(PE("G:/p/chris_a.png", withId)); mixed.Add(PE("G:/p/chris_b.png", nameOnly));
        CheckBool("a SteamID in one list and the name alone in another are two players", true, withId != nameOnly && EntryPoint.IsOtherPlayersPicture("G:/p/chris_b.png", "G:/p/chris_a.png", withId, EntryPoint.PlatesOf(mixed)));

        // KeptTally: a plate kept by one run and replaced by a later one counts once, as replaced (#1688).
        EntryPoint.KeptTally tally = new EntryPoint.KeptTally();
        object stale = new object(), other = new object();
        tally.Keep(stale, EntryPoint.KeptTally.ReasonBefore); tally.Keep(stale, EntryPoint.KeptTally.ReasonBefore); tally.Keep(other, EntryPoint.KeptTally.ReasonOtherPlayer);
        CheckBool("an event kept twice is counted once", true, tally.Before == 1 && tally.OtherPlayers == 1 && tally.Has(stale));
        tally.Drop(stale); tally.Drop(stale); tally.Drop(new object());
        CheckBool("a kept event later replaced is no longer counted, and the others stay", true, tally.Before == 0 && tally.OtherPlayers == 1 && tally.Overlapping == 0 && !tally.Has(stale));
        // Replace is what the run loop calls for the plates it replaces.
        EntryPoint.KeptTally run = new EntryPoint.KeptTally();
        object old1 = new object(), old2 = new object(), stays = new object();
        run.Keep(old1, EntryPoint.KeptTally.ReasonBefore); run.Keep(stays, EntryPoint.KeptTally.ReasonOverlapping);
        run.Replace(new List<object>(new object[] { old1, old2 }));
        CheckBool("Replace drops a kept event, ignores an unkept one, and leaves the others", true, run.Before == 0 && run.Overlapping == 1 && run.Has(stays) && !run.Has(old1));
        tally.Keep(stale, EntryPoint.KeptTally.ReasonOverlapping);
        CheckBool("a dropped event can be kept again under another reason", true, tally.Overlapping == 1);

        // ClipBelongsToPlate(eventPath, clipPlate, clipIdentity, known): is that clip one of the picture's players.
        CheckBool("a clip of the plate's player belongs to it", true, EntryPoint.ClipBelongsToPlate("G:/p/a.png", "G:/p/a.png", A, known));
        CheckBool("a clip of the plate's player listed with a newer picture still belongs", true, EntryPoint.ClipBelongsToPlate("G:/p/a_old.png", "G:/p/a_new.png", A, known));
        CheckBool("another player's clip does not belong", false, EntryPoint.ClipBelongsToPlate("G:/p/a.png", "G:/p/c.png", C, known));
        CheckBool("another folder's picture with the same file name is not that player's clip", false, EntryPoint.ClipBelongsToPlate("G:/m00cat/nameplate.png", "G:/dyelife/nameplate.png", D, known));
        CheckBool("a clip with no identity falls back to its picture", true, EntryPoint.ClipBelongsToPlate("G:/p/a.png", "G:/p/a.png", "", known));
        CheckBool("a clip with no identity and another picture does not belong", false, EntryPoint.ClipBelongsToPlate("G:/p/a.png", "G:/p/c.png", "", known));
        CheckBool("no picture path belongs to nobody", false, EntryPoint.ClipBelongsToPlate(null, "G:/p/a.png", A, known));

        // CountsAsKept(addedThisPass, fitsAnotherClip): the stale-looking plates that starts before a run.
        CheckBool("a nameplate added in this pass is not counted", false, EntryPoint.CountsAsKept(true, false));
        CheckBool("another clip's exact-fit nameplate starting before is not counted", false, EntryPoint.CountsAsKept(false, true));
        CheckBool("a stale one is counted", true, EntryPoint.CountsAsKept(false, false));

        // The box's kept lines, one per reason.
        CheckBool("no kept nameplates, no lines", true, EntryPoint.KeptLines(0, 0, 0) == "");
        CheckBool("overlapping ones get their own line", true, EntryPoint.KeptLines(2, 0, 0).Contains("2 nameplates overlapping") && !EntryPoint.KeptLines(2, 0, 0).Contains("starting before") && !EntryPoint.KeptLines(2, 0, 0).Contains("another player"));
        CheckBool("ones starting before the clip get their own line", true, EntryPoint.KeptLines(0, 1, 0).Contains("1 nameplate starting before a clip") && !EntryPoint.KeptLines(0, 1, 0).Contains("overlapping"));
        CheckBool("another player's get their own line", true, EntryPoint.KeptLines(0, 0, 3).Contains("3 nameplates of another player") && !EntryPoint.KeptLines(0, 0, 3).Contains("starting before"));

        // ProtectsPlate(other, plateStart, plateEnd, [clip start, end] of the plate's player's clips)
        List<double[]> under = new List<double[]>(); under.Add(new double[] { 20000, 22000 });
        List<double[]> away = new List<double[]>(); away.Add(new double[] { 30000, 32000 });
        CheckBool("another player's nameplate with that player's clip under it stays", true, EntryPoint.ProtectsPlate(true, 20000, 22000, under));
        CheckBool("another player's nameplate with none of that player's clips under it is stale", false, EntryPoint.ProtectsPlate(true, 20000, 22000, away));
        CheckBool("another player's nameplate with no clips at all is stale", false, EntryPoint.ProtectsPlate(true, 20000, 22000, new List<double[]>()));
        CheckBool("a nameplate that is not another's is never protected", false, EntryPoint.ProtectsPlate(false, 20000, 22000, under));

        // StartsBeforeAndReaches(evStart, evEnd, runStart, tolerance)
        CheckBool("a nameplate starting before the run and reaching into it is counted", true, EntryPoint.StartsBeforeAndReaches(19000, 22000, 20000, 66.7));
        CheckBool("one that only touches the run's start is not", false, EntryPoint.StartsBeforeAndReaches(18000, 20000, 20000, 66.7));
        CheckBool("one reaching in less than the join gap is not", false, EntryPoint.StartsBeforeAndReaches(19000, 20050, 20000, 66.7));
        CheckBool("one starting at the run's start is not (it is a replace candidate)", false, EntryPoint.StartsBeforeAndReaches(20000, 23000, 20000, 66.7));

        CheckBool("PathKey folds slashes and case", true, EntryPoint.PathKey("G:/Plates/A.png") == EntryPoint.PathKey("g:" + (char)92 + "plates" + (char)92 + "a.PNG"));
        CheckBool("PathKey folds .. and doubled slashes", true, EntryPoint.PathKey("G:/plates/x/../a.png") == EntryPoint.PathKey("G://plates/a.png"));
        CheckBool("PathKey keeps different folders apart", false, EntryPoint.PathKey("G:/p/a.png") == EntryPoint.PathKey("G:/q/a.png"));

        CheckBool("an old nameplate at the run's start is replaced", true, EntryPoint.StartsInside(1000, 1000, 3000));
        CheckBool("an old per-clip nameplate inside a joined run is replaced", true, EntryPoint.StartsInside(2000, 1000, 3000));
        CheckBool("the next clip's nameplate, starting where the run ends, stays", false, EntryPoint.StartsInside(4000, 1000, 3000));
        CheckBool("a nameplate starting before the run stays", false, EntryPoint.StartsInside(900, 1000, 3000));

        // Replaces(oldStart, oldEnd, runStart, runEnd, tolerance, otherClips, otherPlayer), run 1000-4000, 4 frames at 60 fps.
        CheckBool("per-clip nameplate inside a joined run is replaced", true, EntryPoint.Replaces(2000, 3000, 1000, 4000, 66.7, false, false));
        CheckBool("a stretched clip's old nameplate is replaced", true, EntryPoint.Replaces(1000, 3500, 1000, 4000, 66.7, false, false));
        CheckBool("a nameplate ending within the join gap is replaced", true, EntryPoint.Replaces(1000, 4050, 1000, 4000, 66.7, false, false));
        CheckBool("a crossfaded next clip's nameplate reaching past the run stays", false, EntryPoint.Replaces(3800, 7000, 1000, 4000, 66.7, false, false));
        CheckBool("a joined nameplate over a partly selected run stays", false, EntryPoint.Replaces(1200, 7000, 1000, 4000, 66.7, false, false));
        CheckBool("another clip's own nameplate stays", false, EntryPoint.Replaces(2000, 3000, 1000, 4000, 66.7, true, false));

        CheckBool("another player's nameplate inside the span stays", false, EntryPoint.Replaces(2000, 3000, 1000, 4000, 66.7, false, true));

        ClipListLookup();
        InAndOutStyles();
        SlidePath();

        Console.WriteLine(failures == 0 ? "all passed" : failures + " failed");
        return failures == 0 ? 0 : 1;
    }
}
