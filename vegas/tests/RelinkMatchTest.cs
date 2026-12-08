/**
 * Tests for the relink script's matching (EntryPoint.PlanFor and the list
 * and clip-list handling around it, #1514, #1526), which need no VEGAS to run.
 * Built and run by vegas\tests\run.ps1 with the script, against VEGAS's own
 * ScriptPortal.Vegas.dll (the script's other code needs it to compile); exits
 * non-zero when a case fails.
 */

using System;
using System.Collections.Generic;

public static class RelinkMatchTest
{
    static int failures;

    static void Check(string name, object expected, object got)
    {
        if (Equals(expected, got)) { Console.WriteLine("ok    " + name); return; }
        failures++;
        Console.WriteLine("FAIL  " + name + ": expected " + expected + ", got " + got);
    }

    static EntryPoint.RelinkList ListOf(params string[] jsons)
    {
        EntryPoint.RelinkList list = new EntryPoint.RelinkList();
        foreach (string json in jsons) EntryPoint.AddList(EntryPoint.ParseList(json), list);
        return list;
    }

    static readonly Predicate<string> AllThere = delegate(string p) { return true; };
    static readonly Predicate<string> NoneThere = delegate(string p) { return false; };

    /// Only these files are on disk.
    static Predicate<string> Only(params string[] paths)
    {
        return delegate(string p)
        {
            foreach (string there in paths) if (EntryPoint.PathKey(there) == EntryPoint.PathKey(p)) return true;
            return false;
        };
    }

    static string Joined(List<string> items)
    {
        return items == null ? "null" : string.Join("|", items.ToArray());
    }

    const string MAP = @"{
  ""format"": ""dodstudio-relink-map"",
  ""version"": 1,
  ""moves"": [
    { ""from"": ""E:\\Unsorted\\dyelife_row11.mov"", ""to"": ""H:\\Armory\\dyelife.mov"", ""why"": ""moved"" },
    { ""from"": ""D:/clips/old_take.mov"", ""to"": ""D:\\clips\\old_take_2.mov"", ""why"": ""some-future-reason"" },
    { ""from"": ""C:\\a.mov"", ""to"": ""C:\\b.mov"", ""why"": ""moved"" },
    { ""from"": ""C:\\b.mov"", ""to"": ""C:\\c.mov"", ""why"": ""moved"" },
    { ""from"": ""C:\\loop1.mov"", ""to"": ""C:\\loop2.mov"" },
    { ""from"": ""C:\\loop2.mov"", ""to"": ""C:\\loop1.mov"" },
    { ""from"": """", ""to"": ""C:\\nothing.mov"" },
    { ""note"": ""a line from a newer Studio with no from or to"" }
  ],
  ""added_later"": true
}";

    // Studio's list after two rename passes (#1526): pass 1 named x, y, z
    // R02, R03, R01; pass 2 gave x the R03 y had and y R04. R03 is reused.
    const string TWO_PASSES = @"{
  ""format"": ""dodstudio-relink-map"",
  ""version"": 1,
  ""moves"": [
    { ""from"": ""E:\\cap\\x.mov"", ""to"": ""H:\\m\\R03.mov"", ""why"": ""moved"" },
    { ""from"": ""H:\\m\\R02.mov"", ""to"": ""H:\\m\\R03.mov"", ""why"": ""moved"" },
    { ""from"": ""E:\\cap\\y.mov"", ""to"": ""H:\\m\\R04.mov"", ""why"": ""moved"" },
    { ""from"": ""E:\\cap\\z.mov"", ""to"": ""H:\\m\\R01.mov"", ""why"": ""moved"" }
  ],
  ""reused"": [
    { ""path"": ""H:\\m\\R03.mov"", ""could_be"": [""H:\\m\\R03.mov"", ""H:\\m\\R04.mov""] }
  ]
}";

    // The same history as the list Studio wrote before #1526: R03 to R04 is a
    // move, and there is no reused field.
    const string TWO_PASSES_OLD_STUDIO = @"{
  ""format"": ""dodstudio-relink-map"",
  ""version"": 1,
  ""moves"": [
    { ""from"": ""E:\\cap\\x.mov"", ""to"": ""H:\\m\\R03.mov"", ""why"": ""moved"" },
    { ""from"": ""H:\\m\\R02.mov"", ""to"": ""H:\\m\\R03.mov"", ""why"": ""moved"" },
    { ""from"": ""E:\\cap\\y.mov"", ""to"": ""H:\\m\\R04.mov"", ""why"": ""moved"" },
    { ""from"": ""H:\\m\\R03.mov"", ""to"": ""H:\\m\\R04.mov"", ""why"": ""moved"" },
    { ""from"": ""E:\\cap\\z.mov"", ""to"": ""H:\\m\\R01.mov"", ""why"": ""moved"" }
  ]
}";

    public static int Main()
    {
        BasicMatching();
        RenamePasses();
        ListsThatDisagree();
        StaleLists();
        ClipLists();
        EndBox();
        Console.WriteLine(failures == 0 ? "all passed" : failures + " failed");
        return failures == 0 ? 0 : 1;
    }

    static void BasicMatching()
    {
        EntryPoint.RelinkList list = ListOf(MAP);
        Check("lines without a from and a to are skipped", 6, list.ByFrom.Count);

        EntryPoint.Plan plan = EntryPoint.PlanFor(@"E:\Unsorted\dyelife_row11.mov", list, AllThere);
        Check("a listed file is swapped", EntryPoint.Outcome.Swap, plan.Outcome);
        Check("for its new file", @"H:\Armory\dyelife.mov", plan.To);

        plan = EntryPoint.PlanFor(@"e:/UNSORTED/Dyelife_Row11.MOV", list, AllThere);
        Check("case and slashes don't matter", EntryPoint.Outcome.Swap, plan.Outcome);

        plan = EntryPoint.PlanFor(@"D:\clips\old_take.mov", list, AllThere);
        Check("a forward-slash from matches a backslash path", EntryPoint.Outcome.Swap, plan.Outcome);
        Check("an unknown why is still swapped", "some-future-reason", plan.Move.Why);

        plan = EntryPoint.PlanFor(@"E:\Unsorted\dyelife_row11.mov", list, NoneThere);
        Check("a new file that isn't there is reported, not swapped", EntryPoint.Outcome.TargetMissing, plan.Outcome);

        plan = EntryPoint.PlanFor(@"H:\Armory\dyelife.mov", list, AllThere);
        Check("a media already at a new file is already right", EntryPoint.Outcome.AlreadyRight, plan.Outcome);

        plan = EntryPoint.PlanFor(@"F:\music\song.wav", list, AllThere);
        Check("a file not on the list is left alone", EntryPoint.Outcome.NotListed, plan.Outcome);

        plan = EntryPoint.PlanFor(@"C:\a.mov", list, Only(@"C:\c.mov"));
        Check("a file moved twice, the middle file gone, ends at the last place", @"C:\c.mov", plan.To);
        Check("and is swapped", EntryPoint.Outcome.Swap, plan.Outcome);

        plan = EntryPoint.PlanFor(@"C:\a.mov", list, AllThere);
        Check("a chain never goes through a file that is there (#1526)", @"C:\b.mov", plan.To);
        Check("a file that is one video's old place and another's file now is unsure", EntryPoint.Outcome.Unsure, EntryPoint.PlanFor(@"C:\b.mov", list, AllThere).Outcome);
        Check("which names both files", @"C:\b.mov|C:\c.mov", Joined(EntryPoint.PlanFor(@"C:\b.mov", list, AllThere).CouldBe));

        plan = EntryPoint.PlanFor(@"C:\loop1.mov", list, NoneThere);
        Check("a loop of moves stops instead of spinning", EntryPoint.Outcome.TargetMissing, plan.Outcome);
        plan = EntryPoint.PlanFor(@"C:\loop1.mov", list, AllThere);
        Check("two files that are each other's move are unsure", EntryPoint.Outcome.Unsure, plan.Outcome);

        Check("equal lengths don't differ", false, EntryPoint.LengthDiffers(4.2, 4.22));
        Check("an unknown length doesn't differ", false, EntryPoint.LengthDiffers(double.NaN, 5.0));

        bool threw = false;
        try { EntryPoint.ParseList(@"{ ""format"": ""dodstudio-clip-manifest"", ""clips"": [] }"); }
        catch (FormatException) { threw = true; }
        Check("a clip list is not a relink list", true, threw);

        Check("a list with a byte-order mark still reads", 1, ListOf("\uFEFF" + @"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\x.mov"", ""to"": ""C:\\y.mov"" } ] }").ByFrom.Count);
    }

    /// Three clips renamed twice, with every file of the second pass there.
    static void RenamePasses()
    {
        Predicate<string> pass2 = Only(@"H:\m\R01.mov", @"H:\m\R03.mov", @"H:\m\R04.mov");
        foreach (string json in new string[] { TWO_PASSES, TWO_PASSES_OLD_STUDIO })
        {
            string which = json == TWO_PASSES ? "new list: " : "list from before #1526: ";
            EntryPoint.RelinkList list = ListOf(json);
            // A project saved before any rename: each clip goes to its own file.
            Check(which + "x from before the renames goes to R03, not on to R04", @"H:\m\R03.mov", EntryPoint.PlanFor(@"E:\cap\x.mov", list, pass2).To);
            Check(which + "and is swapped", EntryPoint.Outcome.Swap, EntryPoint.PlanFor(@"E:\cap\x.mov", list, pass2).Outcome);
            Check(which + "y from before the renames goes to R04", @"H:\m\R04.mov", EntryPoint.PlanFor(@"E:\cap\y.mov", list, pass2).To);
            Check(which + "z from before the renames goes to R01", @"H:\m\R01.mov", EntryPoint.PlanFor(@"E:\cap\z.mov", list, pass2).To);
            // A project saved between the passes: R02 was x, R03 was y.
            Check(which + "R02 from pass 1 goes to R03", @"H:\m\R03.mov", EntryPoint.PlanFor(@"H:\m\R02.mov", list, pass2).To);
            EntryPoint.Plan r03 = EntryPoint.PlanFor(@"H:\m\R03.mov", list, pass2);
            Check(which + "R03, which both x and y had, is left for a check by hand", EntryPoint.Outcome.Unsure, r03.Outcome);
            Check(which + "naming both clips' files", @"H:\m\R03.mov|H:\m\R04.mov", Joined(r03.CouldBe));
            Check(which + "R01 is already right", EntryPoint.Outcome.AlreadyRight, EntryPoint.PlanFor(@"H:\m\R01.mov", list, pass2).Outcome);
        }

        // Two clips that swapped names, as a list from before #1526 wrote it.
        EntryPoint.RelinkList swapped = ListOf(@"{ ""format"": ""dodstudio-relink-map"", ""moves"": [
            { ""from"": ""H:\\A.mov"", ""to"": ""H:\\B.mov"" }, { ""from"": ""H:\\B.mov"", ""to"": ""H:\\A.mov"" } ] }");
        Check("two clips that swapped names: A is unsure", EntryPoint.Outcome.Unsure, EntryPoint.PlanFor(@"H:\A.mov", swapped, AllThere).Outcome);
        Check("two clips that swapped names: B is unsure", EntryPoint.Outcome.Unsure, EntryPoint.PlanFor(@"H:\B.mov", swapped, AllThere).Outcome);
    }

    static void ListsThatDisagree()
    {
        EntryPoint.RelinkList list = ListOf(MAP, @"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\a.mov"", ""to"": ""C:\\z.mov"" } ] }");
        EntryPoint.Plan plan = EntryPoint.PlanFor(@"C:\a.mov", list, AllThere);
        Check("two lists that send a file to different places: the newer is not assumed right", EntryPoint.Outcome.Unsure, plan.Outcome);
        Check("both places are named", @"C:\b.mov|C:\z.mov", Joined(plan.CouldBe));

        list = ListOf(MAP, @"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\a.mov"", ""to"": ""c:/B.MOV"" } ] }");
        Check("two lists that agree are fine", EntryPoint.Outcome.Swap, EntryPoint.PlanFor(@"C:\a.mov", list, Only(@"C:\b.mov")).Outcome);

        list = ListOf(TWO_PASSES_OLD_STUDIO, TWO_PASSES);
        Check("a path one list maps and another calls reused is reused", EntryPoint.Outcome.Unsure, EntryPoint.PlanFor(@"H:\m\R03.mov", list, AllThere).Outcome);
        list = ListOf(TWO_PASSES, TWO_PASSES_OLD_STUDIO);
        Check("in either order", EntryPoint.Outcome.Unsure, EntryPoint.PlanFor(@"H:\m\R03.mov", list, AllThere).Outcome);

        List<string> files = new List<string>(new string[] { "old", "newest", "middle" });
        Dictionary<string, DateTime> at = new Dictionary<string, DateTime>();
        at["old"] = new DateTime(2026, 11, 1);
        at["newest"] = new DateTime(2026, 12, 8);
        at["middle"] = new DateTime(2026, 11, 20);
        Check("of several lists found, the newest is offered", "newest", EntryPoint.Newest(files, delegate(string f) { return at[f]; }));
    }

    static void StaleLists()
    {
        // A list left beside the old clips names their old places as the new
        // ones: an offline clip there is not "already right" (#1526).
        EntryPoint.RelinkList stale = ListOf(@"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""E:\\first.mov"", ""to"": ""F:\\old-place\\clip.mov"" } ] }");
        EntryPoint.Plan plan = EntryPoint.PlanFor(@"F:\old-place\clip.mov", stale, NoneThere);
        Check("a listed new file that isn't there is missing, not already right", EntryPoint.Outcome.TargetMissing, plan.Outcome);
        Check("and named", @"F:\old-place\clip.mov", plan.To);
    }

    static void ClipLists()
    {
        string clipList = @"{
  ""format"": ""dodstudio-clip-manifest"",
  ""version"": 1,
  ""edl"": ""dod_highlights.txt"",
  ""clips"": [
    { ""name"": ""row11"", ""path"": ""E:\\Unsorted\\dyelife_row11.mov"", ""seconds"": 4.5, ""player"": { ""steam_id"": ""1"", ""name"": ""dye \""life\"""" }, ""nameplate"": null },
    { ""name"": ""other"", ""path"": ""F:\\kept.mov"", ""seconds"": 3, ""hud"": true, ""player"": null, ""nameplate"": ""D:\\plates\\x.png"" },
    { ""name"": ""gone"", ""path"": ""D:\\clips\\old_take.mov"", ""seconds"": 2 }
  ]
}";
        Dictionary<string, object> root = EntryPoint.Json.Parse(clipList) as Dictionary<string, object>;
        Check("only the clip whose new file is there changes", 1, EntryPoint.RelinkClipList(root, ListOf(MAP), Only(@"H:\Armory\dyelife.mov")));
        string written = EntryPoint.Json.Write(root);
        Dictionary<string, object> back = EntryPoint.Json.Parse(written) as Dictionary<string, object>;
        List<object> clips = back["clips"] as List<object>;
        Check("its path is the new file", @"H:\Armory\dyelife.mov", (clips[0] as Dictionary<string, object>)["path"]);
        Check("the other clip is untouched", @"F:\kept.mov", (clips[1] as Dictionary<string, object>)["path"]);
        Check("a clip whose new file is missing keeps its path", @"D:\clips\old_take.mov", (clips[2] as Dictionary<string, object>)["path"]);
        Check("quotes in a name survive the write", "dye \"life\"", ((clips[0] as Dictionary<string, object>)["player"] as Dictionary<string, object>)["name"]);
        Check("numbers, true and null survive the write", "4.5|True|null",
            (clips[0] as Dictionary<string, object>)["seconds"] + "|" + (clips[1] as Dictionary<string, object>)["hud"] + "|" + ((clips[0] as Dictionary<string, object>)["nameplate"] ?? "null"));
        Check("keys keep their order", "format", new List<string>(back.Keys)[0]);

        Dictionary<string, object> passes = EntryPoint.Json.Parse(@"{ ""format"": ""dodstudio-clip-manifest"", ""clips"": [
            { ""path"": ""H:\\m\\R02.mov"" }, { ""path"": ""H:\\m\\R03.mov"" } ] }") as Dictionary<string, object>;
        Check("a clip at a reused name keeps its path in the clip list", 1, EntryPoint.RelinkClipList(passes, ListOf(TWO_PASSES), AllThere));
        Check("the reused one is R03 still", @"H:\m\R03.mov", ((passes["clips"] as List<object>)[1] as Dictionary<string, object>)["path"]);
    }

    static void EndBox()
    {
        EntryPoint.Summed sum = new EntryPoint.Summed();
        sum.NotListed = 2;
        sum.OfflineNotListed.Add("song.wav");
        sum.Unsure.Add(@"R03.mov (H:\m\R03.mov or H:\m\R04.mov)");
        sum.LeftUnused = 1;
        string text = EntryPoint.Summary(sum, new EntryPoint.RelinkList());
        Check("the end box names offline media not on the list", true, text.Contains("song.wav"));
        Check("the end box names an unsure clip with both files", true, text.Contains(@"R03.mov (H:\m\R03.mov or H:\m\R04.mov)"));
        Check("the unused hint warns Remove All Unused Media takes more", true, text.Contains("also removes any other unused media"));
    }
}
