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

    static EntryPoint.Span Clip(double start, double length, double offset, double rate, string kills)
    {
        EntryPoint.Span span = new EntryPoint.Span();
        span.Start = start;
        span.Length = length;
        span.Offset = offset;
        span.Rate = rate;
        span.Kills = kills == null ? null : EntryPoint.ParseKills(kills);
        return span;
    }

    /// The markers as "<label>@<seconds>|...".
    static string Shown(List<EntryPoint.Mark> marks)
    {
        List<string> texts = new List<string>();
        foreach (EntryPoint.Mark mark in marks) texts.Add(mark.Label + "@" + Three(mark.At));
        return string.Join("|", texts.ToArray());
    }

    static EntryPoint.Mark MarkAt(double at, string label)
    {
        EntryPoint.Mark mark = new EntryPoint.Mark();
        mark.At = at;
        mark.Label = label;
        return mark;
    }

    const string FOUR = "v1/2.000,hs,K98/4.000,,MP40/6.000,hs,/9.500,,Garand";

    static void Lists()
    {
        List<EntryPoint.Kill> kills = EntryPoint.ParseKills(FOUR + "\r\n");
        Check("a list has each kill", 4, kills.Count);
        Check("its time", "9.500", Three(kills[3].Seconds));
        Check("a headshot", true, kills[0].Headshot);
        Check("not a headshot", false, kills[1].Headshot);
        Check("its weapon", "MP40", kills[1].Weapon);
        Check("no weapon", "", kills[2].Weapon);
        Check("a later format is not read", null, EntryPoint.ParseKills("v2/2.000,hs,K98"));
        Check("a version alone is not a list", null, EntryPoint.ParseKills("v1"));
        Check("a broken time is not a list", null, EntryPoint.ParseKills("v1/two,hs,K98"));
        Check("a field more is fine", 1, EntryPoint.ParseKills("v1/2.000,hs,K98,later").Count);
    }

    static void Labels()
    {
        List<EntryPoint.Kill> kills = EntryPoint.ParseKills(FOUR);
        Check("a headshot's label", "HS kill 1 of 4", EntryPoint.LabelOf(kills[0], 1, 4, false));
        Check("a kill's label", "Kill 2 of 4", EntryPoint.LabelOf(kills[1], 2, 4, false));
        Check("with its weapon", "HS kill 1 of 4, K98", EntryPoint.LabelOf(kills[0], 1, 4, true));
        Check("with no weapon known", "HS kill 3 of 4", EntryPoint.LabelOf(kills[2], 3, 4, true));
        foreach (string own in new string[] { "HS kill 1 of 4", "Kill 12 of 12", "HS kill 1 of 4, K98", "Kill 2 of 4, 30 Cal" })
            Check("its own label: " + own, true, EntryPoint.IsOwnLabel(own));
        foreach (string other in new string[] { "", null, "Beat", "Kill 2 of 4 sync here", "My HS kill 1 of 4", "kill 1 of 4", "Kill 1", "HS kill 1 of 4,K98" })
            Check("someone else's label: " + other, false, EntryPoint.IsOwnLabel(other));
    }

    static void Placing()
    {
        Check("a whole clip", "HS kill 1 of 4@12.000|Kill 2 of 4@14.000|HS kill 3 of 4@16.000|Kill 4 of 4@19.500",
            Shown(EntryPoint.MarksFor(Clip(10, 10, 0, 1, FOUR), FRAME, false)));
        Check("a trimmed clip keeps each kill's number", "Kill 2 of 4@11.000|HS kill 3 of 4@13.000",
            Shown(EntryPoint.MarksFor(Clip(10, 5, 3, 1, FOUR), FRAME, false)));
        Check("a clip at half speed", "HS kill 1 of 4@14.000|Kill 2 of 4@18.000",
            Shown(EntryPoint.MarksFor(Clip(10, 10, 0, 0.5, FOUR), FRAME, false)));
        Check("a kill on the first frame", "Kill 2 of 4@10.000",
            Shown(EntryPoint.MarksFor(Clip(10, 1, 4, 1, FOUR), FRAME, false)));
        Check("a kill on the frame after the end isn't in it", "",
            Shown(EntryPoint.MarksFor(Clip(10, 1, 3, 1, FOUR), FRAME, false)));

        EntryPoint.Span ramp = Clip(0, 20, 0, 1, FOUR);
        ramp.Velocity = delegate(double t) { return 0.5; };
        Check("a flat 50% curve is half speed", "4.000", Three(EntryPoint.TimeInEvent(ramp, 2, FRAME)));
        ramp.Rate = 2;
        Check("a curve and a rate together", "2.000", Three(EntryPoint.TimeInEvent(ramp, 2, FRAME)));
        ramp.Rate = 1;
        // 0% to 100% over 4 s, then 100%: the video is at t*t/8, then 2 + (t - 4).
        ramp.Velocity = delegate(double t) { return Math.Min(1, t / 4); };
        Check("on a ramp", "2.000", Three(EntryPoint.TimeInEvent(ramp, 0.5, FRAME)));
        Check("after a ramp", "6.000", Three(EntryPoint.TimeInEvent(ramp, 4, FRAME)));
        // Forward 3 s, then back: 2 s plays at 2 s and again at 4 s.
        ramp.Velocity = delegate(double t) { return t < 3 ? 1 : -1; };
        Check("played back and forth gives the first", "2.000", Three(EntryPoint.TimeInEvent(ramp, 2, FRAME)));
        Check("never reached", "-1.000", Three(EntryPoint.TimeInEvent(ramp, 4, FRAME)));
        // Trimmed in to 5 s and played backwards.
        EntryPoint.Span back = Clip(0, 4, 5, 1, FOUR);
        back.Velocity = delegate(double t) { return -1; };
        Check("backwards from a trim", "1.000", Three(EntryPoint.TimeInEvent(back, 4, FRAME)));
        Check("ahead of a clip played backwards", "-1.000", Three(EntryPoint.TimeInEvent(back, 6, FRAME)));
        // Stopped on the kill.
        back.Offset = 2;
        back.Velocity = delegate(double t) { return 0; };
        Check("a freeze on the kill", "0.000", Three(EntryPoint.TimeInEvent(back, 2, FRAME)));
        Check("a freeze elsewhere", "-1.000", Three(EntryPoint.TimeInEvent(back, 2.5, FRAME)));
    }

    static void Repeats()
    {
        List<EntryPoint.Mark> marks = new List<EntryPoint.Mark>();
        marks.Add(MarkAt(5.0, "Kill 1 of 2"));
        marks.Add(MarkAt(2.0, "HS kill 1 of 2"));
        marks.Add(MarkAt(2.01, "HS kill 1 of 2"));
        marks.Add(MarkAt(2.0, "HS kill 2 of 2"));
        Check("one marker for a kill on two tracks, and two for two kills at once",
            "HS kill 1 of 2@2.000|HS kill 2 of 2@2.000|Kill 1 of 2@5.000",
            Shown(EntryPoint.WithoutRepeats(marks, 2 * FRAME)));

        Dictionary<long, bool> taken = new Dictionary<long, bool>();
        taken[120] = true;
        taken[121] = true;
        Check("the next free frame", 122L, EntryPoint.FreeFrame(120, taken));
        Check("a free frame stays", 90L, EntryPoint.FreeFrame(90, taken));
        Check("a time's frame", 120L, EntryPoint.FrameOf(2.004, FRAME));
    }

    static void Reruns()
    {
        List<EntryPoint.Span> spans = new List<EntryPoint.Span>();
        spans.Add(Clip(10, 10, 0, 1, FOUR));
        spans.Add(Clip(30, 10, 0, 1, null));
        Check("over a clip with kill times", true, EntryPoint.Replaces(12, spans, false, FRAME));
        Check("over a clip without", false, EntryPoint.Replaces(32, spans, false, FRAME));
        Check("over no clip: it was moved or deleted", true, EntryPoint.Replaces(25, spans, false, FRAME));
        Check("over no selected clip", false, EntryPoint.Replaces(25, spans, true, FRAME));
        Check("over a selected clip", true, EntryPoint.Replaces(12, spans, true, FRAME));
        spans.Add(Clip(30, 10, 0, 1, FOUR));
        Check("over one of each", true, EntryPoint.Replaces(32, spans, false, FRAME));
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
            List<EntryPoint.Kill> kills;
            Check("an AVI with no list", EntryPoint.Found.NoTimes, EntryPoint.ReadKills(avi, lists, out kills));
            File.WriteAllText(Path.Combine(lists, HashOf(video) + ".txt"), FOUR);
            Check("an AVI with a list", EntryPoint.Found.Kills, EntryPoint.ReadKills(avi, lists, out kills));
            Check("its kills", 4, kills.Count);
            File.WriteAllText(Path.Combine(lists, HashOf(video) + ".txt"), "v9/later");
            Check("a list from a newer Studio", EntryPoint.Found.NewerFormat, EntryPoint.ReadKills(avi, lists, out kills));
            Check("a file that is gone", EntryPoint.Found.Unreadable, EntryPoint.ReadKills(Path.Combine(folder, "gone.mov"), lists, out kills));
            Check("no folder of lists", EntryPoint.Found.NoTimes, EntryPoint.ReadKills(avi, Path.Combine(folder, "none"), out kills));
        }
        finally
        {
            Directory.Delete(folder, true);
        }
    }

    static void Boxes()
    {
        EntryPoint.Summed sum = new EntryPoint.Summed();
        Check("the start window", "4 kills in 1 clip.", EntryPoint.StartText(4, 1, sum));
        sum.NoTimes.Add("old.mov");
        sum.SelectedOnly = true;
        Check("the start window with a skip", "1 kill in 2 selected clips. 1 clip will be skipped.", EntryPoint.StartText(1, 2, sum));
        sum.Added = 4;
        sum.Clips = 1;
        sum.Replaced = 2;
        string text = EntryPoint.Summary(sum);
        Check("what was added", true, text.StartsWith("Added 4 kill markers on 1 clip."));
        Check("what was replaced", true, text.Contains("Replaced 2 markers from an earlier run."));
        Check("what was skipped, by name", true, text.Contains("Skipped 1 clip with no kill times saved: old.mov."));
        foreach (string name in new string[] { "b", "c", "d", "e", "f", "g" }) sum.NoTimes.Add(name);
        Check("a long list is cut", true, EntryPoint.Summary(sum).Contains("Skipped 7 clips with no kill times saved: old.mov, b, c, d, e and 2 more."));
        Check("nothing added", true, EntryPoint.Summary(new EntryPoint.Summed()).StartsWith("No kill markers were added."));
    }

    public static int Main()
    {
        Lists();
        Labels();
        Placing();
        Repeats();
        Reruns();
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
