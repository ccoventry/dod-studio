/**
 * Tests for the kill marker script's reading and placing (part of #2067),
 * which need no VEGAS to run. Built and run by vegas\tests\run.ps1 with the
 * script, against VEGAS's own ScriptPortal.Vegas.dll (the script's other
 * code needs it to compile); exits non-zero when a case fails. The file
 * cases write only under a fresh folder in %TEMP%.
 */

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

public static class KillMarkersTest
{
    static int failures;

    const double FRAME = 1.0 / 60;

    static void Check(string name, object expected, object got)
    {
        if (Equals(expected, got)) { Console.WriteLine("ok    " + name); return; }
        failures++;
        Console.WriteLine("FAIL  " + name + ": expected " + expected + ", got " + got);
    }

    static string Three(double value)
    {
        return value.ToString("0.000", CultureInfo.InvariantCulture);
    }

    static List<EntryPoint.Kill> KillsOf(string text)
    {
        EntryPoint.KillList list;
        return EntryPoint.ParseKills(text, out list) == EntryPoint.Found.Kills ? list.Kills : null;
    }

    /// An event of a 10 s video; `kills` null for one that has none.
    static EntryPoint.Span Clip(double start, double length, double mediaStart, double rate, string kills)
    {
        EntryPoint.Span span = new EntryPoint.Span();
        span.File = kills == null ? "unknown.mov" : "clip.mov";
        span.Start = start;
        span.Length = length;
        span.MediaStart = mediaStart;
        span.Rate = rate;
        span.VideoLength = 10;
        span.Kills = kills == null ? null : KillsOf(kills);
        return span;
    }

    /// The markers as "<label>@<seconds>|...".
    static string Shown(List<EntryPoint.Mark> marks)
    {
        List<string> texts = new List<string>();
        foreach (EntryPoint.Mark mark in marks) texts.Add(EntryPoint.LabelOf(mark, false) + "@" + Three(mark.At));
        return string.Join("|", texts.ToArray());
    }

    static string When(EntryPoint.Span span, double videoSeconds)
    {
        double? at = EntryPoint.TimeInEvent(span, videoSeconds, FRAME);
        return at == null ? "not played" : Three(at.Value);
    }

    const string FOUR = "v1/10.000/2.000,hs,K98/4.000,,MP40/6.000,hs,/9.500,,Garand";
    const string ONE = "v1/10.000/2.000,,K98";

    static void Lists()
    {
        EntryPoint.KillList list;
        Check("a list is read", EntryPoint.Found.Kills, EntryPoint.ParseKills(FOUR + "\r\n", out list));
        Check("the video's length", "10.000", Three(list.VideoLength.Value));
        Check("a list has each kill", 4, list.Kills.Count);
        Check("its time", "9.500", Three(list.Kills[3].Seconds));
        Check("a headshot", true, list.Kills[0].Headshot);
        Check("not a headshot", false, list.Kills[1].Headshot);
        Check("its weapon", "MP40", list.Kills[1].Weapon);
        Check("no weapon", "", list.Kills[2].Weapon);
        Check("a field more is fine", EntryPoint.Found.Kills, EntryPoint.ParseKills("v1//2.000,hs,K98,later", out list));
        Check("no length", null, list.VideoLength);
        Check("a later format is a newer Studio's", EntryPoint.Found.NewerFormat, EntryPoint.ParseKills("v2/2.000,hs,K98", out list));
        foreach (string broken in new string[] { "v1", "v1/10.000", "v1//two,hs,K98", "v1/ten/2.000,hs,K98", "v1//2.000", "v1//-2.000,,", "v1//NaN,," })
            Check("damaged: " + broken, EntryPoint.Found.Damaged, EntryPoint.ParseKills(broken, out list));

        EntryPoint.ParseKills(FOUR, out list);
        Check("the video as it was", false, EntryPoint.WasRecut(list, 10.02));
        Check("cut by another program", true, EntryPoint.WasRecut(list, 7));
        Check("VEGAS doesn't say how long", false, EntryPoint.WasRecut(list, null));
        list.VideoLength = null;
        Check("the list doesn't say how long", false, EntryPoint.WasRecut(list, 7));
    }

    static void Labels()
    {
        List<EntryPoint.Mark> marks = EntryPoint.MarksFor(Clip(0, 10, 0, 1, FOUR), FRAME);
        Check("a headshot's label", "HS kill 1 of 4", EntryPoint.LabelOf(marks[0], false));
        Check("a kill's label", "Kill 2 of 4", EntryPoint.LabelOf(marks[1], false));
        Check("with its weapon", "HS kill 1 of 4, K98", EntryPoint.LabelOf(marks[0], true));
        Check("with no weapon known", "HS kill 3 of 4", EntryPoint.LabelOf(marks[2], true));

        List<EntryPoint.Span> spans = new List<EntryPoint.Span>();
        spans.Add(Clip(0, 10, 0, 1, "v1//2.000,,Karabiner"));
        Dictionary<string, bool> weapons = EntryPoint.WeaponNames(spans);
        Check("its own label", "HS kill 1 of 4", EntryPoint.LabelWithoutWeapon("HS kill 1 of 4", weapons));
        Check("with a weapon", "Kill 2 of 4", EntryPoint.LabelWithoutWeapon("Kill 2 of 4, 30 CAL", weapons));
        Check("with a weapon only the clip names", "Kill 2 of 4", EntryPoint.LabelWithoutWeapon("Kill 2 of 4, Karabiner", weapons));
        foreach (string other in new string[] { "", null, "Beat", "Kill 2 of 4 sync here", "HS kill 2 of 4, sync the drop here", "Kill 1 of 3, K98 slow-mo", "My HS kill 1 of 4", "kill 1 of 4", "Kill 1", "HS kill 1 of 4,K98", "Kill 1 of 4, " })
            Check("someone else's label: " + other, null, EntryPoint.LabelWithoutWeapon(other, weapons));
    }

    static void Placing()
    {
        Check("an offset at normal speed", 1.5, EntryPoint.MediaStart(1.5, 1, 0));
        Check("an offset at half speed is half the video", 1.5, EntryPoint.MediaStart(3, 0.5, 0));
        Check("an offset at double speed is twice the video", 2.0, EntryPoint.MediaStart(1, 2, 0));
        Check("a subclip's start is the video's own time", 5.5, EntryPoint.MediaStart(1, 0.5, 5));

        Check("a whole clip", "HS kill 1 of 4@12.000|Kill 2 of 4@14.000|HS kill 3 of 4@16.000|Kill 4 of 4@19.500",
            Shown(EntryPoint.MarksFor(Clip(10, 10, 0, 1, FOUR), FRAME)));
        Check("a trimmed clip keeps each kill's number", "Kill 2 of 4@11.000|HS kill 3 of 4@13.000",
            Shown(EntryPoint.MarksFor(Clip(10, 5, 3, 1, FOUR), FRAME)));
        Check("a clip at half speed", "HS kill 1 of 4@14.000|Kill 2 of 4@18.000",
            Shown(EntryPoint.MarksFor(Clip(10, 10, 0, 0.5, FOUR), FRAME)));
        Check("trimmed, then at half speed", "HS kill 1 of 4@11.000|Kill 2 of 4@15.000|HS kill 3 of 4@19.000",
            Shown(EntryPoint.MarksFor(Clip(10, 10, EntryPoint.MediaStart(3, 0.5, 0), 0.5, FOUR), FRAME)));
        Check("a kill on the first frame", "Kill 2 of 4@10.000",
            Shown(EntryPoint.MarksFor(Clip(10, 1, 4, 1, FOUR), FRAME)));
        Check("a kill on the frame after the end isn't in it", "",
            Shown(EntryPoint.MarksFor(Clip(10, 1, 3, 1, FOUR), FRAME)));
        const string AT_END = "v1/10.000/10.000,,K98";
        Check("a kill on the video's end is on its last frame", "Kill 1 of 1@" + Three(10 - FRAME),
            Shown(EntryPoint.MarksFor(Clip(0, 10, 0, 1, AT_END), FRAME)));
        Check("and at double speed", "Kill 1 of 1@" + Three(5 - FRAME),
            Shown(EntryPoint.MarksFor(Clip(0, 5, 0, 2, AT_END), FRAME)));
        Check("but not in a clip cut before it", "", Shown(EntryPoint.MarksFor(Clip(0, 9, 0, 1, AT_END), FRAME)));
        Check("nor one past the video's end", "", Shown(EntryPoint.MarksFor(Clip(0, 20, 0, 1, "v1//10.400,,K98"), FRAME)));
        // VEGAS's length a frame short of the saved one, at full and quarter speed.
        foreach (double rate in new double[] { 1, 0.25 })
        {
            EntryPoint.Span shorter = Clip(0, 10 / rate, 0, rate, AT_END);
            shorter.VideoLength = 10 - FRAME;
            Check("a video a frame short, at speed " + rate, 1, EntryPoint.MarksFor(shorter, FRAME).Count);
        }
        // 3 to 5 s of the video, drawn out to 8 s.
        EntryPoint.Span part = Clip(0, 8, 3, 1, FOUR);
        part.PartStart = 3;
        part.PartEnd = 5;
        Check("a subclip has only the kills in it", "Kill 2 of 4@1.000", Shown(EntryPoint.MarksFor(part, FRAME)));
        // A 4x clip split a hair after a kill: exactly one of the pieces has it.
        const string AT_SPLIT = "v1/10.000/4.000,,K98";
        for (int i = -4; i <= 4; i++)
        {
            double split = 1 + i * 0.0002;
            int got = EntryPoint.MarksFor(Clip(0, split, 0, 4, AT_SPLIT), FRAME).Count + EntryPoint.MarksFor(Clip(split, 1, split * 4, 4, AT_SPLIT), FRAME).Count;
            Check("a kill at a split, " + i, 1, got);
        }
    }

    static void Curves()
    {
        EntryPoint.Span ramp = Clip(0, 20, 0, 1, FOUR);
        ramp.Velocity = delegate(double t) { return 0.5; };
        Check("a flat 50% curve is half speed", "4.000", When(ramp, 2));
        ramp.Rate = 2;
        Check("a curve and a rate together", "2.000", When(ramp, 2));
        ramp.Rate = 1;
        // 0% to 100% over 4 s, then 100%: the video is at t*t/8, then 2 + (t - 4).
        ramp.Velocity = delegate(double t) { return Math.Min(1, t / 4); };
        Check("on a ramp", "2.000", When(ramp, 0.5));
        Check("after a ramp", "6.000", When(ramp, 4));
        // Forward 3 s, then back: 2 s plays at 2 s and again at 4 s.
        ramp.Velocity = delegate(double t) { return t < 3 ? 1 : -1; };
        Check("played back and forth gives the first", "2.000", When(ramp, 2));
        Check("never reached", "not played", When(ramp, 4));
        // Trimmed in to 5 s and played backwards.
        EntryPoint.Span back = Clip(0, 4, 5, 1, FOUR);
        back.Velocity = delegate(double t) { return -1; };
        Check("backwards from a trim", "1.000", When(back, 4));
        Check("ahead of a clip played backwards", "not played", When(back, 6));
        // Stopped on the kill.
        back.MediaStart = 2;
        back.Velocity = delegate(double t) { return 0; };
        Check("a freeze on the kill", "0.000", When(back, 2));
        Check("a freeze elsewhere", "not played", When(back, 2.5));
    }

    // ---- The plan -------------------------------------------------------

    static EntryPoint.Plan PlanOf(EntryPoint.Span[] others, string[] old, params EntryPoint.Span[] spans)
    {
        List<EntryPoint.OldMark> marks = new List<EntryPoint.OldMark>();
        foreach (string text in old)
        {
            EntryPoint.OldMark mark = new EntryPoint.OldMark();
            mark.Label = text.Substring(0, text.LastIndexOf('@'));
            mark.At = double.Parse(text.Substring(text.LastIndexOf('@') + 1), CultureInfo.InvariantCulture);
            marks.Add(mark);
        }
        return EntryPoint.PlanFor(new List<EntryPoint.Span>(spans), others == null ? null : new List<EntryPoint.Span>(others), marks, FRAME);
    }

    static string Removed(EntryPoint.Plan plan)
    {
        List<string> places = new List<string>();
        foreach (int place in plan.Remove) places.Add(place.ToString(CultureInfo.InvariantCulture));
        return string.Join(",", places.ToArray());
    }

    static void Plans()
    {
        string[] none = new string[0];
        EntryPoint.Span clip = Clip(0, 10, 0, 1, FOUR);
        EntryPoint.Plan plan = PlanOf(null, none, clip, Clip(0, 10, 0, 1, FOUR), Clip(0, 10, 0, 1, FOUR));
        Check("a clip on three tracks is marked once", 4, plan.Add.Count);
        Check("its kills are counted once", 4, plan.Shared);
        Check("as one clip", 1, plan.Clips);
        Check("two kills at once are a frame apart", "HS kill 1 of 2@2.000|HS kill 2 of 2@2.017",
            Shown(PlanOf(null, none, Clip(0, 10, 0, 1, "v1//2.000,hs,/2.000,hs,")).Add));

        string[] before = { "HS kill 1 of 4@2", "Kill 2 of 4, MP40@4", "Beat@6", "HS kill 3 of 4, sync here@7", "Kill 4 of 4@40" };
        plan = PlanOf(null, before, clip);
        Check("a rerun takes its own markers, wherever they are", "0,1,4", Removed(plan));
        Check("and steps past the user's", "HS kill 1 of 4@2.000|Kill 2 of 4@4.000|HS kill 3 of 4@6.017|Kill 4 of 4@9.500", Shown(plan.Add));

        // The clip moved to 20 s, under an hour of overlay that has no kills.
        EntryPoint.Span overlay = Clip(0, 3600, 0, 1, null);
        plan = PlanOf(null, new string[] { "HS kill 1 of 4@2", "Kill 1 of 3@50" }, Clip(20, 10, 0, 1, FOUR), overlay);
        Check("an overlay doesn't keep a moved clip's old marker", "0", Removed(plan));
        Check("but one no clip here could have stays", 1, plan.Kept);
        plan = PlanOf(null, new string[] { "Kill 1 of 3@50" }, overlay);
        Check("a clip that can't be read keeps its markers", 1, plan.Kept);

        plan = PlanOf(null, new string[] { "HS kill 1 of 4@2" }, Clip(0, 0.5, 0, 1, FOUR));
        Check("every kill trimmed off: the old markers go", "0", Removed(plan));
        Check("and it says so", 1, plan.AllTrimmed);
        Check("and none is added", 0, plan.Add.Count);
        plan = PlanOf(null, none, Clip(0, 0.5, 0, 1, FOUR), Clip(10, 3, 0, 1, FOUR));
        Check("a clip in pieces isn't trimmed off while one has a kill", 0, plan.AllTrimmed);

        // Reversed after a run: its kills are known, not where they play.
        EntryPoint.Span reversed = Clip(0, 10, 0, 1, FOUR);
        reversed.Unplaceable = true;
        plan = PlanOf(null, new string[] { "HS kill 1 of 4@2" }, reversed);
        Check("a reversed clip's old markers go", "0", Removed(plan));
        Check("and it gets none", 0, plan.Add.Count);
        Selected();
    }

    /// Runs on selected clips: the first argument has the clips left alone.
    static void Selected()
    {
        EntryPoint.Span[] apart = { Clip(100, 10, 0, 1, FOUR) };
        EntryPoint.Plan plan = PlanOf(apart, new string[] { "Kill 1 of 1@2", "HS kill 1 of 4@3", "Kill 1 of 1@50" }, Clip(0, 10, 0, 1, ONE));
        Check("with clips selected, only their own markers go", "0", Removed(plan));
        Check("and the others aren't called left over", 0, plan.Kept);

        // Cut on the second kill, the first piece selected.
        EntryPoint.Span first = Clip(0, 4, 0, 1, FOUR);
        EntryPoint.Span[] second = { Clip(4, 6, 4, 1, FOUR) };
        plan = PlanOf(second, new string[] { "HS kill 1 of 4@2", "Kill 2 of 4@4", "HS kill 3 of 4@6" }, first);
        Check("the marker on a cut is the next piece's", "0", Removed(plan));
        Check("and the piece gets its own back", "HS kill 1 of 4@2.000", Shown(plan.Add));

        // Two clips with four kills each, the second a second later.
        EntryPoint.Span[] overlapping = { Clip(1, 10, 0, 1, FOUR) };
        string[] both = { "HS kill 1 of 4@2", "HS kill 1 of 4@3", "Kill 2 of 4@4", "Kill 2 of 4@5" };
        plan = PlanOf(overlapping, both, Clip(0, 10, 0, 1, FOUR));
        Check("an overlapping clip keeps its markers", "0,2", Removed(plan));

        // The first piece slipped 6 frames later into the video since, so it
        // plays the kill just ahead of the cut too.
        plan = PlanOf(second, new string[] { "HS kill 1 of 4@2", "Kill 2 of 4@4" }, Clip(0, 4, 0.1, 1, FOUR));
        Check("a slipped piece leaves the next piece's marker", "0", Removed(plan));
        Check("and adds its own ahead of it", "HS kill 1 of 4@1.900|Kill 2 of 4@3.900", Shown(plan.Add));

        // A second capture 5 frames later on another track, nothing moved.
        EntryPoint.Span[] later = { Clip(5 * FRAME, 10, 0, 1, ONE) };
        string[] captures = { "Kill 1 of 1@2", "Kill 1 of 1@" + Three(2 + 5 * FRAME) };
        Check("a capture a few frames later keeps its marker", "0", Removed(PlanOf(later, captures, Clip(0, 10, 0, 1, ONE))));
        // The selected one moved off by 8 frames: its old marker goes, though
        // the other clip has that kill near it.
        Check("a moved clip's old marker goes", "0", Removed(PlanOf(later, captures, Clip(-8 * FRAME, 10, 0, 1, ONE))));

        // A HUD pass right on top, not selected: the same kills, put back.
        EntryPoint.Span[] hud = { Clip(0, 10, 0, 1, FOUR) };
        plan = PlanOf(hud, new string[] { "HS kill 1 of 4@2" }, Clip(0, 10, 0, 1, FOUR));
        Check("a kill both have is replaced", "0", Removed(plan));

        // Both kills on the clip's last frame: the second marker sits past it.
        EntryPoint.Span last = Clip(0, 10, 0, 1, "v1/10.000/10.000,,/10.000,,");
        plan = PlanOf(new EntryPoint.Span[0], new string[] { "Kill 1 of 2@" + Three(10 - FRAME), "Kill 2 of 2@10" }, last);
        Check("two kills on the last frame don't double", "0,1", Removed(plan));
    }

    static void Frames()
    {
        Dictionary<long, bool> taken = new Dictionary<long, bool>();
        taken[120] = true;
        taken[121] = true;
        Check("the next free frame", 122L, EntryPoint.FreeFrame(120, taken));
        Check("a free frame stays", 90L, EntryPoint.FreeFrame(90, taken));
        Check("a time's frame", 120L, EntryPoint.FrameOf(2.004, FRAME));
    }

    // ---- Files ----------------------------------------------------------

    static byte[] Join(params byte[][] parts)
    {
        List<byte> all = new List<byte>();
        foreach (byte[] part in parts) all.AddRange(part);
        return all.ToArray();
    }

    static byte[] Word(long n)
    {
        return new byte[] { (byte)(n >> 24), (byte)(n >> 16), (byte)(n >> 8), (byte)n };
    }

    static byte[] Utf8(string text)
    {
        return Encoding.UTF8.GetBytes(text);
    }

    static byte[] Atom(byte[] kind, params byte[][] body)
    {
        byte[] all = Join(body);
        return Join(Word(all.Length + 8), kind, all);
    }

    static byte[] Atom(string kind, params byte[][] body)
    {
        return Atom(Encoding.ASCII.GetBytes(kind), body);
    }

    /// A MOV's metadata as FFmpeg's `-movflags use_metadata_tags` writes it.
    static byte[] Meta(string[] names, string[] values, bool versioned)
    {
        List<byte> keys = new List<byte>(Join(Word(0), Word(names.Length)));
        List<byte> ilst = new List<byte>();
        for (int i = 0; i < names.Length; i++)
        {
            keys.AddRange(Atom("mdta", Utf8(names[i])));
            ilst.AddRange(Atom(Word(i + 1), Atom("data", Word(1), Word(0), Utf8(values[i]))));
        }
        byte[] children = Join(Atom("hdlr", new byte[25]), Atom("keys", keys.ToArray()), Atom("ilst", ilst.ToArray()));
        return versioned ? Atom("meta", Word(0), children) : Atom("meta", children);
    }

    static string TagOf(byte[] file, string key)
    {
        using (MemoryStream stream = new MemoryStream(file)) return EntryPoint.ReadMovTag(stream, key);
    }

    static void Tags()
    {
        string[] names = { "dodstudio_clip", "dodstudio_kills" };
        string[] values = { "v1/s/take0000/1/all", FOUR };
        byte[] start = Join(Atom("ftyp", Utf8("qt  ")), Atom("mdat", new byte[5000]));
        byte[] mvhd = Atom("mvhd", new byte[100]);
        Check("in a MOV", FOUR, TagOf(Join(start, Atom("moov", mvhd, Atom("udta", Meta(names, values, false)))), "dodstudio_kills"));
        Check("in an MP4", FOUR, TagOf(Join(start, Atom("moov", mvhd, Atom("udta", Meta(names, values, true)))), "dodstudio_kills"));
        Check("straight in moov", FOUR, TagOf(Join(start, Atom("moov", Meta(names, values, true))), "dodstudio_kills"));
        Check("a key that isn't there", null, TagOf(Join(start, Atom("moov", Atom("udta", Meta(names, values, false)))), "dodstudio_kill"));
        Check("no tags at all", null, TagOf(Join(start, Atom("moov", mvhd)), "dodstudio_kills"));
        Check("not a MOV", null, TagOf(Utf8("RIFF....AVI LIST and so on"), "dodstudio_kills"));
        Check("an empty file", null, TagOf(new byte[0], "dodstudio_kills"));
        Check("a cut-off MOV", null, TagOf(Join(start, Word(5000), Utf8("moov"), new byte[40]), "dodstudio_kills"));
        // A big video's mdat: size 1, then the size in 64 bits.
        byte[] bigMdat = Join(Word(1), Utf8("mdat"), Word(0), Word(316), new byte[300]);
        Check("after a 64-bit atom", FOUR, TagOf(Join(bigMdat, Atom("moov", Atom("udta", Meta(names, values, false)))), "dodstudio_kills"));
    }

    static string HashOf(byte[] bytes)
    {
        using (MemoryStream stream = new MemoryStream(bytes)) return EntryPoint.ContentHash(stream);
    }

    static void Hashes()
    {
        // SHA-256 of "abc", as published with the standard: a small file is hashed whole.
        Check("a small file", "ba7816bf8f01cfea414140de5dae2223", HashOf(Utf8("abc")));
        const int MB = 1024 * 1024;
        byte[] big = new byte[3 * MB];
        for (int i = 0; i < big.Length; i++) big[i] = (byte)(i * 31 / 7);
        byte[] ends = new byte[2 * MB];
        Array.Copy(big, 0, ends, 0, MB);
        Array.Copy(big, 2 * MB, ends, MB, MB);
        Check("a big file by its first and last MB", HashOf(ends), HashOf(big));
    }

    static void Files()
    {
        string folder = Path.Combine(Path.GetTempPath(), "dodstudio-kill-markers-" + Guid.NewGuid().ToString("N"));
        string lists = Path.Combine(folder, "clip_kills");
        Directory.CreateDirectory(lists);
        try
        {
            string avi = Path.Combine(folder, "take.avi");
            byte[] video = Utf8("RIFF an AVI's bytes");
            File.WriteAllBytes(avi, video);
            EntryPoint.KillList list;
            Check("an AVI with no list", EntryPoint.Found.NoTimes, EntryPoint.ReadKills(avi, lists, out list));
            string listed = Path.Combine(lists, HashOf(video) + ".txt");
            File.WriteAllText(listed, FOUR);
            Check("an AVI with a list", EntryPoint.Found.Kills, EntryPoint.ReadKills(avi, lists, out list));
            Check("its kills", 4, list.Kills.Count);
            File.WriteAllText(listed, "v9/later");
            Check("a list from a newer Studio", EntryPoint.Found.NewerFormat, EntryPoint.ReadKills(avi, lists, out list));
            Check("a file that is gone", EntryPoint.Found.Unreadable, EntryPoint.ReadKills(Path.Combine(folder, "gone.mov"), lists, out list));
            Check("no folder of lists", EntryPoint.Found.NoTimes, EntryPoint.ReadKills(avi, Path.Combine(folder, "none"), out list));
        }
        finally
        {
            Directory.Delete(folder, true);
        }
    }

    static void Boxes()
    {
        List<string> files = new List<string>(new string[] { "D:\\raw\\b0\\take0000\\all\\video.mp4", "D:\\raw\\b1\\take0000\\all\\video.mp4", "D:\\clips\\a.mov" });
        EntryPoint.SkippedFiles skipped = new EntryPoint.SkippedFiles();
        EntryPoint.Plan plan = PlanOf(null, new string[] { "Kill 2 of 4@4", "Kill 2 of 9@5" }, Clip(0, 10, 0, 1, FOUR));
        Check("the start window", "4 kill markers to add on 1 clip.\n2 markers from an earlier run will be replaced.", EntryPoint.StartText(plan, skipped, false));
        skipped.Add(EntryPoint.Found.NoTimes, "D:\\clips\\old.mov");
        skipped.Add(EntryPoint.Found.NoTimes, "D:/clips/OLD.mov");
        Check("the start window with a skip", true, EntryPoint.StartText(plan, skipped, true).EndsWith("\n1 clip can't be marked: the end box says why."));
        string text = EntryPoint.Summary(plan, skipped, files);
        Check("what was added", true, text.StartsWith("Added 4 kill markers on 1 clip."));
        Check("what was replaced", true, text.Contains("Replaced 2 markers from an earlier run."));
        Check("what was skipped, by name", true, text.Contains("Skipped 1 clip with no kill times saved: old.mov. A clip captured"));

        plan = PlanOf(null, new string[] { "Kill 2 of 4@4" }, Clip(0, 0.5, 0, 1, FOUR));
        Check("the start window with only old markers to clear", "No kill markers to add.\n1 marker from an earlier run will be removed.", EntryPoint.StartText(plan, new EntryPoint.SkippedFiles(), false));
        text = EntryPoint.Summary(plan, new EntryPoint.SkippedFiles(), files);
        Check("nothing added", true, text.StartsWith("No kill markers were added."));
        Check("old ones removed", true, text.Contains("Removed 1 marker from an earlier run."));
        Check("every kill trimmed off", true, text.Contains("1 clip has every kill trimmed off."));

        Check("names that repeat show their folders", "b0\\take0000\\all\\video.mp4, b1\\take0000\\all\\video.mp4, a.mov", EntryPoint.Names(files, files));
        Check("one of them alone still does", "b1\\take0000\\all\\video.mp4", EntryPoint.Names(files.GetRange(1, 1), files));
        foreach (string name in new string[] { "b", "c", "d", "e" }) files.Add("D:\\" + name + ".mov");
        Check("a long list is cut", true, EntryPoint.Names(files, files).EndsWith("a.mov, b.mov, c.mov and 2 more"));
    }

    public static int Main()
    {
        Lists();
        Labels();
        Placing();
        Curves();
        Plans();
        Frames();
        Tags();
        Hashes();
        Files();
        Boxes();
        Check("a video by its extension, in capitals too", true, EntryPoint.IsVideoFile("D:\\clips\\a.MOV"));
        Check("a picture is no clip", false, EntryPoint.IsVideoFile("D:\\plates\\a.png"));
        Console.WriteLine(failures == 0 ? "All passed." : failures + " failed.");
        return failures == 0 ? 0 : 1;
    }
}
