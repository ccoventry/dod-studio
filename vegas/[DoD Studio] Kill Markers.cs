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
 * Running it again replaces its own markers, told by their exact labels, and
 * leaves every other marker alone, one of its own you added a note to
 * included. Markers don't follow a clip you move or retime afterwards: run it
 * again.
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

    // A label this script may have made: "Kill 1 of 2", "HS kill 2 of 4, K98".
    // What follows the comma has to be a weapon's name (LabelWithoutWeapon).
    static readonly Regex LABEL = new Regex(@"^((?:HS kill|Kill) \d+ of \d+)(?:, (.+))?$");

    // DoD Studio's names for the weapons (localizations/dod_studio_english.txt:
    // source-checks/tests/vegas_catalogue.rs keeps the two the same), so a
    // marker with a weapon can be told from one the user added a note to. The
    // names in the clips being marked count too.
    static readonly string[] WEAPONS =
    {
        "Unknown", "Knife", "Spade", "Colt", "Luger", "Garand", "Scoped K98", "Thompson", "STG44",
        "Springfield", "K98", "BAR", "MP40", "Grenade", "Stick", "MG42", "30 CAL", "Carbine", "MG34",
        "Grease", "FG42", "K43", "Enfield", "Sten", "Bren", "Webley", "Bazooka", "Panzerschreck",
        "PIAT", "Mortar", "Scoped FG42", "Bayonet", "Scoped Enfield", "Buttstock"
    };

    // The same kill on two tracks (a HUD pass over its clip, a second
    // capture of it) gets one marker when the two fall within this many frames.
    const double SAME_KILL_FRAMES = 2.0;

    // A marker wanted on a frame that already has one goes on the next free
    // frame, at most this many on: VEGAS keeps one marker a frame, and one
    // bullet can kill two.
    const int FREE_FRAME_TRIES = 10;

    // Times this close, in seconds, are the same moment.
    const double ROUNDING = 0.0005;

    // A video this many seconds off the length it had when DoD Studio wrote
    // its kill times was cut by another program that kept them.
    const double LENGTH_SLACK = 0.5;

    // A kill saved this many seconds past the video's end, in the video's own
    // time, is still one on its very end. A later one isn't in this video.
    const double PAST_END = 0.05;

    // How many file names the end box lists before "and N more".
    const int NAMES_SHOWN = 5;

    const string UNDO_NAME = "DoD Studio kill markers";
    const string TITLE = "[DoD Studio] Kill Markers";

    /// One kill of a clip: where in the video, and what it was.
    internal class Kill
    {
        public double Seconds;
        public bool Headshot;
        // Empty when the list names none.
        public string Weapon;
    }

    /// What a video's kill times say.
    internal class KillList
    {
        public List<Kill> Kills = new List<Kill>();
        // How long the video was when they were written, when they say.
        public double? VideoLength;
    }

    /// What reading a video's kill times came to, or why it can't be marked.
    internal enum Found { Kills, NoTimes, NewerFormat, Damaged, Unreadable, Recut, Subclip }

    /// A clip on the timeline as the marking sees it. Times in seconds.
    internal class Span
    {
        // The video, as PathKey has it: a clip cut in pieces is one clip.
        public string File;
        public double Start;
        public double Length;
        // Where in the video the event starts.
        public double MediaStart;
        public double Rate = 1;
        // The velocity curve's value (1 = 100%) at a time from the event's
        // start; null without a curve.
        public Converter<double, double> Velocity;
        // The whole video's length, when VEGAS says.
        public double? VideoLength;
        // The part of the video a subclip holds; null for a whole file, and
        // for a subclip VEGAS can't say it for.
        public double? PartStart;
        public double? PartEnd;
        // The clip's kills; null when they can't be read.
        public List<Kill> Kills;
        // Its kills are known, but not where they play: it is played
        // backwards, or another program cut it.
        public bool Unplaceable;
    }

    /// A marker already on the timeline.
    internal class OldMark
    {
        public double At;
        public string Label;
    }

    /// A marker to add: a kill, and its number among its clip's.
    internal class Mark
    {
        public double At;
        public Kill Kill;
        public int Number;
        public int Total;
    }

    /// What a run will change on the timeline.
    internal class Plan
    {
        // In time order, each on a frame of its own.
        public List<Mark> Add = new List<Mark>();
        // Places in the list of old markers.
        public List<int> Remove = new List<int>();
        // An earlier run's markers left over clips whose kills can't be read now.
        public int Kept;
        // Clips that get a marker, and clips whose every kill is trimmed off.
        public int Clips;
        public int AllTrimmed;
        // Kills that play on more than one track, marked once.
        public int Shared;
    }

    /// The videos that can't be marked, each file once, by why.
    internal class SkippedFiles
    {
        readonly Dictionary<Found, List<string>> byReason = new Dictionary<Found, List<string>>();

        public void Add(Found why, string path)
        {
            List<string> files = For(why);
            string key = PathKey(path);
            if (!files.Exists(delegate(string p) { return PathKey(p) == key; })) files.Add(path);
        }

        public List<string> For(Found why)
        {
            if (!byReason.ContainsKey(why)) byReason[why] = new List<string>();
            return byReason[why];
        }

        public int Total()
        {
            int total = 0;
            foreach (List<string> files in byReason.Values) total += files.Count;
            return total;
        }
    }

    /// What the start window gives back: whether to go on, and whether to add
    /// the weapon.
    internal class Choice
    {
        public bool Go;
        public bool Weapon;
    }

    public void FromVegas(Vegas vegas)
    {
        Run(vegas, KillFolder(), Ask, Say);
    }

    /// The whole run: reads the timeline and the clips, asks, and applies the
    /// plan. `ask` shows what will be done and returns the choice; `show`
    /// shows the end box (both are windows in VEGAS).
    internal static void Run(Vegas vegas, string killFolder, Converter<string, Choice> ask, Action<string> show)
    {
        Project project = vegas.Project;
        List<VideoEvent> clips = VideoClips(project);
        if (clips.Count == 0)
        {
            show("There are no video clips on the timeline.");
            return;
        }
        // The selected clips, or every one when none is selected. The others
        // are read too, so their markers can be told from the selected ones'.
        List<VideoEvent> toDo = clips.FindAll(delegate(VideoEvent ev) { return ev.Selected; });
        bool selectedOnly = toDo.Count > 0;
        List<VideoEvent> others = selectedOnly ? clips.FindAll(delegate(VideoEvent ev) { return !ev.Selected; }) : new List<VideoEvent>();
        if (!selectedOnly) toDo = clips;
        SkippedFiles skipped = new SkippedFiles();
        List<Span> spans = SpansOf(toDo, killFolder, skipped);
        List<Span> otherSpans = SpansOf(others, killFolder, new SkippedFiles());
        List<string> files = clips.ConvertAll<string>(MediaPath);
        double frame = 1.0 / Math.Max(1.0, project.Video.FrameRate);
        List<Marker> markers = new List<Marker>();
        List<OldMark> old = new List<OldMark>();
        foreach (Marker marker in project.Markers)
        {
            OldMark mark = new OldMark();
            mark.At = Seconds(marker.Position);
            mark.Label = marker.Label;
            markers.Add(marker);
            old.Add(mark);
        }
        Plan plan = PlanFor(spans, selectedOnly ? otherSpans : null, old, frame);
        if (plan.Add.Count + plan.Remove.Count == 0)
        {
            show(Summary(plan, skipped, files));
            return;
        }
        Choice choice = ask(StartText(plan, skipped, selectedOnly));
        if (choice == null || !choice.Go) return;

        using (UndoBlock undo = new UndoBlock(project, UNDO_NAME))
        {
            foreach (int place in plan.Remove) project.Markers.Remove(markers[place]);
            foreach (Mark mark in plan.Add) project.Markers.Add(new Marker(Timecode.FromSeconds(mark.At), LabelOf(mark, choice.Weapon)));
        }
        show(Summary(plan, skipped, files));
    }

    // ---- What is on the timeline ----------------------------------------

    /// Every event that plays a video file.
    static List<VideoEvent> VideoClips(Project project)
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
        return all;
    }

    /// The file an event plays, or null for generated media and empty events.
    static string MediaPath(VideoEvent ev)
    {
        Take take = ev.ActiveTake;
        if (take == null || take.Media == null || take.Media.IsGenerated()) return null;
        Media file = FileOf(take.Media);
        return file == null || string.IsNullOrEmpty(file.FilePath) ? null : file.FilePath;
    }

    /// The media that is a file: a subclip's own path is only its name.
    static Media FileOf(Media media)
    {
        Subclip subclip = media as Subclip;
        return subclip == null ? media : subclip.ParentMedia;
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

    static double Seconds(Timecode time)
    {
        return time.ToMilliseconds() / 1000.0;
    }

    /// Every event's span, each file read once. The file of a clip that can't
    /// be marked is noted in `skipped`.
    static List<Span> SpansOf(List<VideoEvent> events, string killFolder, SkippedFiles skipped)
    {
        Dictionary<string, KillList> read = new Dictionary<string, KillList>();
        Dictionary<string, bool> recut = new Dictionary<string, bool>();
        List<Span> spans = new List<Span>();
        foreach (VideoEvent ev in events)
        {
            string path = MediaPath(ev);
            Span span = SpanOf(ev, path);
            spans.Add(span);
            if (ev.ActiveTake.Media is Subclip && span.PartStart == null)
            {
                skipped.Add(Found.Unreadable, path);
                continue;
            }
            if (!read.ContainsKey(span.File))
            {
                KillList list;
                Found found = ReadKills(path, killFolder, out list);
                recut[span.File] = found == Found.Kills && WasRecut(list, span.VideoLength);
                if (recut[span.File]) found = Found.Recut;
                if (found != Found.Kills) skipped.Add(found, path);
                read[span.File] = list;
            }
            if (read[span.File] == null) continue;
            span.Kills = read[span.File].Kills;
            bool reversed = IsReversed(ev.ActiveTake.Media);
            if (reversed) skipped.Add(Found.Subclip, path);
            span.Unplaceable = reversed || recut[span.File];
        }
        return spans;
    }

    static Span SpanOf(VideoEvent ev, string path)
    {
        Media media = ev.ActiveTake.Media;
        Span span = new Span();
        span.File = PathKey(path);
        span.Start = Seconds(ev.Start);
        span.Length = Seconds(ev.Length);
        span.Rate = ev.PlaybackRate > 0 ? ev.PlaybackRate : 1;
        ReadPart(span, media as Subclip);
        span.MediaStart = MediaStart(Seconds(ev.ActiveTake.Offset), span.Rate, span.PartStart ?? 0);
        span.VideoLength = LengthOf(FileOf(media));
        foreach (Envelope envelope in ev.Envelopes)
        {
            if (envelope.Type != EnvelopeType.Velocity) continue;
            Envelope velocity = envelope;
            span.Velocity = delegate(double seconds) { return velocity.ValueAt(Timecode.FromSeconds(seconds)); };
        }
        return span;
    }

    /// The part of its video a subclip holds, left out when VEGAS has none.
    static void ReadPart(Span span, Subclip subclip)
    {
        if (subclip == null) return;
        try
        {
            double start = Seconds(subclip.Start);
            span.PartEnd = start + Seconds(subclip.Length);
            span.PartStart = start;
        }
        catch (Exception) { /* left out: its file is offline */ }
    }

    /// A file's length, or null when VEGAS has none for it (it is offline).
    static double? LengthOf(Media file)
    {
        try
        {
            double seconds = Seconds(file.Length);
            return seconds > 0 ? seconds : (double?)null;
        }
        catch (Exception)
        {
            return null;
        }
    }

    /// Where in the video an event starts. VEGAS gives a take's offset in the
    /// timeline's time, so at half speed an offset of 3 s is 1.5 s of video
    /// (measured on VEGAS 21 in #1536); a subclip's start is in the video's.
    internal static double MediaStart(double offset, double rate, double subclipStart)
    {
        return subclipStart + offset * rate;
    }

    /// Whether the media plays its file backwards (right-click > Reverse).
    /// The property is asked for by name, so a VEGAS without it still runs
    /// the script; a subclip it can't tell counts as reversed, and is named.
    static bool IsReversed(Media media)
    {
        if (!(media is Subclip)) return false;
        try { return !false.Equals(media.GetType().GetProperty("IsReversed").GetValue(media, null)); }
        catch (Exception) { return true; }
    }

    /// Whether the video isn't the one its kill times were written for:
    /// another program cut it and kept them.
    internal static bool WasRecut(KillList list, double? videoLength)
    {
        // False when either isn't known.
        return Math.Abs((list.VideoLength - videoLength) ?? 0) > LENGTH_SLACK;
    }

    // ---- What to change --------------------------------------------------

    /// What a run does to the timeline: a marker for each kill that plays in
    /// `spans`, and which of the markers there now go. `others` has the clips
    /// left alone, when only the selected ones are done; else null.
    internal static Plan PlanFor(List<Span> spans, List<Span> others, List<OldMark> old, double frame)
    {
        Plan plan = new Plan();
        List<Mark> marks = new List<Mark>();
        Dictionary<string, bool> marked = new Dictionary<string, bool>();
        foreach (Span span in spans)
        {
            if (span.Kills == null || span.Unplaceable) continue;
            List<Mark> own = MarksFor(span, frame);
            marks.AddRange(own);
            marked[span.File] = own.Count > 0 || (marked.ContainsKey(span.File) && marked[span.File]);
        }
        foreach (bool any in marked.Values)
        {
            if (any) plan.Clips++;
            else plan.AllTrimmed++;
        }

        List<Mark> othersMarks = new List<Mark>();
        foreach (Span span in others ?? new List<Span>()) if (span.Kills != null && !span.Unplaceable) othersMarks.AddRange(MarksFor(span, frame));

        Dictionary<string, bool> weapons = WeaponNames(spans);
        Dictionary<int, bool> anothers = AnothersMarks(othersMarks, marks, old, weapons, frame);
        Dictionary<long, bool> taken = new Dictionary<long, bool>();
        for (int i = 0; i < old.Count; i++)
        {
            string label = LabelWithoutWeapon(old[i].Label, weapons);
            bool own = label != null && Replaces(old[i].At, label, spans, others != null, frame);
            if (own && !anothers.ContainsKey(i))
            {
                plan.Remove.Add(i);
                continue;
            }
            if (label != null && IsOverUnread(old[i].At, spans, frame)) plan.Kept++;
            taken[FrameOf(old[i].At, frame)] = true;
        }

        foreach (Mark mark in WithoutRepeats(marks, SAME_KILL_FRAMES * frame, out plan.Shared))
        {
            long at = FreeFrame(FrameOf(mark.At, frame), taken);
            taken[at] = true;
            mark.At = at * frame;
            plan.Add.Add(mark);
        }
        return plan;
    }

    /// The markers of one event: each kill of its clip that plays in it.
    internal static List<Mark> MarksFor(Span span, double frame)
    {
        List<Mark> marks = new List<Mark>();
        for (int i = 0; i < span.Kills.Count; i++)
        {
            double? seconds = PlaceInVideo(span, span.Kills[i].Seconds, frame);
            double? at = seconds == null ? null : TimeInEvent(span, seconds.Value, frame);
            if (at == null) continue;
            Mark mark = new Mark();
            mark.At = span.Start + at.Value;
            mark.Kill = span.Kills[i];
            mark.Number = i + 1;
            mark.Total = span.Kills.Count;
            marks.Add(mark);
        }
        return marks;
    }

    /// Where in its video the kill at `seconds` shows, or null when the span's
    /// media doesn't hold it: past the video's end, or outside a subclip. A
    /// kill on the video's very end shows on its last frame.
    static double? PlaceInVideo(Span span, double seconds, double frame)
    {
        double step = frame * span.Rate;
        if (span.VideoLength != null)
        {
            if (seconds > span.VideoLength + PAST_END) return null;
            seconds = Math.Max(0, Math.Min(seconds, span.VideoLength.Value - step));
        }
        // Not known for a whole file, and then neither is true.
        bool outside = seconds < span.PartStart - ROUNDING || seconds >= span.PartEnd - ROUNDING;
        return outside ? (double?)null : seconds;
    }

    internal static string LabelOf(Mark mark, bool weapon)
    {
        string label = LabelOf(mark.Kill.Headshot, mark.Number, mark.Total);
        return weapon && mark.Kill.Weapon.Length > 0 ? label + ", " + mark.Kill.Weapon : label;
    }

    static string LabelOf(bool headshot, int number, int total)
    {
        return (headshot ? "HS kill " : "Kill ") + number.ToString(CultureInfo.InvariantCulture) + " of " + total.ToString(CultureInfo.InvariantCulture);
    }

    /// Every weapon name a marker of this script can hold.
    internal static Dictionary<string, bool> WeaponNames(List<Span> spans)
    {
        Dictionary<string, bool> names = new Dictionary<string, bool>();
        foreach (string name in WEAPONS) names[name] = true;
        foreach (Span span in spans)
        {
            if (span.Kills == null) continue;
            foreach (Kill kill in span.Kills) names[kill.Weapon] = true;
        }
        return names;
    }

    /// `label` with its weapon off when this script made it, null when it
    /// didn't: anything but a weapon's name after the comma is the user's.
    internal static string LabelWithoutWeapon(string label, Dictionary<string, bool> weapons)
    {
        Match match = LABEL.Match(label ?? "");
        if (!match.Success) return null;
        Group weapon = match.Groups[2];
        return !weapon.Success || weapons.ContainsKey(weapon.Value) ? match.Groups[1].Value : null;
    }

    /// Whether this script's marker `label` at `at` goes: one that a clip
    /// being marked could have. With clips selected the clip has to lie under
    /// it. With none selected, every other one goes too, but for one over a
    /// clip whose kills can't be read now, which may be that clip's own (its list
    /// is on another PC, or its drive is unplugged).
    internal static bool Replaces(double at, string label, List<Span> spans, bool selectedOnly, double frame)
    {
        foreach (Span span in spans)
        {
            if (span.Kills != null && (!selectedOnly || Covers(span, at, frame)) && CouldHave(span, label)) return true;
        }
        return !selectedOnly && !IsOverUnread(at, spans, frame);
    }

    /// Whether `at` is over a clip whose kills can't be read now.
    static bool IsOverUnread(double at, List<Span> spans, double frame)
    {
        return spans.Exists(delegate(Span span) { return span.Kills == null && Covers(span, at, frame); });
    }

    /// Which of the `old` markers belong to the clips left alone, whose
    /// markers `others` are: for each of those, the nearest old one with its
    /// label, unless that is as near to one of `marks`, this run's own. A kill
    /// both have in the same place shares a marker, which this run puts back.
    static Dictionary<int, bool> AnothersMarks(List<Mark> others, List<Mark> marks, List<OldMark> old, Dictionary<string, bool> weapons, double frame)
    {
        Dictionary<int, bool> found = new Dictionary<int, bool>();
        foreach (Mark other in others)
        {
            string label = LabelOf(other, false);
            if (Nearest(marks, label, other.At) <= SAME_KILL_FRAMES * frame + ROUNDING) continue;
            int nearest = -1;
            // As far as a marker lands from its kill.
            double off = (SAME_KILL_FRAMES + FREE_FRAME_TRIES) * frame + ROUNDING;
            for (int i = 0; i < old.Count; i++)
            {
                double away = Math.Abs(old[i].At - other.At);
                if (away >= off || LabelWithoutWeapon(old[i].Label, weapons) != label) continue;
                nearest = i;
                off = away;
            }
            if (nearest >= 0 && off < Nearest(marks, label, old[nearest].At)) found[nearest] = true;
        }
        return found;
    }

    /// How far from `at` the nearest of `marks` with this label is.
    static double Nearest(List<Mark> marks, string label, double at)
    {
        double nearest = double.MaxValue;
        foreach (Mark mark in marks) if (LabelOf(mark, false) == label) nearest = Math.Min(nearest, Math.Abs(mark.At - at));
        return nearest;
    }

    static bool Covers(Span span, double at, double frame)
    {
        return at >= span.Start - frame && at <= span.Start + span.Length + frame;
    }

    static bool CouldHave(Span span, string label)
    {
        for (int i = 0; i < span.Kills.Count; i++) if (LabelOf(span.Kills[i].Headshot, i + 1, span.Kills.Count) == label) return true;
        return false;
    }

    /// When the event plays `videoSeconds` of its video, in seconds from the
    /// event's start; null when it doesn't (trimmed off). The video runs at the
    /// event's rate times its velocity curve, so with a curve the place is
    /// walked to a frame at a time and read between the two frames around it.
    /// A curve that passes it twice (played back and forth) gives the first.
    internal static double? TimeInEvent(Span span, double videoSeconds, double frame)
    {
        double wanted = videoSeconds - span.MediaStart;
        if (Math.Abs(wanted / span.Rate) <= ROUNDING) return 0;
        if (span.Velocity == null)
        {
            double at = wanted / span.Rate;
            return at >= 0 && at < span.Length - ROUNDING ? at : (double?)null;
        }
        double played = 0;
        double speed = span.Velocity(0);
        for (double t = 0; t < span.Length - ROUNDING; t += frame)
        {
            double step = Math.Min(frame, span.Length - t);
            double nextSpeed = span.Velocity(t + step);
            double advance = (speed + nextSpeed) / 2 * span.Rate * step;
            double left = wanted - played;
            if (advance != 0 && left / advance >= 0 && left / advance < 1) return t + step * (left / advance);
            played += advance;
            speed = nextSpeed;
        }
        return null;
    }

    /// `marks` in time order, with one marker where several with the same
    /// label fall within `tolerance` seconds: the same kill on two tracks.
    /// `shared` counts the kills that had more than one.
    internal static List<Mark> WithoutRepeats(List<Mark> marks, double tolerance, out int shared)
    {
        List<Mark> sorted = new List<Mark>(marks);
        sorted.Sort(delegate(Mark a, Mark b)
        {
            int byTime = a.At.CompareTo(b.At);
            return byTime != 0 ? byTime : a.Number.CompareTo(b.Number);
        });
        List<Mark> kept = new List<Mark>();
        Dictionary<Mark, bool> repeated = new Dictionary<Mark, bool>();
        foreach (Mark mark in sorted)
        {
            Mark first = kept.FindLast(delegate(Mark k) { return mark.At - k.At <= tolerance && LabelOf(k, false) == LabelOf(mark, false); });
            if (first == null) kept.Add(mark);
            else repeated[first] = true;
        }
        shared = repeated.Count;
        return kept;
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

    /// Reads the kills inside the video, else the list Studio keeps for it.
    /// VEGAS and others may have the file open.
    internal static Found ReadKills(string path, string killFolder, out KillList list)
    {
        list = null;
        try
        {
            string text;
            using (FileStream file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            {
                text = ReadMovTag(file, KILLS_KEY);
                if (text == null)
                {
                    string listed = Path.Combine(killFolder, ContentHash(file) + ".txt");
                    if (File.Exists(listed)) text = File.ReadAllText(listed, Encoding.UTF8);
                }
            }
            return text == null ? Found.NoTimes : ParseKills(text, out list);
        }
        catch (Exception)
        {
            // Gone, on an unplugged drive, or held by another program.
            return Found.Unreadable;
        }
    }

    /// Reads `v1/<video length or nothing>/<seconds>,<hs or nothing>,<weapon
    /// or nothing>/...`, the kills in time order. A text of another version is
    /// a newer Studio's.
    internal static Found ParseKills(string text, out KillList list)
    {
        list = null;
        string[] parts = text.Trim().Split('/');
        if (parts[0] != LIST_VERSION) return Found.NewerFormat;
        KillList read = new KillList();
        double length = 0;
        if (parts.Length < 3 || (parts[1].Length > 0 && !TryNumber(parts[1], out length))) return Found.Damaged;
        if (parts[1].Length > 0) read.VideoLength = length;
        for (int i = 2; i < parts.Length; i++)
        {
            string[] fields = parts[i].Split(',');
            Kill kill = new Kill();
            if (fields.Length < 3 || !TryNumber(fields[0], out kill.Seconds)) return Found.Damaged;
            kill.Headshot = fields[1] == HEADSHOT;
            kill.Weapon = fields[2].Trim();
            read.Kills.Add(kill);
        }
        list = read;
        return Found.Kills;
    }

    static bool TryNumber(string text, out double number)
    {
        return double.TryParse(text, NumberStyles.AllowDecimalPoint, CultureInfo.InvariantCulture, out number) && !double.IsNaN(number) && !double.IsInfinity(number);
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

    /// What the start window says a run will do.
    internal static string StartText(Plan plan, SkippedFiles skipped, bool selectedOnly)
    {
        StringBuilder text = new StringBuilder();
        if (plan.Add.Count > 0) text.Append(Count(plan.Add.Count, "kill marker") + " to add on " + Count(plan.Clips, selectedOnly ? "selected clip" : "clip") + ".");
        else text.Append("No kill markers to add.");
        if (plan.Remove.Count > 0) text.Append("\n" + Count(plan.Remove.Count, "marker") + " from an earlier run will be " + (plan.Add.Count > 0 ? "replaced." : "removed."));
        if (skipped.Total() > 0) text.Append("\n" + Count(skipped.Total(), "clip") + " can't be marked: the end box says why.");
        return text.ToString();
    }

    /// The end box's text. `files` has every clip's file on the timeline.
    internal static string Summary(Plan plan, SkippedFiles skipped, List<string> files)
    {
        StringBuilder text = new StringBuilder();
        if (plan.Add.Count > 0) text.AppendLine("Added " + Count(plan.Add.Count, "kill marker") + " on " + Count(plan.Clips, "clip") + ".");
        else text.AppendLine("No kill markers were added.");
        if (plan.Remove.Count > 0) text.AppendLine((plan.Add.Count > 0 ? "Replaced " : "Removed ") + Count(plan.Remove.Count, "marker") + " from an earlier run.");
        if (plan.Shared > 0) text.AppendLine(Count(plan.Shared, "kill") + " shown on more than one track got one marker each.");
        if (plan.AllTrimmed > 0) text.AppendLine(Count(plan.AllTrimmed, "clip") + (plan.AllTrimmed == 1 ? " has" : " have") + " every kill trimmed off.");
        if (plan.Kept > 0) text.AppendLine("Left " + Count(plan.Kept, "marker") + " from an earlier run over clips whose kill times can't be read now.");
        AppendSkipped(text, files, skipped.For(Found.NoTimes), "with no kill times saved", "A clip captured before DoD Studio saved kill times has none: capture it again. For an AVI, an MKV or an OBS video they are only on the PC it was captured on.");
        AppendSkipped(text, files, skipped.For(Found.Recut), "cut by another program after DoD Studio made it", "");
        AppendSkipped(text, files, skipped.For(Found.Subclip), "played backwards (a reversed subclip)", "");
        AppendSkipped(text, files, skipped.For(Found.NewerFormat), "from a newer DoD Studio than this script", "Add Scripts to VEGAS on DoD Studio's Render tab updates the script.");
        AppendSkipped(text, files, skipped.For(Found.Damaged), "with damaged kill times", "");
        AppendSkipped(text, files, skipped.For(Found.Unreadable), "that couldn't be opened", "");
        return text.ToString().TrimEnd();
    }

    /// "Skipped 2 clips <what>: a.mov, b.mov. <advice>", when there are any.
    static void AppendSkipped(StringBuilder text, List<string> files, List<string> skipped, string what, string advice)
    {
        if (skipped.Count == 0) return;
        text.AppendLine().AppendLine(("Skipped " + Count(skipped.Count, "clip") + " " + what + ": " + Names(skipped, files) + ". " + advice).TrimEnd());
    }

    /// The names of `files`, the first few. One that another file `among` the
    /// clips has too (OBS calls every video video.mp4) comes with as many of
    /// its folders as tell them apart.
    internal static string Names(List<string> files, List<string> among)
    {
        List<string> names = new List<string>();
        foreach (string file in files.GetRange(0, Math.Min(NAMES_SHOWN, files.Count))) names.Add(OwnName(file, among));
        string text = string.Join(", ", names.ToArray());
        return files.Count > NAMES_SHOWN ? text + " and " + (files.Count - NAMES_SHOWN) + " more" : text;
    }

    static string OwnName(string file, List<string> among)
    {
        string[] parts = file.Replace('/', '\\').Split('\\');
        string key = PathKey(file);
        for (int count = 1; count < parts.Length; count++)
        {
            string name = string.Join("\\", parts, parts.Length - count, count);
            string ending = "\\" + name.ToLowerInvariant();
            if (!among.Exists(delegate(string other) { return PathKey(other) != key && PathKey(other).EndsWith(ending, StringComparison.Ordinal); })) return name;
        }
        return file;
    }

    static string Count(int n, string what)
    {
        return n + " " + what + (n == 1 ? "" : "s");
    }

    /// The start window: what the run will do, the weapon tick box (off), and
    /// the two buttons.
    static Choice Ask(string what)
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
            label.Text = what;
            label.AutoSize = true;
            CheckBox weapon = new CheckBox();
            weapon.Text = "Add the weapon, like \"HS kill 2 of 4, K98\"";
            weapon.AutoSize = true;
            weapon.Margin = new Padding(3, 12, 3, 12);

            FlowLayoutPanel buttons = new FlowLayoutPanel();
            buttons.AutoSize = true;
            Button add = new Button();
            add.Text = "OK";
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
