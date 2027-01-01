/**
 * Tests for the relink script's matching (EntryPoint.PlanFor, PlansFor and
 * the list, list-choice, clip-list and end-box handling around them, #1514,
 * #1526), which need no VEGAS to run. Built and run by vegas\tests\run.ps1
 * with the script, against VEGAS's own ScriptPortal.Vegas.dll (the script's
 * other code needs it to compile); exits non-zero when a case fails. The
 * clip-list file cases write only under a fresh folder in %TEMP%.
 */

using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Windows.Forms;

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
    static readonly Converter<string, long?> NoSizes = delegate(string p) { return (long?)null; };
    static readonly Predicate<string> NotOlder = delegate(string p) { return false; };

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

    static List<string> L(params string[] items)
    {
        return new List<string>(items);
    }

    static string Outcomes(List<EntryPoint.Plan> plans)
    {
        List<string> names = new List<string>();
        foreach (EntryPoint.Plan p in plans) names.Add(p.Outcome.ToString());
        return string.Join("|", names.ToArray());
    }

    const string MAP = @"{
  ""format"": ""dodstudio-relink-map"",
  ""version"": 1,
  ""moves"": [
    { ""from"": ""E:\\Unsorted\\dyelife_row11.mov"", ""to"": ""H:\\Armory\\dyelife.mov"", ""why"": ""moved"" },
    { ""from"": ""D:/clips/old_take.mov"", ""to"": ""D:\\clips\\old_take_2.mov"", ""why"": ""some-future-reason"" },
    { ""from"": ""C:\\a.mov"", ""to"": ""C:\\b.mov"", ""why"": ""moved"" },
    { ""from"": ""C:\\loop1.mov"", ""to"": ""C:\\loop2.mov"" },
    { ""from"": ""C:\\loop2.mov"", ""to"": ""C:\\loop1.mov"" },
    { ""from"": """", ""to"": ""C:\\nothing.mov"" },
    { ""note"": ""a line from a newer Studio with no from or to"" }
  ],
  ""added_later"": true
}";

    // A later export after b.mov moved on to c.mov.
    const string LATER = @"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\b.mov"", ""to"": ""C:\\c.mov"" } ] }";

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
        MergesHeld();
        Sizes();
        ListsThatDisagree();
        ChoosingLists();
        StaleLists();
        ClipLists();
        ClipListFiles();
        EndBox();
        Console.WriteLine(failures == 0 ? "all passed" : failures + " failed");
        return failures == 0 ? 0 : 1;
    }

    static void BasicMatching()
    {
        EntryPoint.RelinkList list = ListOf(MAP);
        Check("lines without a from and a to are skipped, and a loop inside one list is no move", 3, list.ByFrom.Count);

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

        EntryPoint.RelinkList two = ListOf(MAP, LATER);
        plan = EntryPoint.PlanFor(@"C:\a.mov", two, Only(@"C:\c.mov"));
        Check("a file moved on in a later list, the middle file gone, ends at the last place", @"C:\c.mov", plan.To);
        Check("and is swapped", EntryPoint.Outcome.Swap, plan.Outcome);
        plan = EntryPoint.PlanFor(@"C:\a.mov", two, AllThere);
        Check("a chain never goes through a file that is there (#1526)", @"C:\b.mov", plan.To);
        plan = EntryPoint.PlanFor(@"C:\b.mov", two, AllThere);
        Check("a file that is one list's old place and another's new file is unsure", EntryPoint.Outcome.Unsure, plan.Outcome);
        Check("which names both files", @"C:\b.mov|C:\c.mov", Joined(plan.CouldBe));

        Check("two files that are each other's move in one list are unsure, on disk or not", "Unsure|Unsure",
            EntryPoint.PlanFor(@"C:\loop1.mov", list, NoneThere).Outcome + "|" + EntryPoint.PlanFor(@"C:\loop2.mov", list, AllThere).Outcome);

        Check("equal lengths don't differ", false, EntryPoint.LengthDiffers(4.2, 4.22));
        Check("an unknown length doesn't differ", false, EntryPoint.LengthDiffers(double.NaN, 5.0));

        bool threw = false;
        try { EntryPoint.ParseList(@"{ ""format"": ""dodstudio-clip-manifest"", ""clips"": [] }"); }
        catch (FormatException) { threw = true; }
        Check("a clip list is not a relink list", true, threw);

        Check("a list with a byte-order mark still reads", 1, ListOf("\uFEFF" + @"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\x.mov"", ""to"": ""C:\\y.mov"" } ] }").ByFrom.Count);
    }

    /// Three clips renamed twice.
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

            // R03 gone from the disk (a third rename, no new export): nothing
            // is sent on to y's R04 (review of #1926, finding 3).
            Predicate<string> r03Gone = Only(@"H:\m\R01.mov", @"H:\m\R04.mov");
            EntryPoint.Plan x = EntryPoint.PlanFor(@"E:\cap\x.mov", list, r03Gone);
            Check(which + "R03 gone: x's new file is missing, not y's R04", EntryPoint.Outcome.TargetMissing + " " + @"H:\m\R03.mov", x.Outcome + " " + x.To);
            Check(which + "R03 gone: R02 is missing too", EntryPoint.Outcome.TargetMissing, EntryPoint.PlanFor(@"H:\m\R02.mov", list, r03Gone).Outcome);
            Check(which + "R03 gone: R03 is still unsure", EntryPoint.Outcome.Unsure, EntryPoint.PlanFor(@"H:\m\R03.mov", list, r03Gone).Outcome);
        }

        // Round 2, finding 1: dev's Studio dropped R03's move (the newer
        // render held it), so nothing in such a list shows R03 was y's. The
        // script plans a merge here; the older-list question stops it first.
        EntryPoint.RelinkList devList = ListOf(@"{ ""format"": ""dodstudio-relink-map"", ""moves"": [
            { ""from"": ""H:\\m\\R02.mov"", ""to"": ""H:\\m\\R03.mov"" }, { ""from"": ""E:\\cap\\y.mov"", ""to"": ""H:\\m\\R04.mov"" } ] }");
        Check("an old list that dropped R03's move can't show it: R02 swaps onto R03 (stopped by the older-list question)", "Swap|AlreadyRight",
            Outcomes(EntryPoint.PlansFor(L(@"H:\m\R02.mov", @"H:\m\R03.mov"), devList, pass2, NoSizes)));

        // Two clips that swapped names, as a list from before #1526 wrote it.
        EntryPoint.RelinkList swapped = ListOf(@"{ ""format"": ""dodstudio-relink-map"", ""moves"": [
            { ""from"": ""H:\\A.mov"", ""to"": ""H:\\B.mov"" }, { ""from"": ""H:\\B.mov"", ""to"": ""H:\\A.mov"" } ] }");
        Check("two clips that swapped names: A is unsure", EntryPoint.Outcome.Unsure, EntryPoint.PlanFor(@"H:\A.mov", swapped, AllThere).Outcome);
        Check("two clips that swapped names: B is unsure", EntryPoint.Outcome.Unsure, EntryPoint.PlanFor(@"H:\B.mov", swapped, AllThere).Outcome);
    }

    /// A swap onto another unsettled entry's path would merge two clips into
    /// one media entry in VEGAS (review of #1926, finding 1).
    static void MergesHeld()
    {
        Predicate<string> pass2 = Only(@"H:\m\R01.mov", @"H:\m\R03.mov", @"H:\m\R04.mov");
        EntryPoint.RelinkList list = ListOf(TWO_PASSES);
        List<EntryPoint.Plan> plans = EntryPoint.PlansFor(L(@"H:\m\R02.mov", @"H:\m\R03.mov"), list, pass2, NoSizes);
        Check("a project saved between the passes: R02 is held, R03 unsure", "Held|Unsure", Outcomes(plans));
        Check("the held one names where it belongs", @"H:\m\R03.mov", plans[0].To);
        plans = EntryPoint.PlansFor(L(@"H:\m\R02.mov", @"H:\m\R01.mov"), list, pass2, NoSizes);
        Check("with no clip at R03 in the project, R02 is swapped", "Swap|AlreadyRight", Outcomes(plans));
        plans = EntryPoint.PlansFor(L(@"E:\cap\x.mov", @"E:\cap\y.mov", @"E:\cap\z.mov"), list, pass2, NoSizes);
        Check("a project saved before the renames swaps all three", "Swap|Swap|Swap", Outcomes(plans));
        plans = EntryPoint.PlansFor(L(@"E:\cap\x.mov", @"H:\m\R03.mov"), ListOf(TWO_PASSES_OLD_STUDIO), pass2, NoSizes);
        Check("an old list: a swap onto the unsure R03 entry is held", "Held|Unsure", Outcomes(plans));
        // Two entries, one already at the new file: swapping onto it is the
        // same video, so it goes ahead.
        plans = EntryPoint.PlansFor(L(@"E:\Unsorted\dyelife_row11.mov", @"H:\Armory\dyelife.mov"), ListOf(MAP), AllThere, NoSizes);
        Check("a swap onto an entry already right goes ahead", "Swap|AlreadyRight", Outcomes(plans));
        // A held swap stays, and may hold another.
        EntryPoint.RelinkList chain = ListOf(@"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\p.mov"", ""to"": ""C:\\q.mov"" } ], ""reused"": [] }",
            @"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\o.mov"", ""to"": ""C:\\p.mov"" } ], ""reused"": [ { ""path"": ""C:\\q.mov"" } ] }");
        plans = EntryPoint.PlansFor(L(@"C:\o.mov", @"C:\p.mov", @"C:\q.mov"), chain, AllThere, NoSizes);
        Check("a swap onto an entry unsure across two lists is held", "Held|Unsure|Unsure", Outcomes(plans));
    }

    /// The file at the new place must be the size the list recorded (review
    /// of #1926, finding 5).
    static void Sizes()
    {
        EntryPoint.RelinkList list = ListOf(@"{ ""format"": ""dodstudio-relink-map"", ""moves"": [
            { ""from"": ""C:\\a.mov"", ""to"": ""C:\\b.mov"", ""size_bytes"": 1000 },
            { ""from"": ""C:\\c.mov"", ""to"": ""C:\\d.mov"" } ], ""reused"": [] }");
        Converter<string, long?> sizes = delegate(string p) { return EntryPoint.PathKey(p) == EntryPoint.PathKey(@"C:\b.mov") ? 1000L : 7L; };
        Converter<string, long?> other = delegate(string p) { return 999L; };
        Check("same size: swapped", EntryPoint.Outcome.Swap, EntryPoint.PlanFor(@"C:\a.mov", list, AllThere, sizes).Outcome);
        Check("another size: another video, left", EntryPoint.Outcome.WrongFile, EntryPoint.PlanFor(@"C:\a.mov", list, AllThere, other).Outcome);
        Check("a size the disk can't give: swapped as before", EntryPoint.Outcome.Swap, EntryPoint.PlanFor(@"C:\a.mov", list, AllThere, NoSizes).Outcome);
        Check("a move without a size: swapped as before", EntryPoint.Outcome.Swap, EntryPoint.PlanFor(@"C:\c.mov", list, AllThere, other).Outcome);
        // A clip already at a new file is checked too (round 2, finding 6).
        Check("already at the new file, same size: already right", EntryPoint.Outcome.AlreadyRight, EntryPoint.PlanFor(@"C:\b.mov", list, AllThere, sizes).Outcome);
        Check("already at the new file, another size: another video", EntryPoint.Outcome.WrongFile, EntryPoint.PlanFor(@"C:\b.mov", list, AllThere, other).Outcome);
        Check("already at a new file the list has no size for: already right", EntryPoint.Outcome.AlreadyRight, EntryPoint.PlanFor(@"C:\d.mov", list, AllThere, other).Outcome);
        EntryPoint.RelinkList twoSizes = ListOf(@"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\p.mov"", ""to"": ""C:\\q.mov"", ""size_bytes"": 5 } ], ""reused"": [] }",
            @"{ ""format"": ""dodstudio-relink-map"", ""moves"": [ { ""from"": ""C:\\o.mov"", ""to"": ""C:\\q.mov"", ""size_bytes"": 6 } ], ""reused"": [] }");
        Check("two lists giving one new file two sizes: its size is unknown", EntryPoint.Outcome.AlreadyRight, EntryPoint.PlanFor(@"C:\q.mov", twoSizes, AllThere, other).Outcome);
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
    }

    /// Which found lists are read (review of #1926, findings 2, 7 and 12).
    static void ChoosingLists()
    {
        Dictionary<string, DateTime> at = new Dictionary<string, DateTime>();
        at[@"P:\proj\old.relink.json"] = new DateTime(2026, 11, 17);
        at[@"H:\clips\new.relink.json"] = new DateTime(2026, 12, 8);
        Converter<string, DateTime> time = delegate(string f) { return at[f]; };
        List<string> both = L(@"P:\proj\old.relink.json", @"H:\clips\new.relink.json");

        Check("of several lists found, the newest is offered", @"H:\clips\new.relink.json", EntryPoint.Newest(both, time));
        Check("the question names every list with its date", true,
            EntryPoint.WhichListText(both, time, NotOlder).Contains(@"P:\proj\old.relink.json (2026-11-17") && EntryPoint.WhichListText(both, time, NotOlder).Contains("new.relink.json in H:\\clips"));
        Predicate<string> oldIsOlder = delegate(string f) { return f.Contains("old."); };
        Check("a list in the older format is marked in the question", true, EntryPoint.WhichListText(both, time, oldIsOlder).Contains("(2026-11-17 00:00, older format)"));

        // After the picker (round 2, findings 8 and 10).
        EntryPoint.RelinkList before = new EntryPoint.RelinkList();
        before.Read.Add(@"P:\proj\old.relink.json");
        before.Unreadable.Add("bad.relink.json (expected a name at 3)");
        before.UnreadableFiles.Add(@"H:\clips\bad.relink.json");
        EntryPoint.RelinkList after = EntryPoint.ListsAfterPick(L(@"P:\proj\old.relink.json", @"H:\clips\bad.relink.json", @"H:\clips\new.relink.json"), before, new string[] { @"h:/CLIPS/new.relink.json" });
        Check("after a pick, nothing of the found lists is read", "0|0", after.Read.Count + "|" + after.ByFrom.Count);
        Check("a found list read before is named as not read", @"P:\proj\old.relink.json", Joined(after.Skipped));
        Check("one that couldn't be read keeps its reason", "bad.relink.json (expected a name at 3)", Joined(after.Unreadable));
        Check("the picker says when the list found couldn't be read", "The relink list found couldn't be read: pick another", EntryPoint.PickReason(1, before.Read.Count == 0 ? before : Unread(before)));
        Check("or names none of the project's clips", true, EntryPoint.PickReason(1, before).Contains("names none"));
        Check("or that none was found", true, EntryPoint.PickReason(0, new EntryPoint.RelinkList()).StartsWith("No relink list"));

        EntryPoint.ListChoice choice = EntryPoint.ChooseLists(both, time, DialogResult.Yes);
        Check("old beside the project, new beside the clips, Yes: only the newer is read", @"H:\clips\new.relink.json", Joined(choice.Read));
        Check("and the one beside the project is named as not read", @"P:\proj\old.relink.json", Joined(choice.Skipped));
        choice = EntryPoint.ChooseLists(both, time, DialogResult.No);
        Check("No: none read, the picker opens", 0, choice.Read.Count);
        Check("both named as not read", 2, choice.Skipped.Count);
        Check("Cancel stops", null, EntryPoint.ChooseLists(both, time, DialogResult.Cancel));
        Check("the X (no answer) stops", null, EntryPoint.ChooseLists(both, time, DialogResult.None));
        choice = EntryPoint.ChooseLists(L(@"P:\proj\old.relink.json"), time, DialogResult.Cancel);
        Check("one list found is read without a question", @"P:\proj\old.relink.json", Joined(choice.Read));
        Check("none found reads none", 0, EntryPoint.ChooseLists(L(), time, DialogResult.Yes).Read.Count);

        Check("a list naming none of the project's media counts 0", 0, EntryPoint.CountListed(L(@"F:\other.mov"), ListOf(TWO_PASSES)));
    }

    static EntryPoint.RelinkList Unread(EntryPoint.RelinkList list)
    {
        EntryPoint.RelinkList copy = new EntryPoint.RelinkList();
        copy.Unreadable.AddRange(list.Unreadable);
        copy.UnreadableFiles.AddRange(list.UnreadableFiles);
        return copy;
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
        Check("only the clip whose new file is there changes", 1, EntryPoint.RelinkClipList(root, ListOf(MAP), Only(@"H:\Armory\dyelife.mov"), NoSizes).Moved);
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

        // Round 2, finding 2 and round 3, finding 41: the project's clip at
        // the reused R03 may be x or y (before and after the user settles
        // it), so no entry may give it a nameplate. x and y keep their paths
        // (so R03.mov stays a taken file name for the nameplate script's
        // fallback, and w in another folder can't be picked for it) and
        // have their nameplates set aside. w and v, another folder with the
        // same file names, are untouched.
        Dictionary<string, object> passes = EntryPoint.Json.Parse(@"{ ""format"": ""dodstudio-clip-manifest"", ""clips"": [
            { ""path"": ""H:\\m\\R02.mov"", ""player"": { ""name"": ""x-player"" }, ""nameplate"": ""P:\\x.png"" },
            { ""path"": ""H:\\m\\R03.mov"", ""player"": { ""name"": ""y-player"" }, ""nameplate"": ""P:\\y.png"" },
            { ""path"": ""H:\\n\\R03.mov"", ""player"": { ""name"": ""w-player"" }, ""nameplate"": ""P:\\w.png"" },
            { ""path"": ""H:\\n\\R04.mov"", ""player"": { ""name"": ""v-player"" }, ""nameplate"": ""P:\\v.png"" } ] }") as Dictionary<string, object>;
        EntryPoint.ClipListChange change = EntryPoint.RelinkClipList(passes, ListOf(TWO_PASSES), AllThere, NoSizes);
        Check("a clip at a reused name and one moving onto it are left off", "0|2|0", change.Moved + "|" + change.LeftOff + "|" + change.EarlierLeftOff);
        List<object> four = passes["clips"] as List<object>;
        Dictionary<string, object> xClip = four[0] as Dictionary<string, object>;
        Dictionary<string, object> yClip = four[1] as Dictionary<string, object>;
        Check("x keeps its path, its nameplate set aside", @"H:\m\R02.mov|False|P:\x.png", xClip["path"] + "|" + xClip.ContainsKey("nameplate") + "|" + xClip["nameplate_unsure"]);
        Check("y keeps its path, its nameplate set aside", @"H:\m\R03.mov|False|P:\y.png", yClip["path"] + "|" + yClip.ContainsKey("nameplate") + "|" + yClip["nameplate_unsure"]);
        Check("w and v in another folder keep path and nameplate", @"H:\n\R03.mov|P:\w.png|H:\n\R04.mov|P:\v.png",
            (four[2] as Dictionary<string, object>)["path"] + "|" + (four[2] as Dictionary<string, object>)["nameplate"] + "|" + (four[3] as Dictionary<string, object>)["path"] + "|" + (four[3] as Dictionary<string, object>)["nameplate"]);
        // Round 3, finding 44: a second run still counts them.
        EntryPoint.ClipListChange again = EntryPoint.RelinkClipList(passes, ListOf(TWO_PASSES), AllThere, NoSizes);
        Check("a second run changes nothing more and still counts the two left off", "0|0|2", again.Moved + "|" + again.LeftOff + "|" + again.EarlierLeftOff);
        Check("and the box line says they are from an earlier run", "a.dodstudio.json (2, 2 from an earlier run)", EntryPoint.LeftOffNote("a.dodstudio.json", again));
        Check("this run's are named plainly", "a.dodstudio.json (2)", EntryPoint.LeftOffNote("a.dodstudio.json", change));
        Check("a list giving every clip its nameplate has no line", null, EntryPoint.LeftOffNote("a.dodstudio.json", new EntryPoint.ClipListChange()));

        // Round 3, finding 42: every folder the nameplate script reads clip
        // lists from is searched too, not only the new files' folders.
        EntryPoint.RelinkList moved = ListOf(MAP);
        List<string> folders = EntryPoint.ClipListFolders(@"P:\proj\edit.veg", moved, L(@"H:\n\R03.mov"));
        Check("a project media folder that is no move's target, and the one above", true,
            folders.Contains(@"H:\n") && folders.Contains(@"H:\") && folders.Contains(@"P:\proj") && folders.Contains(@"H:\Armory"));
    }

    /// UpdateClipLists on real files (review of #1926, findings 9 and 11).
    static void ClipListFiles()
    {
        string dir = Path.Combine(Path.GetTempPath(), "dodstudio-relink-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            string original = "\uFEFF{\r\n  \"format\": \"dodstudio-clip-manifest\",\r\n  \"clips\": [ { \"path\": \"E:\\\\Unsorted\\\\dyelife_row11.mov\" } ]\r\n}\r\n";
            byte[] originalBytes = new UTF8Encoding(true).GetBytes(original.Substring(1));
            byte[] withBom = new byte[originalBytes.Length + 3];
            withBom[0] = 0xEF; withBom[1] = 0xBB; withBom[2] = 0xBF;
            Array.Copy(originalBytes, 0, withBom, 3, originalBytes.Length);
            EntryPoint.RelinkList list = ListOf(MAP);
            Predicate<string> there = Only(@"H:\Armory\dyelife.mov");

            // A plain run.
            string file = Path.Combine(dir, "a.dodstudio.json");
            File.WriteAllBytes(file, withBom);
            EntryPoint.Summed sum = new EntryPoint.Summed();
            List<string> failed = sum.ClipListsFailed;
            EntryPoint.UpdateClipLists(L(file), list, there, NoSizes, sum);
            Check("a plain run updates the list", "1|0", sum.ClipLists.Count + "|" + failed.Count);
            Check("the new list has the new path", true, File.ReadAllText(file).Contains("H:\\\\Armory\\\\dyelife.mov"));
            Check("the copy is the old list byte for byte", Convert.ToBase64String(withBom), Convert.ToBase64String(File.ReadAllBytes(file + ".before-relink")));
            Check("no temp file is left", false, File.Exists(file + ".relinking"));

            // An earlier copy is kept and -2 used.
            File.WriteAllBytes(file, withBom);
            EntryPoint.UpdateClipLists(L(file), list, there, NoSizes, sum);
            Check("an earlier copy is kept, the new one is -2", true, File.Exists(file + ".before-relink") && File.Exists(file + ".before-relink-2"));

            // A read-only list: left as it was, no copy left behind.
            string readOnly = Path.Combine(dir, "ro.dodstudio.json");
            File.WriteAllBytes(readOnly, withBom);
            File.SetAttributes(readOnly, FileAttributes.ReadOnly);
            failed.Clear();
            EntryPoint.UpdateClipLists(L(readOnly), list, there, NoSizes, sum);
            Check("a read-only list is reported", 1, failed.Count);
            Check("and left as it was", Convert.ToBase64String(withBom), Convert.ToBase64String(File.ReadAllBytes(readOnly)));
            Check("with no copy left behind", false, File.Exists(readOnly + ".before-relink"));
            Check("and no temp file", false, File.Exists(readOnly + ".relinking"));
            File.SetAttributes(readOnly, FileAttributes.Normal);

            // A list held open by another program (no sharing).
            string held = Path.Combine(dir, "held.dodstudio.json");
            File.WriteAllBytes(held, withBom);
            failed.Clear();
            using (FileStream hold = new FileStream(held, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            {
                EntryPoint.UpdateClipLists(L(held), list, there, NoSizes, sum);
            }
            Check("a list held open is reported", 1, failed.Count);
            Check("and left as it was", Convert.ToBase64String(withBom), Convert.ToBase64String(File.ReadAllBytes(held)));
            Check("with no copy left behind", false, File.Exists(held + ".before-relink"));

            // Held open with read and write sharing: File.Replace can't take
            // the list, the copy path updates it, and the temp file goes
            // (round 3, finding 45).
            string shared = Path.Combine(dir, "shared.dodstudio.json");
            File.WriteAllBytes(shared, withBom);
            failed.Clear();
            sum.ClipLists.Clear();
            using (FileStream hold = new FileStream(shared, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
            {
                EntryPoint.UpdateClipLists(L(shared), list, there, NoSizes, sum);
            }
            Check("a list open with sharing is updated", "1|0", sum.ClipLists.Count + "|" + failed.Count);
            Check("its copy is the old list byte for byte", Convert.ToBase64String(withBom), Convert.ToBase64String(File.ReadAllBytes(shared + ".before-relink")));
            Check("and no temp file is left on the copy path", false, File.Exists(shared + ".relinking"));

            // Held open for reading only (an editor): the copy is taken, the
            // write fails, and the unneeded copy is removed.
            string reading = Path.Combine(dir, "reading.dodstudio.json");
            File.WriteAllBytes(reading, withBom);
            failed.Clear();
            using (FileStream hold = new FileStream(reading, FileMode.Open, FileAccess.Read, FileShare.Read))
            {
                EntryPoint.UpdateClipLists(L(reading), list, there, NoSizes, sum);
            }
            Check("a list open for reading elsewhere is reported", 1, failed.Count);
            Check("with no copy left behind", false, File.Exists(reading + ".before-relink"));

            // One folder under two spellings is one folder (round 2, finding 7).
            List<string> folders = new List<string>();
            EntryPoint.AddFolder(folders, dir);
            EntryPoint.AddFolder(folders, dir.ToUpperInvariant().Replace('\\', '/'));
            Check("a folder under two spellings is added once", 1, folders.Count);
            Check("and its files found once", 1, EntryPoint.FilesIn(L(dir, dir.ToUpperInvariant()), "a.dodstudio.json").Count);

            // The report (round 2, finding 10).
            string report = Path.Combine(dir, "edit.relink-report.txt");
            Check("the report is written and named", "Every name is in " + report + ".", EntryPoint.WriteReport(report, "all names"));
            File.SetAttributes(report, FileAttributes.ReadOnly);
            Check("a report that can't be written is said", true, EntryPoint.WriteReport(report, "again").StartsWith("Couldn't write the full report to " + report));
            File.SetAttributes(report, FileAttributes.Normal);
        }
        finally
        {
            foreach (string f in Directory.GetFiles(dir)) File.SetAttributes(f, FileAttributes.Normal);
            Directory.Delete(dir, true);
        }
    }

    static void EndBox()
    {
        EntryPoint.Summed sum = new EntryPoint.Summed();
        sum.NotListed = 2;
        sum.OfflineNotListed.Add("song.wav");
        sum.Unsure.Add(@"R03.mov (H:\m\R03.mov or H:\m\R04.mov)");
        sum.Held.Add(@"R02.mov (belongs at H:\m\R03.mov)");
        sum.WrongFile.Add(@"R05.mov (H:\m\R06.mov)");
        sum.LeftUnused = 1;
        string text = EntryPoint.Summary(sum, new EntryPoint.RelinkList(), 12);
        Check("the end box names offline media not on the list", true, text.Contains("song.wav"));
        Check("the end box names an unsure clip with both files", true, text.Contains(@"R03.mov (H:\m\R03.mov or H:\m\R04.mov)"));
        Check("the end box names a held clip and where it belongs", true, text.Contains(@"R02.mov (belongs at H:\m\R03.mov)"));
        Check("the held line says what to do when the other clip is already right", true, text.Contains("If that other clip already shows the right video, use Project Media > right-click > Replace on this one"));
        sum.ClipListsLeftOff.Add("dod_highlights.dodstudio.json (1)");
        sum.UnusedEntries = 2;
        text = EntryPoint.Summary(sum, new EntryPoint.RelinkList(), 12);
        Check("the end box names a clip list with clips left off", true, text.Contains("get no nameplate from these clip lists") && text.Contains("dod_highlights.dodstudio.json (1)"));
        Check("and says to export the EDL again only after the last relink run (round 3, finding 43)", true, text.Contains("you have run this script for the last time, export the EDL again"));
        Check("unused entries are counted with the swapped-out ones", true, text.Contains("3 entries in Project Media are used by no clip"));
        Check("a clean run has no left-off line", false, EntryPoint.Summary(new EntryPoint.Summed(), new EntryPoint.RelinkList(), 12).Contains("no nameplate"));
        Check("the end box names a wrong-size file", true, text.Contains(@"R05.mov (H:\m\R06.mov)"));
        Check("the unused hint warns Remove All Unused Media takes more", true, text.Contains("also removes any other unused media"));
        Check("the end box names the script's revision", true, text.Contains("Script 2026-12-08c (#1526)"));

        EntryPoint.Summed many = new EntryPoint.Summed();
        for (int i = 1; i <= 30; i++) many.Unsure.Add("clip" + i.ToString("00") + ".mov");
        string box = EntryPoint.Summary(many, new EntryPoint.RelinkList(), 5);
        string report = EntryPoint.Summary(many, new EntryPoint.RelinkList(), int.MaxValue);
        Check("the box shows 5 and counts the rest", true, box.Contains("clip05.mov and 25 more") && !box.Contains("clip06.mov"));
        Check("the report names all 30", true, report.Contains("clip13.mov") && report.Contains("clip30.mov") && !report.Contains("25 more"));

        Check("the report goes beside the project", @"P:\proj\edit.relink-report.txt", EntryPoint.ReportPath(@"P:\proj\edit.veg", L()));
        Check("or beside the list read for a project never saved", @"H:\m\project.relink-report.txt", EntryPoint.ReportPath("", L(@"H:\m\x.relink.json")));
        Check("or nowhere", null, EntryPoint.ReportPath(null, L()));

        Check("each place not on disk is marked", @"P:\a.mov (not there) or Q:\b.mov", EntryPoint.OrNames(L(@"P:\a.mov", @"Q:\b.mov"), Only(@"Q:\b.mov")));
        Check("and when none is there it says so", @"P:\a.mov (not there); none of them is there now", EntryPoint.OrNames(L(@"P:\a.mov"), NoneThere));
        Check("no places is not known", "not known", EntryPoint.OrNames(L(), AllThere));

        // A list from before #1526 is named as such (finding 4).
        string dir = Path.Combine(Path.GetTempPath(), "dodstudio-relink-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            string oldList = Path.Combine(dir, "old.relink.json");
            string newList = Path.Combine(dir, "new.relink.json");
            File.WriteAllText(oldList, TWO_PASSES_OLD_STUDIO);
            File.WriteAllText(newList, TWO_PASSES);
            EntryPoint.RelinkList read = new EntryPoint.RelinkList();
            EntryPoint.ReadList(oldList, read);
            Check("a list from before #1526 is named in the end box", true, EntryPoint.Summary(new EntryPoint.Summed(), read, 12).Contains("Made by an older DoD Studio"));
            read = new EntryPoint.RelinkList();
            EntryPoint.ReadList(newList, read);
            Check("a new list isn't", false, EntryPoint.Summary(new EntryPoint.Summed(), read, 12).Contains("Made by an older DoD Studio"));
            Check("a box after a list was read says what Studio can't know (round 3, finding 47)", true, EntryPoint.Summary(new EntryPoint.Summed(), read, 12).Contains(EntryPoint.NAMES_NOT_SEEN));
            Check("a box with no list read doesn't", false, EntryPoint.Summary(new EntryPoint.Summed(), new EntryPoint.RelinkList(), 12).Contains(EntryPoint.NAMES_NOT_SEEN));
            Check("a new list isn't in the older format, so no question", 0, read.Older.Count);
            read = new EntryPoint.RelinkList();
            EntryPoint.ReadList(oldList, read);
            Check("an older list is asked about before any change (round 2, finding 1)", 1, read.Older.Count);
            Check("the question recommends exporting again, No the default", true, EntryPoint.OlderListText(read.Older).Contains("Recommended: No, then export the list again"));
            Check("stopping there says nothing changed", true, EntryPoint.OlderListStopText(read.Older).StartsWith("Nothing was changed."));
        }
        finally
        {
            Directory.Delete(dir, true);
        }
    }
}
