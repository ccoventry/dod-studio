/**
 * [DoD Studio] Kill Markers (part of #2067), a VEGAS Pro 21 script.
 *
 * Puts a marker on the timeline at every kill in DoD Studio's clips, labelled
 * like "HS kill 2 of 4" (HS: a headshot), with the weapon too when you tick it.
 *
 * Nothing to export: DoD Studio saves where the kills are with each clip it
 * makes. A MOV or MP4 it rendered holds them inside the file; for an AVI, an
 * MKV or a video OBS recorded they are in DoD Studio's app data on this PC,
 * found by the video's content, so a renamed or moved clip still works. How
 * to use it: docs/vegas_kill_markers.md.
 *
 * With some clips selected it does only those; with none selected, every
 * clip. A kill trimmed off a clip gets no marker, and a slowed, sped up or
 * velocity-curved clip has its markers where the kills play.
 *
 * Running it again replaces its own markers (told by their labels) and leaves
 * every other marker alone. Markers don't follow a clip you move or retime
 * afterwards: run it again.
 *
 * It never saves the project. Everything it does is one undo step
 * (Edit > Undo "DoD Studio kill markers", or Ctrl+Z).
 */

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows.Forms;
using ScriptPortal.Vegas;

public class EntryPoint
{
    // The metadata key a MOV or MP4 holds its kill times under, and the
    // folder in DoD Studio's app data that has them for other files: both as
    // Studio writes them (native/src/hlcr/kill_times.rs and kill_list.rs).
    const string KILLS_KEY = "dodstudio_kills";
    const string APP_FOLDER = "dod-studio";
    const string LIST_FOLDER = "clip_kills";

    // What a kill list starts with, and how it marks a headshot.
    const string LIST_VERSION = "v1";
    const string HEADSHOT = "hs";

    // How many bytes of each end of a video its content hash covers, and how
    // many hex characters are kept (native/src/hlcr/clip_id/fingerprint.rs).
    const long HASH_END_BYTES = 1024 * 1024;
    const int HASH_HEX_CHARS = 32;

    // MOV atoms looked at in one container before the file is given up on,
    // and the biggest tag list read (native/src/hlcr/clip_id/mov_tags.rs).
    const int MAX_ATOMS = 4096;
    const long MAX_TAG_BYTES = 1024 * 1024;

    // The files that can be a DoD Studio clip. Anything else on the timeline
    // (nameplate pictures, music) isn't counted as a clip without kill times.
    static readonly string[] VIDEO_EXTENSIONS = { ".mov", ".mp4", ".m4v", ".avi", ".mkv" };

    // The same kill on two tracks (a HUD pass over its clip, a second
    // capture of it) gets one marker when the two fall within this many frames.
    const double SAME_KILL_FRAMES = 2.0;

    // A marker wanted on a frame that already has one goes on the next free
    // frame, at most this many on: VEGAS keeps one marker a frame, and one
    // bullet can kill two.
    const int FREE_FRAME_TRIES = 10;

    // How many file names the end box lists before "and N more".
    const int NAMES_SHOWN = 5;

    const string UNDO_NAME = "DoD Studio kill markers";
    const string TITLE = "[DoD Studio] Kill Markers";

    /// This script's own labels, with or without a weapon: "Kill 1 of 2",
    /// "HS kill 2 of 4, K98". Never broader: a marker it matches is one a
    /// rerun removes.
    static readonly Regex OWN_LABEL = new Regex(@"^(Kill|HS kill) \d+ of \d+(, [^\r\n]{1,40})?$");

    /// One kill of a clip: where in the video, and what it was.
    internal class Kill
    {
        public double Seconds;
        public bool Headshot;
        // Empty when the list names none.
        public string Weapon;
    }

    /// A clip on the timeline as the marking sees it. Times in seconds.
    internal class Span
    {
        public double Start;
        public double Length;
        // Where in the video the event starts.
        public double Offset;
        public double Rate;
        // The velocity curve's value (1 = 100%) at a time from the event's
        // start; null without a curve.
        public Converter<double, double> Velocity;
        // The clip's kills; null when it has none saved.
        public List<Kill> Kills;
    }

    /// A marker to add.
    internal class Mark
    {
        public double At;
        public string Label;
    }

    /// What a run did, for the end box.
    internal class Summed
    {
        public int Added;
        public int Clips;
        public int Replaced;
        public int SamePlace;
        public bool SelectedOnly;
        // Files, once each, by why they got no markers.
        public List<string> NoTimes = new List<string>();
        public List<string> NewerFormat = new List<string>();
        public List<string> Unreadable = new List<string>();
        public List<string> Subclips = new List<string>();
        // Files whose every kill is trimmed off their events.
        public int AllTrimmed;
    }

    /// Why a file has no kills to give.
    internal enum Found { Kills, NoTimes, NewerFormat, Unreadable }

    /// What the start window says and gives back: whether to go on, and
    /// whether to add the weapon.
    internal class Choice
    {
        public bool Go;
        public bool Weapon;
    }

    public void FromVegas(Vegas vegas)
    {
        Run(vegas, KillFolder(), Ask, Say);
    }

    /// The whole run. `ask` shows what was found and returns the choice;
    /// `show` shows the end box (both are windows in VEGAS).
    internal static void Run(Vegas vegas, string killFolder, Converter<string, Choice> ask, Action<string> show)
    {
        Project project = vegas.Project;
        Summed sum = new Summed();
        List<VideoEvent> events = ClipsToDo(project, out sum.SelectedOnly);
        if (events.Count == 0)
        {
            show("There are no video clips on the timeline.");
            return;
        }
        Dictionary<string, List<Kill>> known = new Dictionary<string, List<Kill>>();
        List<Span> spans = new List<Span>();
        Dictionary<string, List<Span>> byFile = new Dictionary<string, List<Span>>();
        foreach (VideoEvent ev in events)
        {
            string path = MediaPath(ev);
            string key = PathKey(path);
            if (!known.ContainsKey(key)) known[key] = KillsFor(path, killFolder, sum);
            double subclipStart;
            bool placeable = SubclipStart(ev.ActiveTake.Media, out subclipStart);
            if (known[key] != null && !placeable) AddOnce(sum.Subclips, Path.GetFileName(path));
            Span span = SpanOf(ev, subclipStart, placeable ? known[key] : null);
            spans.Add(span);
            if (span.Kills == null) continue;
            if (!byFile.ContainsKey(key)) byFile[key] = new List<Span>();
            byFile[key].Add(span);
        }

        int kills = 0;
        foreach (string key in byFile.Keys) kills += known[key].Count;
        if (kills == 0)
        {
            show(Summary(sum));
            return;
        }
        Choice choice = ask(StartText(kills, byFile.Count, sum));
        if (choice == null || !choice.Go) return;

        double frame = 1.0 / Math.Max(1.0, project.Video.FrameRate);
        List<Mark> marks = new List<Mark>();
        foreach (List<Span> pieces in byFile.Values)
        {
            List<Mark> own = new List<Mark>();
            foreach (Span piece in pieces) own.AddRange(MarksFor(piece, frame, choice.Weapon));
            if (own.Count == 0) sum.AllTrimmed++;
            else sum.Clips++;
            marks.AddRange(own);
        }
        int before = marks.Count;
        marks = WithoutRepeats(marks, SAME_KILL_FRAMES * frame);
        sum.SamePlace = before - marks.Count;
        // Nothing to put in their place: an earlier run's markers stay.
        if (marks.Count == 0)
        {
            show(Summary(sum));
            return;
        }

        using (UndoBlock undo = new UndoBlock(project, UNDO_NAME))
        {
            List<Marker> old = new List<Marker>();
            Dictionary<long, bool> taken = new Dictionary<long, bool>();
            foreach (Marker marker in project.Markers)
            {
                double at = marker.Position.ToMilliseconds() / 1000.0;
                if (IsOwnLabel(marker.Label) && Replaces(at, spans, sum.SelectedOnly, frame)) old.Add(marker);
                else taken[FrameOf(at, frame)] = true;
            }
            foreach (Marker marker in old) project.Markers.Remove(marker);
            sum.Replaced = old.Count;
            foreach (Mark mark in marks)
            {
                long at = FreeFrame(FrameOf(mark.At, frame), taken);
                taken[at] = true;
                project.Markers.Add(new Marker(Timecode.FromSeconds(at * frame), mark.Label));
                sum.Added++;
            }
        }
        show(Summary(sum));
    }

    // ---- What is on the timeline ----------------------------------------

    /// The selected clips, or every one when none is selected.
    static List<VideoEvent> ClipsToDo(Project project, out bool selectedOnly)
    {
        List<VideoEvent> all = new List<VideoEvent>();
        foreach (Track track in project.Tracks)
        {
            if (!track.IsVideo()) continue;
            foreach (TrackEvent ev in track.Events)
            {
                VideoEvent video = ev as VideoEvent;
                if (video != null && IsVideoFile(MediaPath(video))) all.Add(video);
            }
        }
        List<VideoEvent> selected = all.FindAll(delegate(VideoEvent video) { return video.Selected; });
        selectedOnly = selected.Count > 0;
        return selectedOnly ? selected : all;
    }

    /// The file an event plays, or null for generated media and empty events.
    static string MediaPath(VideoEvent ev)
    {
        Take take = ev.ActiveTake;
        if (take == null || take.Media == null || take.Media.IsGenerated()) return null;
        string path = take.Media.FilePath;
        return string.IsNullOrEmpty(path) ? null : path;
    }

    internal static bool IsVideoFile(string path)
    {
        if (string.IsNullOrEmpty(path)) return false;
        foreach (string ext in VIDEO_EXTENSIONS) if (path.EndsWith(ext, StringComparison.OrdinalIgnoreCase)) return true;
        return false;
    }

    internal static string PathKey(string path)
    {
        string p = (path ?? "").Replace('/', '\\');
        try { p = Path.GetFullPath(p); } catch (Exception) { /* keep it as written */ }
        return p.ToLowerInvariant();
    }

    static Span SpanOf(VideoEvent ev, double subclipStart, List<Kill> kills)
    {
        Span span = new Span();
        span.Start = ev.Start.ToMilliseconds() / 1000.0;
        span.Length = ev.Length.ToMilliseconds() / 1000.0;
        span.Offset = ev.ActiveTake.Offset.ToMilliseconds() / 1000.0 + subclipStart;
        span.Rate = ev.PlaybackRate;
        span.Kills = kills;
        foreach (Envelope envelope in ev.Envelopes)
        {
            if (envelope.Type != EnvelopeType.Velocity) continue;
            Envelope velocity = envelope;
            span.Velocity = delegate(double seconds) { return velocity.ValueAt(Timecode.FromSeconds(seconds)); };
        }
        return span;
    }

    /// Where a subclip starts in its file, in seconds (0 for a whole file).
    /// False when its kills can't be placed: it plays its file backwards, or
    /// this VEGAS doesn't say where it starts. The two properties are asked
    /// for by name, so a VEGAS without them still runs the script.
    static bool SubclipStart(Media media, out double start)
    {
        start = 0;
        try
        {
            if (!media.IsSubclip()) return true;
            object from = media.GetType().GetProperty("Start").GetValue(media, null);
            object reversed = media.GetType().GetProperty("IsReversed").GetValue(media, null);
            if (!(from is Timecode) || !(reversed is bool) || (bool)reversed) return false;
            start = ((Timecode)from).ToMilliseconds() / 1000.0;
            return true;
        }
        catch (Exception)
        {
            return false;
        }
    }

    // ---- Where the markers go -------------------------------------------

    /// The markers of one event: each kill of its clip that plays in it.
    internal static List<Mark> MarksFor(Span span, double frame, bool weapon)
    {
        List<Mark> marks = new List<Mark>();
        for (int i = 0; i < span.Kills.Count; i++)
        {
            Kill kill = span.Kills[i];
            double at = TimeInEvent(span, kill.Seconds, frame);
            if (at < 0) continue;
            Mark mark = new Mark();
            mark.At = span.Start + at;
            mark.Label = LabelOf(kill, i + 1, span.Kills.Count, weapon);
            marks.Add(mark);
        }
        return marks;
    }

    internal static string LabelOf(Kill kill, int number, int total, bool weapon)
    {
        string label = (kill.Headshot ? "HS kill " : "Kill ") + number.ToString(CultureInfo.InvariantCulture) + " of " + total.ToString(CultureInfo.InvariantCulture);
        return weapon && kill.Weapon.Length > 0 ? label + ", " + kill.Weapon : label;
    }

    internal static bool IsOwnLabel(string label)
    {
        return label != null && OWN_LABEL.IsMatch(label);
    }

    /// When the event plays `videoSeconds` of its video, in seconds from the
    /// event's start; -1 when it doesn't (trimmed off). The video runs at the
    /// event's rate times its velocity curve, so with a curve the place is
    /// walked to a frame at a time and read between the two frames around it.
    /// A curve that passes it twice (played back and forth) gives the first.
    internal static double TimeInEvent(Span span, double videoSeconds, double frame)
    {
        const double ROUNDING = 0.0005;
        double rate = span.Rate > 0 ? span.Rate : 1;
        double wanted = videoSeconds - span.Offset;
        if (Math.Abs(wanted) <= ROUNDING) return 0;
        if (span.Velocity == null)
        {
            double at = wanted / rate;
            return at >= 0 && at < span.Length - ROUNDING ? at : -1;
        }
        double played = 0;
        double speed = span.Velocity(0);
        for (double t = 0; t < span.Length - ROUNDING; t += frame)
        {
            double step = Math.Min(frame, span.Length - t);
            double nextSpeed = span.Velocity(t + step);
            double advance = (speed + nextSpeed) / 2 * rate * step;
            double left = wanted - played;
            if (advance != 0 && left / advance >= 0 && left / advance < 1) return t + step * (left / advance);
            played += advance;
            speed = nextSpeed;
        }
        return -1;
    }

    /// `marks` in time order, with one marker where several with the same
    /// label fall within `tolerance` seconds: the same kill on two tracks.
    internal static List<Mark> WithoutRepeats(List<Mark> marks, double tolerance)
    {
        List<Mark> sorted = new List<Mark>(marks);
        sorted.Sort(delegate(Mark a, Mark b)
        {
            int byTime = a.At.CompareTo(b.At);
            return byTime != 0 ? byTime : string.CompareOrdinal(a.Label, b.Label);
        });
        List<Mark> kept = new List<Mark>();
        foreach (Mark mark in sorted)
        {
            bool repeat = false;
            for (int i = kept.Count - 1; i >= 0 && mark.At - kept[i].At <= tolerance; i--)
            {
                if (kept[i].Label == mark.Label) repeat = true;
            }
            if (!repeat) kept.Add(mark);
        }
        return kept;
    }

    /// Whether an earlier run's marker at `at` goes. With clips selected,
    /// only one over a selected clip that has kill times. With none selected,
    /// every one, but for one over a clip that has none to replace it with
    /// (its list is on another PC, or its drive is unplugged).
    internal static bool Replaces(double at, List<Span> spans, bool selectedOnly, double frame)
    {
        bool overKnown = false;
        bool overUnknown = false;
        foreach (Span span in spans)
        {
            if (at < span.Start - frame || at > span.Start + span.Length + frame) continue;
            if (span.Kills == null) overUnknown = true;
            else overKnown = true;
        }
        return overKnown || (!selectedOnly && !overUnknown);
    }

    internal static long FrameOf(double seconds, double frame)
    {
        return (long)Math.Round(seconds / frame);
    }

    /// The first frame from `wanted` on with no marker; `wanted` itself when
    /// there is none near.
    internal static long FreeFrame(long wanted, Dictionary<long, bool> taken)
    {
        for (long at = wanted; at < wanted + FREE_FRAME_TRIES; at++) if (!taken.ContainsKey(at)) return at;
        return wanted;
    }

    // ---- Reading a clip's kill times ------------------------------------

    /// DoD Studio's folder of kill lists on this PC.
    static string KillFolder()
    {
        string appData = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
        return Path.Combine(Path.Combine(appData, APP_FOLDER), LIST_FOLDER);
    }

    /// The kills of the video at `path`, or null with the file noted in
    /// `sum` by the reason.
    static List<Kill> KillsFor(string path, string killFolder, Summed sum)
    {
        List<Kill> kills;
        Found found = ReadKills(path, killFolder, out kills);
        string name = Path.GetFileName(path);
        if (found == Found.NoTimes) AddOnce(sum.NoTimes, name);
        else if (found == Found.NewerFormat) AddOnce(sum.NewerFormat, name);
        else if (found == Found.Unreadable) AddOnce(sum.Unreadable, name);
        return found == Found.Kills ? kills : null;
    }

    static void AddOnce(List<string> names, string name)
    {
        if (!names.Contains(name)) names.Add(name);
    }

    /// Reads the kills inside the video, else the list Studio keeps for it.
    /// VEGAS and others may have the file open.
    internal static Found ReadKills(string path, string killFolder, out List<Kill> kills)
    {
        kills = null;
        try
        {
            string text;
            using (FileStream file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            {
                text = ReadMovTag(file, KILLS_KEY);
                if (text == null)
                {
                    string list = Path.Combine(killFolder, ContentHash(file) + ".txt");
                    if (File.Exists(list)) text = File.ReadAllText(list, Encoding.UTF8);
                }
            }
            if (text == null) return Found.NoTimes;
            kills = ParseKills(text);
            return kills == null ? Found.NewerFormat : Found.Kills;
        }
        catch (Exception)
        {
            // Gone, on an unplugged drive, or held by another program.
            return Found.Unreadable;
        }
    }

    /// The kills in `v1/<seconds>,<hs or nothing>,<weapon or nothing>/...`,
    /// in order; null for a text this version of the script doesn't know.
    internal static List<Kill> ParseKills(string text)
    {
        string[] parts = text.Trim().Split('/');
        if (parts.Length < 2 || parts[0] != LIST_VERSION) return null;
        List<Kill> kills = new List<Kill>();
        for (int i = 1; i < parts.Length; i++)
        {
            string[] fields = parts[i].Split(',');
            double seconds;
            if (fields.Length < 3 || !double.TryParse(fields[0], NumberStyles.Float, CultureInfo.InvariantCulture, out seconds)) return null;
            Kill kill = new Kill();
            kill.Seconds = seconds;
            kill.Headshot = fields[1] == HEADSHOT;
            kill.Weapon = fields[2].Trim();
            kills.Add(kill);
        }
        return kills;
    }

    /// SHA-256 over the file's first and last MB (the whole file once when it
    /// is 2 MB or smaller), as DoD Studio names its lists.
    internal static string ContentHash(Stream file)
    {
        long size = file.Length;
        using (SHA256Managed sha = new SHA256Managed())
        {
            if (size <= 2 * HASH_END_BYTES)
            {
                HashRange(file, 0, size, sha);
            }
            else
            {
                HashRange(file, 0, HASH_END_BYTES, sha);
                HashRange(file, size - HASH_END_BYTES, HASH_END_BYTES, sha);
            }
            sha.TransformFinalBlock(new byte[0], 0, 0);
            StringBuilder hex = new StringBuilder();
            foreach (byte b in sha.Hash) hex.Append(b.ToString("x2", CultureInfo.InvariantCulture));
            return hex.ToString(0, HASH_HEX_CHARS);
        }
    }

    static void HashRange(Stream file, long start, long length, HashAlgorithm sha)
    {
        byte[] bytes = ReadAt(file, start, length);
        sha.TransformBlock(bytes, 0, bytes.Length, bytes, 0);
    }

    static byte[] ReadAt(Stream file, long start, long length)
    {
        byte[] bytes = new byte[length];
        file.Seek(start, SeekOrigin.Begin);
        int done = 0;
        while (done < bytes.Length)
        {
            int read = file.Read(bytes, done, bytes.Length - done);
            if (read <= 0) throw new EndOfStreamException();
            done += read;
        }
        return bytes;
    }

    /// One atom of a MOV or MP4: where its body starts and ends.
    internal class Atom
    {
        public long Body;
        public long End;
    }

    /// The text of metadata key `key` in a MOV or MP4, or null when it has
    /// none or is another kind of file: moov > udta > meta (or moov > meta),
    /// whose `keys` names each key and whose `ilst` holds the values by the
    /// key's number. Seeks past the video, so a big clip costs a few reads.
    internal static string ReadMovTag(Stream file, string key)
    {
        Atom moov = FindAtom(file, 0, file.Length, "moov");
        if (moov == null) return null;
        Atom udta = FindAtom(file, moov.Body, moov.End, "udta");
        Atom meta = udta == null ? null : FindAtom(file, udta.Body, udta.End, "meta");
        if (meta == null) meta = FindAtom(file, moov.Body, moov.End, "meta");
        if (meta == null) return null;
        long children = MetaChildren(file, meta);
        Atom keys = FindAtom(file, children, meta.End, "keys");
        Atom ilst = FindAtom(file, children, meta.End, "ilst");
        if (keys == null || ilst == null) return null;
        if (keys.End - keys.Body > MAX_TAG_BYTES || ilst.End - ilst.Body > MAX_TAG_BYTES) return null;
        long number = KeyNumber(ReadAt(file, keys.Body, keys.End - keys.Body), key);
        return number == 0 ? null : ValueOf(ReadAt(file, ilst.Body, ilst.End - ilst.Body), number);
    }

    /// Where a `meta` atom's children start: straight away in a MOV, after a
    /// version word in an MP4. Its first child is `hdlr` either way.
    static long MetaChildren(Stream file, Atom meta)
    {
        if (meta.End - meta.Body < 8) return meta.End;
        return Encoding.ASCII.GetString(ReadAt(file, meta.Body, 8), 4, 4) == "hdlr" ? meta.Body : meta.Body + 4;
    }

    static Atom FindAtom(Stream file, long start, long end, string kind)
    {
        long at = start;
        for (int i = 0; i < MAX_ATOMS && at + 8 <= end; i++)
        {
            byte[] header = ReadAt(file, at, 8);
            long size = UInt32At(header, 0);
            long headerLength = 8;
            if (size == 0) size = end - at; // To the end of the container.
            else if (size == 1)
            {
                if (at + 16 > end) return null;
                byte[] large = ReadAt(file, at + 8, 8);
                size = (UInt32At(large, 0) << 32) | UInt32At(large, 4);
                headerLength = 16;
            }
            if (size < headerLength || size > end - at) return null;
            if (Encoding.ASCII.GetString(header, 4, 4) == kind)
            {
                Atom atom = new Atom();
                atom.Body = at + headerLength;
                atom.End = at + size;
                return atom;
            }
            at += size;
        }
        return null;
    }

    static long UInt32At(byte[] bytes, long at)
    {
        return ((long)bytes[at] << 24) | ((long)bytes[at + 1] << 16) | ((long)bytes[at + 2] << 8) | bytes[at + 3];
    }

    /// `key`'s number, from 1, in a `keys` body (a version word, a count, then
    /// size, namespace and name per key); 0 when it isn't there.
    static long KeyNumber(byte[] keys, string key)
    {
        if (keys.Length < 8) return 0;
        long count = UInt32At(keys, 4);
        long at = 8;
        for (long number = 1; number <= count && at + 8 <= keys.Length; number++)
        {
            long size = UInt32At(keys, at);
            if (size < 8 || at + size > keys.Length) return 0;
            if (Encoding.UTF8.GetString(keys, (int)at + 8, (int)size - 8) == key) return number;
            at += size;
        }
        return 0;
    }

    /// The text of `ilst`'s entry for key `number`: an atom named by the
    /// number, holding a `data` atom (a type and a locale word, then the text).
    static string ValueOf(byte[] ilst, long number)
    {
        long at = 0;
        while (at + 8 <= ilst.Length)
        {
            long size = UInt32At(ilst, at);
            if (size < 8 || at + size > ilst.Length) return null;
            if (UInt32At(ilst, at + 4) == number)
            {
                if (size < 24) return null;
                long dataSize = UInt32At(ilst, at + 8);
                if (dataSize < 16 || dataSize > size - 8 || Encoding.ASCII.GetString(ilst, (int)at + 12, 4) != "data") return null;
                return Encoding.UTF8.GetString(ilst, (int)at + 24, (int)dataSize - 16);
            }
            at += size;
        }
        return null;
    }

    // ---- The windows ----------------------------------------------------

    /// What the start window says was found.
    internal static string StartText(int kills, int clips, Summed sum)
    {
        string text = Count(kills, "kill") + " in " + Count(clips, sum.SelectedOnly ? "selected clip" : "clip") + ".";
        int skipped = sum.NoTimes.Count + sum.NewerFormat.Count + sum.Unreadable.Count + sum.Subclips.Count;
        if (skipped > 0) text += " " + Count(skipped, "clip") + " will be skipped.";
        return text;
    }

    /// The end box's text.
    internal static string Summary(Summed sum)
    {
        StringBuilder text = new StringBuilder();
        if (sum.Added > 0) text.AppendLine("Added " + Count(sum.Added, "kill marker") + " on " + Count(sum.Clips, "clip") + ".");
        else text.AppendLine("No kill markers were added.");
        if (sum.Replaced > 0) text.AppendLine("Replaced " + Count(sum.Replaced, "marker") + " from an earlier run.");
        if (sum.SamePlace > 0) text.AppendLine(Count(sum.SamePlace, "kill") + " shown on more than one track got one marker each.");
        if (sum.AllTrimmed > 0) text.AppendLine(Count(sum.AllTrimmed, "clip") + (sum.AllTrimmed == 1 ? " has" : " have") + " every kill trimmed off.");
        if (sum.NoTimes.Count > 0) text.AppendLine().AppendLine(Skipped(sum.NoTimes, "no kill times saved") + ". A clip captured before DoD Studio saved kill times has none: capture it again. For an AVI, an MKV or an OBS video they are only on the PC it was captured on.");
        if (sum.NewerFormat.Count > 0) text.AppendLine().AppendLine(Skipped(sum.NewerFormat, "kill times from a newer DoD Studio") + ". Add Scripts to VEGAS on DoD Studio's Render tab updates this script.");
        if (sum.Unreadable.Count > 0) text.AppendLine().AppendLine(Skipped(sum.Unreadable, "a file that couldn't be opened") + ".");
        if (sum.Subclips.Count > 0) text.AppendLine().AppendLine("Skipped " + Count(sum.Subclips.Count, "subclip") + " that VEGAS plays backwards or gives no start for: " + Names(sum.Subclips) + ".");
        return text.ToString().TrimEnd();
    }

    /// "Skipped 2 clips with <what>: a.mov, b.mov".
    static string Skipped(List<string> names, string what)
    {
        return "Skipped " + Count(names.Count, "clip") + " with " + what + ": " + Names(names);
    }

    static string Names(List<string> names)
    {
        string text = string.Join(", ", names.GetRange(0, Math.Min(NAMES_SHOWN, names.Count)).ToArray());
        return names.Count > NAMES_SHOWN ? text + " and " + (names.Count - NAMES_SHOWN) + " more" : text;
    }

    static string Count(int n, string what)
    {
        return n + " " + what + (n == 1 ? "" : "s");
    }

    /// The start window: what was found, the weapon tick box (off), and the
    /// two buttons.
    static Choice Ask(string found)
    {
        using (Form form = new Form())
        {
            form.Text = TITLE;
            form.FormBorderStyle = FormBorderStyle.FixedDialog;
            form.StartPosition = FormStartPosition.CenterScreen;
            form.MinimizeBox = false;
            form.MaximizeBox = false;
            form.AutoSize = true;
            form.AutoSizeMode = AutoSizeMode.GrowAndShrink;

            FlowLayoutPanel rows = new FlowLayoutPanel();
            rows.FlowDirection = FlowDirection.TopDown;
            rows.WrapContents = false;
            rows.AutoSize = true;
            rows.Padding = new Padding(12);

            Label label = new Label();
            label.Text = found;
            label.AutoSize = true;
            CheckBox weapon = new CheckBox();
            weapon.Text = "Add the weapon, like \"HS kill 2 of 4, K98\"";
            weapon.AutoSize = true;
            weapon.Margin = new Padding(3, 12, 3, 12);

            FlowLayoutPanel buttons = new FlowLayoutPanel();
            buttons.AutoSize = true;
            Button add = new Button();
            add.Text = "Add markers";
            add.AutoSize = true;
            add.DialogResult = DialogResult.OK;
            Button cancel = new Button();
            cancel.Text = "Cancel";
            cancel.AutoSize = true;
            cancel.DialogResult = DialogResult.Cancel;
            buttons.Controls.Add(add);
            buttons.Controls.Add(cancel);

            rows.Controls.Add(label);
            rows.Controls.Add(weapon);
            rows.Controls.Add(buttons);
            form.Controls.Add(rows);
            form.AcceptButton = add;
            form.CancelButton = cancel;

            Choice choice = new Choice();
            choice.Go = form.ShowDialog() == DialogResult.OK;
            choice.Weapon = weapon.Checked;
            return choice;
        }
    }

    static void Say(string text)
    {
        MessageBox.Show(text, TITLE, MessageBoxButtons.OK, MessageBoxIcon.Information);
    }
}
