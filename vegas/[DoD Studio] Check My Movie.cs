/**
 * [DoD Studio] Check My Movie (part of #2067), a VEGAS Pro 21 script.
 *
 * Checks a project before you render it and lists what looks wrong, with a
 * button that takes you to each one: gaps, missing nameplates, clips that
 * start over, sound out of sync, missing media, slivers, and muted or soloed
 * tracks. How to use it, and what each check goes by: docs/vegas_check_my_movie.md.
 *
 * You tick the tracks that hold your footage. It guesses the first time and
 * remembers them for the project, with the results you told it to ignore, in
 * a text file beside the project (<project>.checks.txt).
 *
 * It never saves the project and changes nothing in it, except when you ask
 * for markers: those are one undo step (Edit > Undo "DoD Studio check
 * markers", or Ctrl+Z), and running it again replaces them.
 */

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows.Forms;
using ScriptPortal.Vegas;

public class EntryPoint
{
    // A track with this in its name holds nameplates ([DoD Studio] Nameplates
    // calls its track "Nameplates").
    const string NAMEPLATE_WORD = "nameplate";

    // Tracks with one of these words in their name aren't ticked the first time.
    static readonly Regex OVERLAY_NAME = new Regex("(?<![a-z])(hud|overlay|logo|watermark|title|text|caption|vignette|letterbox|mask|matte)s?(?![a-z])", RegexOptions.IgnoreCase);

    // Nor is one with this share of its clips' time over clips of lower
    // tracks: a HUD pass lies on its clip.
    const double OVERLAY_SHARE = 0.9;

    // A title card shows by itself: less than this share of it is over footage.
    const double TITLE_CARD_SHARE = 0.5;

    // Gaps and bits of clip shorter than this many frames are slivers.
    const double SLIVER_FRAMES = 2.0;

    // How far a nameplate may be off its clip, in frames: as far apart as
    // [DoD Studio] Nameplates lets the pieces of one clip be (JOIN_FRAMES).
    const double NAMEPLATE_SLACK_FRAMES = 4.0;

    // Sound this many frames off its picture is out of sync. A clip with a
    // velocity curve gets more room: sound cut in pieces to follow a curve
    // has one speed a piece.
    const double SYNC_FRAMES = 1.0;
    const double SYNC_FRAMES_WITH_CURVE = 2.0;

    // Times this close, in seconds, are the same moment; and the same in
    // frames, for lengths counted in them.
    const double ROUNDING = 0.0005;
    const double FRAME_ROUNDING = 0.05;

    // A marker wanted on a frame that already has one goes on the next free
    // frame, at most this many on: VEGAS keeps one marker a frame.
    const int FREE_FRAME_TRIES = 10;

    // Files that are a picture, not a clip.
    static readonly string[] STILL_EXTENSIONS = { ".png", ".jpg", ".jpeg", ".bmp", ".gif", ".tga", ".tif", ".tiff", ".psd", ".webp", ".exr", ".dpx" };

    // Studio's clip list, saved beside its VEGAS EDL (docs/vegas_nameplates.md).
    const string CLIP_LIST_SUFFIX = ".dodstudio.json";
    const string CLIP_LIST_FORMAT = "dodstudio-clip-manifest";

    const string PROJECT_FILE_SUFFIX = ".checks.txt";
    const string PROJECT_FILE_HEAD = "# [DoD Studio] Check My Movie: this project's footage tracks and ignored results. Delete the file to start over.";
    const string APP_FOLDER = "dod-studio";
    const string SETTINGS_FOLDER = "vegas";
    const string SETTINGS_FILE = "check_my_movie.txt";

    const string MARK_PREFIX = "[Check] ";
    const string UNDO_NAME = "DoD Studio check markers";
    const string TITLE = "[DoD Studio] Check My Movie";

    // ---- What is on the timeline, without VEGAS's own types --------------

    internal enum Kind { Clip, Still, Generated, Sound, Empty }

    /// A track. `Plays` is false when it is muted, or another one of its kind
    /// is soloed.
    internal class TrackInfo
    {
        // As VEGAS numbers them: 1 is the top one.
        public int Number;
        public string Name = "";
        public bool Video;
        public bool Muted;
        public bool Soloed;
        public bool Plays = true;
        // The user ticked it.
        public bool Footage;
        public List<EventInfo> Events = new List<EventInfo>();

        public string Label { get { return Name.Length > 0 ? Number + ": " + Name : "Track " + Number; } }
        public bool HoldsNameplates { get { return Video && !Footage && Name.IndexOf(NAMEPLATE_WORD, StringComparison.OrdinalIgnoreCase) >= 0; } }
    }

    /// An event. Times are in seconds.
    internal class EventInfo
    {
        public TrackInfo Track;
        public Kind Kind;
        // The file it plays (a subclip's is its parent's); null without one.
        public string File;
        public bool Missing;
        public double Start;
        public double Length;
        public bool Muted;
        public double FadeOut;
        // VEGAS's Loop switch: past its media's end the event starts over.
        public bool Loops = true;
        public double Rate = 1;
        // Where in its media it starts, in the media's own time.
        public double MediaStart;
        // Null when VEGAS has none (the file is offline).
        public double? MediaLength;
        // Where in the file the media starts: 0, or a subclip's start. Null
        // when VEGAS can't say.
        public double? PartStart = 0;
        public bool Reversed;
        // The velocity curve's value (1 = 100%) at a time from the event's
        // start; null without a curve.
        public Converter<double, double> Velocity;
        // Events moved together in VEGAS have equal ones; null when alone.
        public object Group;
        // The VEGAS event.
        public object Source;
        // What Played has worked out, a frame a step.
        public List<double> Steps;

        public double End { get { return Start + Length; } }
        public bool Shows { get { return Track.Plays && !Muted && Kind != Kind.Empty; } }
    }

    internal class Movie
    {
        // Empty when it was never saved.
        public string Path = "";
        // The length of a frame, in seconds.
        public double Frame = 1 / 60.0;
        public List<TrackInfo> Tracks = new List<TrackInfo>();
        // The clips of Studio's clip lists, by file.
        public ClipLists Lists = new ClipLists();

        public List<EventInfo> EventsOf(Predicate<EventInfo> wanted)
        {
            List<EventInfo> found = new List<EventInfo>();
            foreach (TrackInfo track in Tracks) found.AddRange(track.Events.FindAll(wanted));
            found.Sort(ByStart);
            return found;
        }

        /// The clips the checks look at: on a ticked track, not muted.
        public List<EventInfo> Clips()
        {
            return EventsOf(delegate(EventInfo ev) { return ev.Track.Footage && ev.Kind == Kind.Clip && !ev.Muted; });
        }
    }

    static int ByStart(EventInfo a, EventInfo b)
    {
        int byStart = a.Start.CompareTo(b.Start);
        return byStart != 0 ? byStart : a.Track.Number.CompareTo(b.Track.Number);
    }

    /// A stretch of the timeline.
    internal class Span
    {
        public double Start;
        public double End;
        public double Length { get { return End - Start; } }
        public Span(double start, double end) { Start = start; End = end; }
    }

    // ---- The checks ------------------------------------------------------

    internal delegate List<Finding> Look(Movie movie, Notes notes);

    /// One tick box of the window.
    internal class Check
    {
        // In the settings file and in ignored results: never changes.
        public string Id;
        public string Title;
        public string What;
        public Look Run;
        public Check(string id, string title, string what, Look run) { Id = id; Title = title; What = what; Run = run; }
    }

    internal static readonly Check[] CHECKS =
    {
        new Check("gaps", "Gaps", "black frames with nothing on any footage track", Gaps),
        new Check("nameplates", "Nameplates", "clips that are missing one, or have another player's", Nameplates),
        new Check("loops", "Loops", "clips stretched past their end, so they start over", Loops),
        new Check("sync", "Sync", "clips whose sound has drifted from the picture", Sync),
        new Check("missing", "Missing media", "clips whose file was moved or deleted", MissingMedia),
        new Check("slivers", "Slivers", "gaps and bits of clip under 2 frames, seen as a flash", Slivers),
        new Check("muted", "Muted or soloed", "tracks and clips the render leaves out", MutedOrSoloed),
    };

    /// What a check needs to know, or has to say, beside its results.
    internal class Notes
    {
        // The ids of the ticked checks.
        public List<string> Ticked = new List<string>();
        // Lines for above the results.
        public List<string> Lines = new List<string>();
    }

    /// One result.
    internal class Finding
    {
        public Check Check;
        public bool OnPurpose;
        public double At;
        // The track's label; empty for one that is about no single track.
        public string Track = "";
        public string Text;
        // What tells it from the others in the ignored results. It goes by
        // files and places in them, so it lasts when the timeline moves.
        public string Key;
        // The events Go to selects.
        public List<EventInfo> Events = new List<EventInfo>();
    }

    static Finding Found(double at, string text, string key, params EventInfo[] events)
    {
        Finding finding = new Finding();
        finding.At = at;
        finding.Text = text;
        finding.Key = key;
        finding.Events.AddRange(events);
        if (events.Length > 0) finding.Track = events[0].Track.Label;
        return finding;
    }

    /// Every ticked check's results: problems first, then what is probably on
    /// purpose, each in time order.
    internal static List<Finding> RunChecks(Movie movie, Notes notes)
    {
        List<Finding> all = new List<Finding>();
        Dictionary<string, int> seen = new Dictionary<string, int>();
        foreach (Check check in CHECKS)
        {
            if (!notes.Ticked.Contains(check.Id)) continue;
            List<Finding> found = check.Run(movie, notes);
            found.Sort(InOrder);
            foreach (Finding finding in found)
            {
                finding.Check = check;
                finding.Key = check.Id + "|" + finding.Key;
                // The same piece of a clip can be on the timeline twice.
                int count = seen.ContainsKey(finding.Key) ? seen[finding.Key] + 1 : 1;
                seen[finding.Key] = count;
                if (count > 1) finding.Key += "#" + count;
            }
            all.AddRange(found);
        }
        all.Sort(InOrder);
        return all;
    }

    internal static int InOrder(Finding a, Finding b)
    {
        int byGroup = a.OnPurpose.CompareTo(b.OnPurpose);
        if (byGroup != 0) return byGroup;
        int byTime = a.At.CompareTo(b.At);
        return byTime != 0 ? byTime : string.CompareOrdinal(a.Key, b.Key);
    }

    // ---- Gaps and slivers ------------------------------------------------

    /// A stretch where nothing shows, and the events on its two sides.
    internal class Gap : Span
    {
        public List<EventInfo> Before = new List<EventInfo>();
        public EventInfo After;
        public Gap(double start, double end) : base(start, end) { }
    }

    static List<Finding> Gaps(Movie movie, Notes notes)
    {
        List<Finding> found = new List<Finding>();
        foreach (Gap gap in GapsOf(movie))
        {
            if (Frames(gap.Length, movie) < 1 - FRAME_ROUNDING) continue;
            string length = LengthText(gap.Length, movie);
            Finding finding = Found(gap.Start, "Nothing shows for " + length + "." + MutedUnder(movie, gap), GapKey(gap));
            if (gap.Start <= ROUNDING)
            {
                finding.OnPurpose = true;
                finding.Text = "The movie starts with " + length + " of black." + MutedUnder(movie, gap);
            }
            else if (EndsInFade(gap))
            {
                finding.OnPurpose = true;
                finding.Text = length + " of black after a fade out." + MutedUnder(movie, gap);
            }
            found.Add(finding);
        }
        return found;
    }

    /// Every stretch, from the start of the movie to the end of its last
    /// picture, where no footage and no title card shows.
    internal static List<Gap> GapsOf(Movie movie)
    {
        List<EventInfo> covers = Covers(movie);
        double last = 0;
        foreach (EventInfo ev in movie.EventsOf(delegate(EventInfo e) { return e.Track.Video && e.Shows && !e.Track.HoldsNameplates; })) last = Math.Max(last, ev.End);
        List<Gap> gaps = new List<Gap>();
        double until = 0;
        foreach (EventInfo ev in covers)
        {
            if (ev.Start > until + ROUNDING) gaps.Add(GapBetween(covers, until, ev.Start, ev));
            until = Math.Max(until, ev.End);
        }
        if (last > until + ROUNDING) gaps.Add(GapBetween(covers, until, last, null));
        return gaps;
    }

    static Gap GapBetween(List<EventInfo> covers, double start, double end, EventInfo after)
    {
        Gap gap = new Gap(start, end);
        gap.Before = covers.FindAll(delegate(EventInfo ev) { return Math.Abs(ev.End - start) <= ROUNDING; });
        gap.After = after;
        return gap;
    }

    /// The events that fill the picture: footage, and title cards on any track.
    static List<EventInfo> Covers(Movie movie)
    {
        List<EventInfo> footage = movie.EventsOf(delegate(EventInfo ev) { return ev.Track.Footage && ev.Shows; });
        return movie.EventsOf(delegate(EventInfo ev) { return ev.Shows && ev.Track.Video && (ev.Track.Footage || IsTitleCard(ev, footage)); });
    }

    /// Whether generated media on a track that isn't footage is there by
    /// itself, like a title between two clips. Letterbox bars, a vignette or a
    /// caption lie over the footage, and the black under them is still black.
    internal static bool IsTitleCard(EventInfo ev, List<EventInfo> footage)
    {
        return ev.Kind == Kind.Generated && !ev.Track.HoldsNameplates && ev.Length - Uncovered(ev, footage) < ev.Length * TITLE_CARD_SHARE;
    }

    /// Whether every clip that ends where the gap starts fades out.
    static bool EndsInFade(Gap gap)
    {
        return gap.Before.Count > 0 && gap.Before.TrueForAll(delegate(EventInfo ev) { return ev.FadeOut > ROUNDING; });
    }

    /// Says so when a muted clip or track is why a gap is one.
    static string MutedUnder(Movie movie, Span gap)
    {
        List<EventInfo> muted = movie.EventsOf(delegate(EventInfo ev) { return ev.Track.Footage && ev.Kind != Kind.Empty && !ev.Shows && Overlap(ev, gap) > ROUNDING; });
        return muted.Count > 0 ? " A clip is there on " + muted[0].Track.Label + ", but it's muted." : "";
    }

    static string GapKey(Gap gap)
    {
        return (gap.Before.Count > 0 ? EndPlace(gap.Before[0]) : "start") + "|" + (gap.After == null ? "end" : Place(gap.After));
    }

    static List<Finding> Slivers(Movie movie, Notes notes)
    {
        List<Finding> found = new List<Finding>();
        List<Gap> gaps = GapsOf(movie);
        // From a frame up, the gap check has them when it is on.
        double most = notes.Ticked.Contains("gaps") ? 1 : SLIVER_FRAMES;
        foreach (Gap gap in gaps)
        {
            if (Frames(gap.Length, movie) < most - FRAME_ROUNDING) found.Add(Found(gap.Start, "Nothing shows for " + LengthText(gap.Length, movie) + ".", GapKey(gap)));
        }
        List<EventInfo> covers = Covers(movie);
        foreach (TrackInfo track in movie.Tracks)
        {
            if (!track.Video || !track.Plays) continue;
            if (track.Footage) found.AddRange(FlashesUnder(movie, track, covers, gaps));
            foreach (EventInfo ev in track.Events)
            {
                if (ev.Shows && Frames(ev.Length, movie) < SLIVER_FRAMES - FRAME_ROUNDING) found.Add(Found(ev.Start, "A bit of clip, " + LengthText(ev.Length, movie) + " long.", Place(ev), ev));
            }
        }
        return found;
    }

    /// The gaps under 2 frames on one footage track that another track fills,
    /// so that one flashes up. Not where a track above it hides the gap, nor
    /// where nothing shows (`gaps`).
    static List<Finding> FlashesUnder(Movie movie, TrackInfo track, List<EventInfo> covers, List<Gap> gaps)
    {
        List<Finding> found = new List<Finding>();
        List<EventInfo> events = track.Events.FindAll(delegate(EventInfo ev) { return ev.Shows; });
        events.Sort(ByStart);
        EventInfo before = null;
        foreach (EventInfo ev in events)
        {
            if (before != null && ev.Start > before.End + ROUNDING && Frames(ev.Start - before.End, movie) < SLIVER_FRAMES - FRAME_ROUNDING)
            {
                Span gap = new Span(before.End, ev.Start);
                bool black = gaps.Exists(delegate(Gap g) { return g.Start < gap.End - ROUNDING && g.End > gap.Start + ROUNDING; });
                bool hidden = covers.Exists(delegate(EventInfo c) { return c.Track.Number < track.Number && c.Start <= gap.Start + ROUNDING && c.End >= gap.End - ROUNDING; });
                if (!black && !hidden) found.Add(Found(gap.Start, "A gap of " + LengthText(gap.Length, movie) + ": the track under it shows for a moment.", EndPlace(before) + "|" + Place(ev), before, ev));
            }
            if (before == null || ev.End > before.End) before = ev;
        }
        return found;
    }

    // ---- Nameplates ------------------------------------------------------

    static List<Finding> Nameplates(Movie movie, Notes notes)
    {
        List<Finding> found = new List<Finding>();
        List<EventInfo> plates = movie.EventsOf(delegate(EventInfo ev) { return ev.Track.HoldsNameplates && ev.Shows; });
        if (plates.Count == 0)
        {
            notes.Lines.Add("Nameplates weren't checked: no track with \"Nameplates\" in its name has any.");
            return found;
        }
        double slack = NAMEPLATE_SLACK_FRAMES * movie.Frame;
        List<EventInfo> clips = movie.Clips().FindAll(delegate(EventInfo ev) { return !movie.Lists.IsHud(ev.File); });
        List<Finding> missing = new List<Finding>();
        foreach (EventInfo clip in clips)
        {
            double without = Uncovered(clip, plates);
            if (without >= clip.Length - ROUNDING)
            {
                Finding piecesBefore = missing.Find(delegate(Finding finding) { return RunsOnInto(finding.Events[finding.Events.Count - 1], clip, slack); });
                if (piecesBefore == null)
                {
                    missing.Add(Found(clip.Start, "No nameplate over this clip.", "none|" + Place(clip), clip));
                    continue;
                }
                piecesBefore.Events.Add(clip);
                piecesBefore.Text = "No nameplate over this clip (" + piecesBefore.Events.Count + " pieces).";
                continue;
            }
            if (without > Math.Min(slack, clip.Length / 2)) found.Add(Found(clip.Start, "No nameplate over " + LengthText(without, movie) + " of this clip.", "part|" + Place(clip), clip));
            EventInfo wrong = WrongPlate(movie, clip, plates, slack);
            if (wrong != null) found.Add(Found(Math.Max(clip.Start, wrong.Start), "This clip is " + movie.Lists.Find(clip.File).Player + "'s, but the nameplate over it is " + movie.Lists.OwnerOf(wrong.File) + "'s.", "wrong|" + Place(clip), clip, wrong));
        }
        found.AddRange(missing);
        found.AddRange(PlatesWithoutClips(movie, plates, slack));
        return found;
    }

    /// Whether `next` is the next piece of the clip `piece` is of: a clip cut
    /// in pieces is one clip to a nameplate.
    static bool RunsOnInto(EventInfo piece, EventInfo next, double slack)
    {
        return piece.Track == next.Track && SameFile(piece, next) && next.Start <= piece.End + slack;
    }

    /// The nameplate of another player over `clip`, where it has none that
    /// may be its own; null without one. It goes by the clip list, so a
    /// nameplate in no list may be anyone's.
    static EventInfo WrongPlate(Movie movie, EventInfo clip, List<EventInfo> plates, double slack)
    {
        ListedClip listed = movie.Lists.Find(clip.File);
        if (listed == null || string.IsNullOrEmpty(listed.Player)) return null;
        List<EventInfo> others = plates.FindAll(delegate(EventInfo plate) { return Overlap(plate, clip) > 0 && movie.Lists.IsAnothers(plate.File, listed); });
        List<EventInfo> own = plates.FindAll(delegate(EventInfo plate) { return !others.Contains(plate); });
        // Two crossfaded clips have both nameplates over the crossfade.
        double bare = Uncovered(clip, own);
        double without = Uncovered(clip, plates);
        return bare - without > Math.Min(slack, clip.Length / 2) ? others[0] : null;
    }

    static List<Finding> PlatesWithoutClips(Movie movie, List<EventInfo> plates, double slack)
    {
        List<EventInfo> footage = movie.EventsOf(delegate(EventInfo ev) { return ev.Track.Footage && ev.Shows; });
        // Any picture will do, on a ticked track or not.
        List<EventInfo> pictures = movie.EventsOf(delegate(EventInfo ev)
        {
            return ev.Track.Video && !ev.Track.HoldsNameplates && ev.Shows && (ev.Kind != Kind.Generated || IsTitleCard(ev, footage));
        });
        List<Finding> found = new List<Finding>();
        foreach (EventInfo plate in plates)
        {
            double without = Uncovered(plate, pictures);
            if (without <= Math.Min(slack, plate.Length / 2)) continue;
            bool all = without >= plate.Length - ROUNDING;
            found.Add(Found(plate.Start, all ? "This nameplate has no clip under it." : "No clip under " + LengthText(without, movie) + " of this nameplate.", "bare|" + Place(plate) + "|" + Milliseconds(plate.Length), plate));
        }
        return found;
    }

    // ---- Loops -----------------------------------------------------------

    static List<Finding> Loops(Movie movie, Notes notes)
    {
        List<Finding> found = new List<Finding>();
        foreach (EventInfo clip in movie.Clips())
        {
            bool backwards;
            double? at = StartsOver(clip, movie.Frame, out backwards);
            if (at == null) continue;
            string text = "Runs " + LengthText(clip.Length - at.Value, movie) + " past its file's end, so it starts over here.";
            if (backwards) text = clip.Velocity == null ? "Starts before its file does, so the file's end shows here." : "Runs backwards past its file's start, so the file's end shows from here.";
            found.Add(Found(clip.Start + at.Value, text, Place(clip), clip));
        }
        return found;
    }

    /// When an event runs out of media and starts over, in seconds from its
    /// start; null when it doesn't, or with VEGAS's Loop switch off (it holds
    /// the last frame then). A frame past the end is only rounding.
    internal static double? StartsOver(EventInfo ev, double frame, out bool backwards)
    {
        backwards = false;
        if (!ev.Loops || ev.Missing || ev.MediaLength == null) return null;
        double length = ev.MediaLength.Value;
        double before = PositionAt(ev, 0, frame);
        for (double t = 0; t < ev.Length - ROUNDING; t += frame)
        {
            double next = Math.Min(t + frame, ev.Length);
            double at = PositionAt(ev, next, frame);
            double oneFrame = Math.Abs(at - before) + ROUNDING;
            backwards = at < -oneFrame;
            if (backwards || at > length + oneFrame)
            {
                // Back to where it left the media, a frame or so before.
                double past = backwards ? -at : at - length;
                double speed = Math.Abs(at - before) / (next - t);
                return speed <= 0 ? t : Math.Max(0, next - past / speed);
            }
            before = at;
        }
        return null;
    }

    /// Where in its media an event is `seconds` after its start, in the
    /// media's own time: its speed is the event's rate times the curve.
    internal static double PositionAt(EventInfo ev, double seconds, double frame)
    {
        if (ev.Velocity == null) return ev.MediaStart + seconds * ev.Rate;
        if (ev.Steps == null) ev.Steps = Played(ev, frame);
        double step = Math.Max(0, Math.Min(seconds / frame, ev.Steps.Count - 1));
        int whole = Math.Min((int)step, Math.Max(0, ev.Steps.Count - 2));
        if (ev.Steps.Count < 2) return ev.MediaStart;
        return ev.MediaStart + ev.Steps[whole] + (step - whole) * (ev.Steps[whole + 1] - ev.Steps[whole]);
    }

    /// How much media a curved event has played at each frame from its start,
    /// to a frame past its end.
    static List<double> Played(EventInfo ev, double frame)
    {
        List<double> steps = new List<double>();
        steps.Add(0);
        double speed = ev.Velocity(0);
        for (int i = 1; (i - 1) * frame < ev.Length; i++)
        {
            double next = ev.Velocity(Math.Min(i * frame, ev.Length));
            steps.Add(steps[i - 1] + (speed + next) / 2 * ev.Rate * frame);
            speed = next;
        }
        return steps;
    }

    // ---- Sync ------------------------------------------------------------

    /// How far a sound is from a picture at one moment, in seconds on the
    /// timeline: above 0 the sound is early.
    internal class Lag
    {
        public double At;
        public double Early;
    }

    static List<Finding> Sync(Movie movie, Notes notes)
    {
        List<Finding> found = new List<Finding>();
        List<EventInfo> clips = movie.EventsOf(delegate(EventInfo ev) { return ev.Kind == Kind.Clip && !ev.Muted; });
        List<EventInfo> sounds = movie.EventsOf(delegate(EventInfo ev) { return ev.Kind == Kind.Sound && ev.Shows; });
        foreach (EventInfo clip in movie.Clips())
        {
            List<EventInfo> own = SoundsOf(clip, clips, sounds, movie.Frame);
            Finding finding = null;
            double least = 0, most = 0;
            foreach (EventInfo sound in own)
            {
                foreach (Lag lag in LagsOf(clip, sound, movie.Frame))
                {
                    if (InSync(clip, lag, movie.Frame) || own.Exists(delegate(EventInfo other) { return other != sound && IsInSyncAt(clip, other, lag.At, movie.Frame); })) continue;
                    if (finding == null)
                    {
                        finding = Found(lag.At, "", Place(clip), clip);
                        least = most = lag.Early;
                    }
                    finding.At = Math.Min(finding.At, lag.At);
                    least = Math.Min(least, lag.Early);
                    most = Math.Max(most, lag.Early);
                    if (!finding.Events.Contains(sound)) finding.Events.Add(sound);
                }
            }
            if (finding == null) continue;
            finding.Text = LagText(least, most, movie);
            found.Add(finding);
        }
        return found;
    }

    static string LagText(double least, double most, Movie movie)
    {
        double worst = Math.Abs(least) > Math.Abs(most) ? least : most;
        if (Frames(most - least, movie) > SYNC_FRAMES) return "The sound drifts from the picture, up to " + LengthText(Math.Abs(worst), movie) + " out.";
        return "The sound is " + LengthText(Math.Abs(worst), movie) + (worst > 0 ? " early." : " late.");
    }

    /// The sounds that belong with `clip`: of the same file, over some of the
    /// same time. The ones grouped with it when there are any, else those that
    /// aren't another clip's (one that runs on under the next clip is).
    static List<EventInfo> SoundsOf(EventInfo clip, List<EventInfo> clips, List<EventInfo> sounds, double frame)
    {
        List<EventInfo> near = sounds.FindAll(delegate(EventInfo sound) { return SameFile(sound, clip) && Overlap(sound, clip) > frame; });
        List<EventInfo> grouped = near.FindAll(delegate(EventInfo sound) { return SameGroup(sound, clip); });
        return (grouped.Count > 0 ? grouped : near).FindAll(delegate(EventInfo sound)
        {
            return !clips.Exists(delegate(EventInfo other)
            {
                if (other == clip || !SameFile(other, sound) || Overlap(other, sound) <= frame) return false;
                return (grouped.Count == 0 && SameGroup(other, sound)) || IsInSync(other, sound, frame);
            });
        });
    }

    static bool SameGroup(EventInfo a, EventInfo b)
    {
        return a.Group != null && b.Group != null && a.Group.Equals(b.Group);
    }

    /// Whether `sound` is in sync with `clip` wherever both play, and that is
    /// known.
    static bool IsInSync(EventInfo clip, EventInfo sound, double frame)
    {
        List<Lag> lags = LagsOf(clip, sound, frame);
        return lags.Count > 0 && lags.TrueForAll(delegate(Lag lag) { return InSync(clip, lag, frame); });
    }

    static bool IsInSyncAt(EventInfo clip, EventInfo sound, double at, double frame)
    {
        if (at < sound.Start - ROUNDING || at > sound.End + ROUNDING) return false;
        Lag lag = LagAt(clip, sound, at, frame);
        return lag != null && InSync(clip, lag, frame);
    }

    static bool InSync(EventInfo clip, Lag lag, double frame)
    {
        return Math.Abs(lag.Early) <= ((clip.Velocity == null ? SYNC_FRAMES : SYNC_FRAMES_WITH_CURVE) + FRAME_ROUNDING) * frame;
    }

    /// How far apart the two are at the start, the middle and the end of the
    /// time both play, where that is known.
    internal static List<Lag> LagsOf(EventInfo clip, EventInfo sound, double frame)
    {
        List<Lag> lags = new List<Lag>();
        double start = Math.Max(clip.Start, sound.Start), end = Math.Min(clip.End, sound.End);
        foreach (double at in new double[] { start, (start + end) / 2, end })
        {
            Lag lag = LagAt(clip, sound, at, frame);
            if (lag != null) lags.Add(lag);
        }
        return lags;
    }

    static Lag LagAt(EventInfo clip, EventInfo sound, double at, double frame)
    {
        double? seen = FileTimeAt(clip, at, frame), heard = FileTimeAt(sound, at, frame);
        if (seen == null || heard == null) return null;
        Lag lag = new Lag();
        lag.At = at;
        // The sound's speed turns the file's time into the timeline's.
        lag.Early = (heard.Value - seen.Value) / sound.Rate * (sound.Reversed ? -1 : 1);
        return lag;
    }

    /// The moment of its file an event plays at `at` on the timeline; null
    /// past the media's ends (it starts over there) and when VEGAS can't say.
    static double? FileTimeAt(EventInfo ev, double at, double frame)
    {
        if (ev.PartStart == null || ev.MediaLength == null) return null;
        double position = PositionAt(ev, at - ev.Start, frame);
        if (position < -frame || position > ev.MediaLength + frame) return null;
        return ev.PartStart + (ev.Reversed ? ev.MediaLength - position : position);
    }

    // ---- Missing media, muted and soloed ---------------------------------

    static List<Finding> MissingMedia(Movie movie, Notes notes)
    {
        Dictionary<string, Finding> byFile = new Dictionary<string, Finding>();
        foreach (EventInfo ev in movie.EventsOf(delegate(EventInfo e) { return e.Missing; }))
        {
            string key = PathKey(ev.File);
            if (!byFile.ContainsKey(key)) byFile[key] = Found(ev.Start, "", key);
            Finding finding = byFile[key];
            finding.Events.Add(ev);
            finding.Track = finding.Events[0].Track.Label;
            finding.Text = "VEGAS can't find " + NameOf(ev.File) + (finding.Events.Count > 1 ? " (" + finding.Events.Count + " events play it)." : ".");
        }
        return new List<Finding>(byFile.Values);
    }

    static List<Finding> MutedOrSoloed(Movie movie, Notes notes)
    {
        List<Finding> found = new List<Finding>();
        foreach (TrackInfo track in movie.Tracks)
        {
            List<EventInfo> events = track.Events.FindAll(delegate(EventInfo ev) { return ev.Kind != Kind.Empty; });
            if (events.Count == 0) continue;
            events.Sort(ByStart);
            string kind = track.Video ? "video" : "sound";
            string key = kind + "|" + (track.Name.Length > 0 ? track.Name : track.Number.ToString(CultureInfo.InvariantCulture));
            string gone = track.Video ? " won't show." : " won't be heard.";
            if (track.Muted) found.Add(Found(events[0].Start, "This track is muted: " + (events.Count == 1 ? "its clip" : "its " + events.Count + " clips") + gone, "track|" + key, events[0]));
            // Alone of its kind, solo leaves nothing out.
            bool leavesOut = movie.Tracks.Exists(delegate(TrackInfo other) { return other.Video == track.Video && !other.Soloed && !other.Muted && other.Events.Count > 0; });
            if (track.Soloed && leavesOut) found.Add(Found(events[0].Start, "This track is soloed: the other " + kind + " tracks" + gone, "solo|" + key, events[0]));
            List<EventInfo> muted = events.FindAll(delegate(EventInfo ev) { return ev.Muted; });
            if (track.Muted || muted.Count == 0) continue;
            found.Add(Found(muted[0].Start, (muted.Count == 1 ? "This clip is muted, so it" : muted.Count + " clips on this track are muted, so they") + gone, "clips|" + key + "|" + muted.Count, muted.ToArray()));
        }
        return found;
    }

    // ---- What the checks share -------------------------------------------

    static double Overlap(EventInfo ev, EventInfo other)
    {
        return Overlap(ev, new Span(other.Start, other.End));
    }

    static double Overlap(EventInfo ev, Span span)
    {
        return Math.Min(ev.End, span.End) - Math.Max(ev.Start, span.Start);
    }

    /// How many seconds of `ev` none of `over` lies over.
    internal static double Uncovered(EventInfo ev, List<EventInfo> over)
    {
        double without = 0, until = ev.Start;
        List<EventInfo> sorted = new List<EventInfo>(over);
        sorted.Sort(ByStart);
        foreach (EventInfo other in sorted)
        {
            if (other.End <= until || other.Start >= ev.End) continue;
            without += Math.Max(0, other.Start - until);
            until = other.End;
        }
        return without + Math.Max(0, ev.End - until);
    }

    static bool SameFile(EventInfo a, EventInfo b)
    {
        return a.File != null && b.File != null && PathKey(a.File) == PathKey(b.File);
    }

    static double Frames(double seconds, Movie movie)
    {
        return seconds / movie.Frame;
    }

    /// "less than a frame", "3 frames", "1 second", "1.5 seconds".
    internal static string LengthText(double seconds, Movie movie)
    {
        double frames = Frames(seconds, movie);
        if (frames < 1 - FRAME_ROUNDING) return "less than a frame";
        if (seconds >= 1)
        {
            string number = seconds.ToString("0.#", CultureInfo.InvariantCulture);
            return number + (number == "1" ? " second" : " seconds");
        }
        // Down, so "under 2 frames" never reads as 2.
        int whole = (int)Math.Floor(frames + FRAME_ROUNDING);
        return whole + (whole == 1 ? " frame" : " frames");
    }

    /// An event in an ignored result: its file and where in it the event
    /// starts, or its track and time without a file.
    static string Place(EventInfo ev)
    {
        return ev.File == null ? ev.Track.Label + "@" + Milliseconds(ev.Start) : NameOf(ev.File) + "@" + Milliseconds(ev.MediaStart);
    }

    /// The same for where an event ends.
    static string EndPlace(EventInfo ev)
    {
        return Place(ev) + "+" + Milliseconds(ev.Length);
    }

    static string Milliseconds(double seconds)
    {
        return Math.Round(seconds * 1000).ToString("0", CultureInfo.InvariantCulture);
    }

    internal static string PathKey(string path)
    {
        string p = (path ?? "").Replace('/', Path.DirectorySeparatorChar);
        try { p = Path.GetFullPath(p); } catch (Exception) { /* keep it as written */ }
        return p.ToLowerInvariant();
    }

    internal static string NameOf(string path)
    {
        return path.Substring(path.LastIndexOfAny(new char[] { '\\', '/' }) + 1);
    }

    // ---- Which tracks hold footage ---------------------------------------

    /// Ticks the footage tracks: as saved for this project, and by a guess
    /// for a track that isn't in it.
    internal static void TickTracks(Movie movie, ProjectFile saved)
    {
        foreach (TrackInfo track in movie.Tracks)
        {
            bool? was = saved.TickOf(movie, track);
            track.Footage = track.Video && (was ?? LooksLikeFootage(movie, track));
        }
        if (saved.HasTracks || movie.Tracks.Exists(delegate(TrackInfo track) { return track.Footage; })) return;
        // Every track looked like an overlay: the one with most clips it is.
        TrackInfo most = null;
        foreach (TrackInfo track in movie.Tracks) if (ClipTime(track) > 0 && (most == null || ClipTime(track) > ClipTime(most))) most = track;
        if (most != null) most.Footage = true;
    }

    internal static bool LooksLikeFootage(Movie movie, TrackInfo track)
    {
        double time = ClipTime(track);
        if (time <= 0 || track.Name.IndexOf(NAMEPLATE_WORD, StringComparison.OrdinalIgnoreCase) >= 0 || OVERLAY_NAME.IsMatch(track.Name)) return false;
        List<EventInfo> lower = movie.EventsOf(delegate(EventInfo ev) { return ev.Kind == Kind.Clip && ev.Track.Number > track.Number; });
        double alone = 0;
        foreach (EventInfo ev in track.Events) if (ev.Kind == Kind.Clip) alone += Uncovered(ev, lower);
        return time - alone < time * OVERLAY_SHARE;
    }

    static double ClipTime(TrackInfo track)
    {
        double time = 0;
        foreach (EventInfo ev in track.Events) if (ev.Kind == Kind.Clip) time += ev.Length;
        return time;
    }

    // ---- What is remembered ----------------------------------------------

    /// The text file beside the project: its ticked tracks and the results to
    /// ignore. For a project never saved, only this run remembers them.
    internal class ProjectFile
    {
        readonly string path;
        // The tick of each video track, by TrackKey.
        readonly Dictionary<string, bool> tracks = new Dictionary<string, bool>();
        readonly List<string> ignored = new List<string>();

        public bool HasTracks { get { return tracks.Count > 0; } }
        public bool IsKept { get { return path != null; } }

        public ProjectFile(string projectPath)
        {
            path = string.IsNullOrEmpty(projectPath) ? null : Path.ChangeExtension(projectPath, null) + PROJECT_FILE_SUFFIX;
            foreach (string[] parts in ReadLines(path))
            {
                if (parts[0] == "track" && parts.Length == 3) tracks[parts[2]] = parts[1] == "1";
                if (parts[0] == "ignore" && parts.Length == 2) ignored.Add(parts[1]);
            }
        }

        public bool? TickOf(Movie movie, TrackInfo track)
        {
            bool tick;
            return tracks.TryGetValue(TrackKey(movie, track), out tick) ? tick : (bool?)null;
        }

        public bool Ignores(string key) { return ignored.Contains(OneLine(key)); }

        /// Saves the ticks as they are now, when that is a change.
        public void KeepTracks(Movie movie)
        {
            bool changed = false;
            foreach (TrackInfo track in movie.Tracks)
            {
                if (!track.Video || TickOf(movie, track) == track.Footage) continue;
                tracks[TrackKey(movie, track)] = track.Footage;
                changed = true;
            }
            if (changed) Save();
        }

        public void Ignore(string key)
        {
            ignored.Add(OneLine(key));
            Save();
        }

        public void IgnoreNone()
        {
            ignored.Clear();
            Save();
        }

        void Save()
        {
            List<string> lines = new List<string>();
            lines.Add(PROJECT_FILE_HEAD);
            foreach (KeyValuePair<string, bool> track in tracks) lines.Add("track\t" + (track.Value ? "1" : "0") + "\t" + track.Key);
            foreach (string key in ignored) lines.Add("ignore\t" + key);
            WriteLines(path, lines);
        }

        /// A track by its name, or by its place among the ones named alike, so
        /// a track added above doesn't move the ticks.
        static string TrackKey(Movie movie, TrackInfo track)
        {
            int place = 0;
            foreach (TrackInfo other in movie.Tracks)
            {
                if (other.Video && other.Name == track.Name) place++;
                if (other == track) break;
            }
            return OneLine(place + ":" + track.Name);
        }
    }

    /// The user's own choices, for every project: the ticked checks, and the
    /// result Go to last went to, so the next run can go on from it.
    internal class Settings
    {
        readonly string path;
        readonly Dictionary<string, bool> checks = new Dictionary<string, bool>();
        // Null when the last run ended otherwise.
        public string WentToProject;
        public bool WentToOnPurpose;
        public double WentToTime;

        public Settings(string path)
        {
            this.path = path;
            foreach (string[] parts in ReadLines(path))
            {
                if (parts[0] == "check" && parts.Length == 3) checks[parts[2]] = parts[1] == "1";
                double time;
                if (parts[0] != "went to" || parts.Length != 4 || !double.TryParse(parts[2], NumberStyles.Float, CultureInfo.InvariantCulture, out time)) continue;
                WentToOnPurpose = parts[1] == "1";
                WentToTime = time;
                WentToProject = parts[3];
            }
        }

        public bool IsTicked(Check check) { return !checks.ContainsKey(check.Id) || checks[check.Id]; }
        public void Tick(Check check, bool tick) { checks[check.Id] = tick; }

        public void Save()
        {
            List<string> lines = new List<string>();
            foreach (Check check in CHECKS) lines.Add("check\t" + (IsTicked(check) ? "1" : "0") + "\t" + check.Id);
            if (WentToProject != null) lines.Add("went to\t" + (WentToOnPurpose ? "1" : "0") + "\t" + WentToTime.ToString("R", CultureInfo.InvariantCulture) + "\t" + OneLine(WentToProject));
            WriteLines(path, lines);
        }
    }

    static string OneLine(string text)
    {
        return text.Replace('\t', ' ').Replace('\r', ' ').Replace('\n', ' ');
    }

    /// The tab-separated lines of a file; none when it isn't there or can't be
    /// read, and everything is then as on a first run.
    static List<string[]> ReadLines(string path)
    {
        List<string[]> lines = new List<string[]>();
        if (path == null) return lines;
        try
        {
            if (File.Exists(path)) foreach (string line in File.ReadAllLines(path, Encoding.UTF8)) lines.Add(line.Split('\t'));
        }
        catch (Exception) { lines.Clear(); }
        return lines;
    }

    static void WriteLines(string path, List<string> lines)
    {
        if (path == null) return;
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            File.WriteAllLines(path, lines.ToArray(), new UTF8Encoding(false));
        }
        catch (Exception e)
        {
            Say("Couldn't save " + path + ", so this won't be remembered: " + e.Message);
        }
    }

    // ---- One run ---------------------------------------------------------

    internal enum Act { Close, GoTo, Mark }

    /// What the window works with: the movie, what is remembered, and the
    /// results of the last check.
    internal class Session
    {
        public Movie Movie;
        public ProjectFile Project;
        public Settings Settings;
        // How a time is shown (the project's ruler format in VEGAS).
        public Converter<double, string> TimeText;
        // Whether an earlier run's markers are on the timeline.
        public bool HasMarks;
        // Null until RunTicked has run.
        public List<Finding> Results;
        // What a check had to say beside its results.
        public List<string> NoteLines = new List<string>();
        public int Ignored;
        // What to do once the window has closed.
        public Act Act;
        public Finding Chosen;

        public void RunTicked()
        {
            Project.KeepTracks(Movie);
            Settings.Save();
            Notes notes = new Notes();
            foreach (Check check in CHECKS) if (Settings.IsTicked(check)) notes.Ticked.Add(check.Id);
            Results = RunChecks(Movie, notes);
            Ignored = Results.RemoveAll(delegate(Finding finding) { return Project.Ignores(finding.Key); });
            NoteLines = notes.Lines;
        }

        public void Ignore(Finding finding)
        {
            Project.Ignore(finding.Key);
            Results.Remove(finding);
            Ignored++;
        }

        public void IgnoreNone()
        {
            Project.IgnoreNone();
            RunTicked();
        }

        public List<Finding> Problems()
        {
            return Results.FindAll(delegate(Finding finding) { return !finding.OnPurpose; });
        }

        /// The line above the results.
        public string Summary()
        {
            int problems = Problems().Count, onPurpose = Results.Count - problems;
            string text = problems == 0 ? "No problems found" : Count(problems, "problem");
            if (onPurpose > 0) text += ", " + onPurpose + " probably on purpose";
            text += ".";
            foreach (string line in NoteLines) text += " " + line;
            return text;
        }

        /// The result after the one Go to went to in the last run, when that
        /// was in this project; else the first. Null without any.
        public Finding Next()
        {
            if (Results.Count == 0) return null;
            if (Settings.WentToProject != Movie.Path) return Results[0];
            Finding from = new Finding();
            from.OnPurpose = Settings.WentToOnPurpose;
            from.At = Settings.WentToTime + ROUNDING;
            from.Key = "";
            return Results.Find(delegate(Finding finding) { return InOrder(finding, from) > 0; }) ?? Results[0];
        }
    }

    public void FromVegas(Vegas vegas)
    {
        string appData = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
        Run(vegas, Path.Combine(Path.Combine(Path.Combine(appData, APP_FOLDER), SETTINGS_FOLDER), SETTINGS_FILE), ShowWindow, Say);
    }

    /// The whole run: reads the timeline, shows the window (`ask` fills in what
    /// to do then), and does it. `show` shows the end box.
    internal static void Run(Vegas vegas, string settingsFile, Action<Session> ask, Action<string> show)
    {
        Movie movie = ReadMovie(vegas.Project);
        if (!movie.Tracks.Exists(delegate(TrackInfo track) { return ClipTime(track) > 0; }))
        {
            show("There are no video clips on the timeline.");
            return;
        }
        Session session = new Session();
        session.Movie = movie;
        session.Project = new ProjectFile(movie.Path);
        session.Settings = new Settings(settingsFile);
        session.TimeText = delegate(double seconds) { return Timecode.FromSeconds(seconds).ToString(); };
        session.HasMarks = OldMarks(vegas.Project).Count > 0;
        TickTracks(movie, session.Project);
        ask(session);
        // The next run opens as new, unless this one went to a result.
        bool wentBefore = session.Settings.WentToProject != null;
        session.Settings.WentToProject = session.Act == Act.GoTo ? movie.Path : null;
        if (session.Act == Act.GoTo)
        {
            session.Settings.WentToOnPurpose = session.Chosen.OnPurpose;
            session.Settings.WentToTime = session.Chosen.At;
            GoTo(vegas, session.Chosen);
        }
        if (session.Act == Act.GoTo || wentBefore) session.Settings.Save();
        if (session.Act == Act.Mark) show(MarkText(session.Problems().Count, Mark(vegas.Project, session.Problems(), movie.Frame)));
    }

    /// Selects the result's events, and no others, and puts the cursor on it.
    static void GoTo(Vegas vegas, Finding finding)
    {
        foreach (Track track in vegas.Project.Tracks)
        {
            foreach (TrackEvent ev in track.Events) if (ev.Selected) ev.Selected = false;
        }
        foreach (EventInfo ev in finding.Events) ((TrackEvent)ev.Source).Selected = true;
        vegas.Transport.CursorPosition = Timecode.FromSeconds(finding.At);
        vegas.UpdateUI();
    }

    static List<Marker> OldMarks(Project project)
    {
        List<Marker> old = new List<Marker>();
        foreach (Marker marker in project.Markers) if ((marker.Label ?? "").StartsWith(MARK_PREFIX, StringComparison.Ordinal)) old.Add(marker);
        return old;
    }

    /// Puts a marker at each problem, and takes an earlier run's off. Returns
    /// how many it took off.
    static int Mark(Project project, List<Finding> problems, double frame)
    {
        List<Marker> old = OldMarks(project);
        using (UndoBlock undo = new UndoBlock(project, UNDO_NAME))
        {
            foreach (Marker marker in old) project.Markers.Remove(marker);
            Dictionary<long, bool> taken = new Dictionary<long, bool>();
            foreach (Marker marker in project.Markers) taken[FrameOf(marker.Position.ToMilliseconds() / 1000.0, frame)] = true;
            foreach (Finding problem in problems)
            {
                long at = FreeFrame(FrameOf(problem.At, frame), taken);
                if (taken.ContainsKey(at)) continue;
                taken[at] = true;
                project.Markers.Add(new Marker(Timecode.FromSeconds(at * frame), MARK_PREFIX + problem.Text));
            }
        }
        return old.Count;
    }

    static long FrameOf(double seconds, double frame)
    {
        return (long)Math.Round(seconds / frame);
    }

    internal static long FreeFrame(long wanted, Dictionary<long, bool> taken)
    {
        for (long at = wanted; at < wanted + FREE_FRAME_TRIES; at++) if (!taken.ContainsKey(at)) return at;
        return wanted;
    }

    static string MarkText(int added, int removed)
    {
        string text = added > 0 ? "Marked " + Count(added, "problem") + " on the timeline. Ctrl+Right Arrow goes to the next marker." : "";
        if (removed > 0) text += (added > 0 ? " " : "") + "Took off " + Count(removed, "marker") + " of an earlier check.";
        return text + "\r\n\r\nCtrl+Z undoes this.";
    }

    static string Count(int n, string what)
    {
        return n + " " + what + (n == 1 ? "" : "s");
    }

    static void Say(string text)
    {
        MessageBox.Show(text, TITLE, MessageBoxButtons.OK, MessageBoxIcon.Information);
    }

    // ---- Reading the timeline --------------------------------------------

    static Movie ReadMovie(Project project)
    {
        Movie movie = new Movie();
        movie.Path = project.FilePath ?? "";
        movie.Frame = 1 / Math.Max(1.0, project.Video.FrameRate);
        Dictionary<bool, bool> soloed = new Dictionary<bool, bool>();
        foreach (Track track in project.Tracks)
        {
            TrackInfo info = new TrackInfo();
            info.Number = track.Index + 1;
            info.Name = (track.Name ?? "").Trim();
            info.Video = track.IsVideo();
            info.Muted = track.Mute;
            info.Soloed = track.Solo;
            if (info.Soloed) soloed[info.Video] = true;
            foreach (TrackEvent ev in track.Events) info.Events.Add(ReadEvent(ev, info));
            movie.Tracks.Add(info);
        }
        // Solo leaves out the tracks of its own kind, picture or sound.
        foreach (TrackInfo info in movie.Tracks) info.Plays = !info.Muted && (info.Soloed || !soloed.ContainsKey(info.Video));
        movie.Lists = ClipListsNear(movie);
        return movie;
    }

    static EventInfo ReadEvent(TrackEvent ev, TrackInfo track)
    {
        EventInfo info = new EventInfo();
        info.Source = ev;
        info.Track = track;
        info.Start = Seconds(ev.Start);
        info.Length = Seconds(ev.Length);
        info.Muted = ev.Mute;
        info.Loops = ev.Loop;
        info.FadeOut = Seconds(ev.FadeOut.Length);
        info.Rate = ev.PlaybackRate > 0 ? ev.PlaybackRate : 1;
        info.Group = ev.IsGrouped ? ev.Group : null;
        Media media = ev.ActiveTake == null ? null : ev.ActiveTake.Media;
        info.Kind = KindOf(media, track.Video);
        if (media == null || media.IsGenerated()) return info;
        Subclip subclip = media as Subclip;
        Media file = subclip == null ? media : subclip.ParentMedia;
        info.File = file == null || string.IsNullOrEmpty(file.FilePath) ? null : file.FilePath;
        if (info.Kind == Kind.Clip && IsStill(info.File)) info.Kind = Kind.Still;
        info.Missing = info.File != null && IsMissing(file);
        // VEGAS gives a take's offset in the timeline's time, so at half speed
        // an offset of 3 s is 1.5 s of video (measured on VEGAS 21 in #1536).
        info.MediaStart = Seconds(ev.ActiveTake.Offset) * info.Rate;
        info.MediaLength = LengthOf(media);
        if (subclip != null) ReadPart(info, subclip);
        VideoEvent video = ev as VideoEvent;
        if (video != null) info.Velocity = VelocityOf(video);
        return info;
    }

    static Kind KindOf(Media media, bool video)
    {
        if (media == null) return Kind.Empty;
        if (!video) return Kind.Sound;
        return media.IsGenerated() ? Kind.Generated : Kind.Clip;
    }

    static bool IsStill(string path)
    {
        return path != null && Array.Exists(STILL_EXTENSIONS, delegate(string ext) { return path.EndsWith(ext, StringComparison.OrdinalIgnoreCase); });
    }

    /// Whether the file is gone. VEGAS knows for one that was gone when the
    /// project opened. A picture is only asked about there: an image
    /// sequence's path is no single file's.
    static bool IsMissing(Media file)
    {
        if (file.IsOffline()) return true;
        return !IsStill(file.FilePath) && !File.Exists(file.FilePath);
    }

    /// How long the media is, or null when VEGAS can't say (it is offline).
    static double? LengthOf(Media media)
    {
        try
        {
            double seconds = Seconds(media.Length);
            return seconds > 0 ? seconds : (double?)null;
        }
        catch (Exception)
        {
            return null;
        }
    }

    static void ReadPart(EventInfo info, Subclip subclip)
    {
        info.PartStart = null;
        try { info.PartStart = Seconds(subclip.Start); }
        catch (Exception) { /* not known: its file is offline */ }
        // Asked for by name, so a VEGAS without it still runs the script.
        try { info.Reversed = true.Equals(subclip.GetType().GetProperty("IsReversed").GetValue(subclip, null)); }
        catch (Exception) { info.PartStart = null; }
    }

    static Converter<double, double> VelocityOf(VideoEvent ev)
    {
        foreach (Envelope envelope in ev.Envelopes)
        {
            if (envelope.Type != EnvelopeType.Velocity) continue;
            Envelope velocity = envelope;
            return delegate(double seconds) { return velocity.ValueAt(Timecode.FromSeconds(seconds)); };
        }
        return null;
    }

    static double Seconds(Timecode time)
    {
        return time.ToMilliseconds() / 1000.0;
    }

    // ---- Studio's clip lists ---------------------------------------------

    /// A clip of a clip list: whose it is, and their nameplate picture.
    internal class ListedClip
    {
        public string Player;
        public string SteamId;
        public string Nameplate;
        // A HUD-only render, laid over its clip.
        public bool Hud;

        public bool IsSamePlayer(ListedClip other)
        {
            return (!string.IsNullOrEmpty(SteamId) && SteamId == other.SteamId) || (!string.IsNullOrEmpty(Player) && Player == other.Player);
        }
    }

    /// The clips of the lists found near the project's clips, by file. The
    /// rules are [DoD Studio] Nameplates' own, simpler: VEGAS scripts can't
    /// share code.
    internal class ClipLists
    {
        readonly Dictionary<string, ListedClip> byPath = new Dictionary<string, ListedClip>();

        /// Adds a clip; a later list's word on it wins.
        public void Add(string path, ListedClip clip) { byPath[PathKey(path)] = clip; }

        /// The clip that is this file, else the only one with its name (its
        /// folder was moved); null without one.
        public ListedClip Find(string path)
        {
            if (path == null) return null;
            ListedClip clip;
            if (byPath.TryGetValue(PathKey(path), out clip)) return clip;
            foreach (KeyValuePair<string, ListedClip> listed in byPath)
            {
                if (NameOf(listed.Key) != NameOf(path).ToLowerInvariant()) continue;
                if (clip != null) return null;
                clip = listed.Value;
            }
            return clip;
        }

        public bool IsHud(string path)
        {
            ListedClip clip = Find(path);
            return clip != null && clip.Hud;
        }

        /// Whether the picture is listed as a nameplate, and never for the
        /// player of `clip`.
        public bool IsAnothers(string picture, ListedClip clip)
        {
            List<ListedClip> owners = OwnersOf(picture);
            return owners.Count > 0 && !owners.Exists(delegate(ListedClip owner) { return owner.IsSamePlayer(clip); });
        }

        public string OwnerOf(string picture) { return OwnersOf(picture)[0].Player; }

        /// The clips whose nameplate the picture is: by its path, else, for
        /// a moved picture, by its name.
        List<ListedClip> OwnersOf(string picture)
        {
            List<ListedClip> owners = new List<ListedClip>(), named = new List<ListedClip>();
            if (picture == null) return owners;
            foreach (ListedClip clip in byPath.Values)
            {
                if (string.IsNullOrEmpty(clip.Nameplate) || string.IsNullOrEmpty(clip.Player)) continue;
                if (PathKey(clip.Nameplate) == PathKey(picture)) owners.Add(clip);
                if (string.Equals(NameOf(clip.Nameplate), NameOf(picture), StringComparison.OrdinalIgnoreCase)) named.Add(clip);
            }
            return owners.Count > 0 ? owners : named;
        }
    }

    /// Reads the clip lists in the clips' folders and the folders above them,
    /// the oldest first.
    static ClipLists ClipListsNear(Movie movie)
    {
        List<string> folders = new List<string>();
        foreach (EventInfo clip in movie.EventsOf(delegate(EventInfo ev) { return ev.Kind == Kind.Clip && ev.File != null; }))
        {
            string folder = FolderOf(clip.File);
            foreach (string near in new string[] { folder, FolderOf(folder) }) if (near != null && !folders.Contains(near)) folders.Add(near);
        }
        List<FileInfo> files = new List<FileInfo>();
        foreach (string folder in folders)
        {
            try { files.AddRange(new DirectoryInfo(folder).GetFiles("*" + CLIP_LIST_SUFFIX)); }
            catch (Exception) { /* gone, or no access: it has no list to offer */ }
        }
        files.Sort(delegate(FileInfo a, FileInfo b) { return a.LastWriteTimeUtc.CompareTo(b.LastWriteTimeUtc); });
        ClipLists lists = new ClipLists();
        foreach (FileInfo file in files)
        {
            try { ReadClipList(File.ReadAllText(file.FullName, Encoding.UTF8), lists); }
            catch (Exception) { /* not a list of ours, or a broken one: the check goes on without it */ }
        }
        return lists;
    }

    static string FolderOf(string path)
    {
        try { return string.IsNullOrEmpty(path) ? null : Path.GetDirectoryName(path); }
        catch (Exception) { return null; }
    }

    internal static void ReadClipList(string text, ClipLists into)
    {
        Dictionary<string, object> root = Json.Parse(text) as Dictionary<string, object>;
        List<object> clips = root == null || Str(root, "format") != CLIP_LIST_FORMAT ? null : Get(root, "clips") as List<object>;
        if (clips == null) return;
        foreach (object item in clips)
        {
            Dictionary<string, object> clip = item as Dictionary<string, object>;
            if (clip == null || string.IsNullOrEmpty(Str(clip, "path"))) continue;
            Dictionary<string, object> player = Get(clip, "player") as Dictionary<string, object> ?? new Dictionary<string, object>();
            ListedClip listed = new ListedClip();
            listed.Player = Str(player, "name");
            listed.SteamId = Str(player, "steam_id");
            listed.Nameplate = Str(clip, "nameplate");
            listed.Hud = true.Equals(Get(clip, "hud"));
            into.Add(Str(clip, "path"), listed);
        }
    }

    static object Get(Dictionary<string, object> obj, string key)
    {
        object value;
        return obj.TryGetValue(key, out value) ? value : null;
    }

    static string Str(Dictionary<string, object> obj, string key)
    {
        return Get(obj, key) as string;
    }

    /// Just enough JSON for the clip list: objects, arrays, strings, numbers,
    /// true, false and null. VEGAS compiles scripts without a JSON library.
    static class Json
    {
        public static object Parse(string text)
        {
            int at = 0;
            object value = ReadValue(text, ref at);
            SkipSpace(text, ref at);
            if (at != text.Length) throw new FormatException("extra text at " + at);
            return value;
        }

        static void SkipSpace(string s, ref int at)
        {
            while (at < s.Length && char.IsWhiteSpace(s[at])) at++;
        }

        static object ReadValue(string s, ref int at)
        {
            SkipSpace(s, ref at);
            if (at >= s.Length) throw new FormatException("unexpected end");
            char c = s[at];
            if (c == '{') return ReadObject(s, ref at);
            if (c == '[') return ReadArray(s, ref at);
            if (c == '"') return ReadString(s, ref at);
            if (Word(s, ref at, "true")) return true;
            if (Word(s, ref at, "false")) return false;
            if (Word(s, ref at, "null")) return null;
            return ReadNumber(s, ref at);
        }

        static bool Word(string s, ref int at, string word)
        {
            if (string.CompareOrdinal(s, at, word, 0, word.Length) != 0) return false;
            at += word.Length;
            return true;
        }

        static Dictionary<string, object> ReadObject(string s, ref int at)
        {
            Dictionary<string, object> obj = new Dictionary<string, object>();
            at++;
            SkipSpace(s, ref at);
            if (at < s.Length && s[at] == '}') { at++; return obj; }
            while (true)
            {
                SkipSpace(s, ref at);
                if (at >= s.Length || s[at] != '"') throw new FormatException("expected a name at " + at);
                string key = ReadString(s, ref at);
                SkipSpace(s, ref at);
                if (at >= s.Length || s[at] != ':') throw new FormatException("expected ':' at " + at);
                at++;
                obj[key] = ReadValue(s, ref at);
                SkipSpace(s, ref at);
                if (at < s.Length && s[at] == ',') { at++; continue; }
                if (at < s.Length && s[at] == '}') { at++; return obj; }
                throw new FormatException("expected ',' or '}' at " + at);
            }
        }

        static List<object> ReadArray(string s, ref int at)
        {
            List<object> list = new List<object>();
            at++;
            SkipSpace(s, ref at);
            if (at < s.Length && s[at] == ']') { at++; return list; }
            while (true)
            {
                list.Add(ReadValue(s, ref at));
                SkipSpace(s, ref at);
                if (at < s.Length && s[at] == ',') { at++; continue; }
                if (at < s.Length && s[at] == ']') { at++; return list; }
                throw new FormatException("expected ',' or ']' at " + at);
            }
        }

        static string ReadString(string s, ref int at)
        {
            StringBuilder text = new StringBuilder();
            at++;
            while (at < s.Length)
            {
                char c = s[at++];
                if (c == '"') return text.ToString();
                if (c != '\\') { text.Append(c); continue; }
                if (at >= s.Length) break;
                char e = s[at++];
                switch (e)
                {
                    case 'n': text.Append('\n'); break;
                    case 'r': text.Append('\r'); break;
                    case 't': text.Append('\t'); break;
                    case 'b': text.Append('\b'); break;
                    case 'f': text.Append('\f'); break;
                    case 'u':
                        if (at + 4 > s.Length) throw new FormatException("bad \\u escape");
                        text.Append((char)int.Parse(s.Substring(at, 4), NumberStyles.HexNumber, CultureInfo.InvariantCulture));
                        at += 4;
                        break;
                    default: text.Append(e); break; // \" \\ \/
                }
            }
            throw new FormatException("unterminated string");
        }

        static double ReadNumber(string s, ref int at)
        {
            int start = at;
            while (at < s.Length && "+-0123456789.eE".IndexOf(s[at]) >= 0) at++;
            double value;
            if (at == start || !double.TryParse(s.Substring(start, at - start), NumberStyles.Float, CultureInfo.InvariantCulture, out value))
            {
                throw new FormatException("bad value at " + start);
            }
            return value;
        }
    }

    // ---- The window ------------------------------------------------------

    static void ShowWindow(Session session)
    {
        using (Window window = new Window(session)) window.ShowDialog();
    }

    /// The tick boxes and the footage tracks on top, the results under them.
    /// It closes to go somewhere: VEGAS can't be used while it is open.
    internal class Window : Form
    {
        // Sizes at 100% scaling.
        const int WIDTH = 900, HEIGHT = 620, TOP_HEIGHT = 206, WHAT_WIDTH = 300;

        readonly Session session;
        readonly float scale;
        readonly CheckedListBox tracks = new CheckedListBox();
        readonly List<TrackInfo> listed = new List<TrackInfo>();
        readonly Label summary = new Label();
        readonly LinkLabel ignored = new LinkLabel();
        readonly ListView results = new ListView();
        readonly Button check = new Button(), goTo = new Button(), ignore = new Button(), mark = new Button();

        public Window(Session session)
        {
            this.session = session;
            Font = SystemFonts.MessageBoxFont;
            using (Graphics graphics = CreateGraphics()) scale = graphics.DpiX / 96;
            Text = TITLE;
            StartPosition = FormStartPosition.CenterScreen;
            MinimizeBox = false;
            ShowIcon = false;
            ShowInTaskbar = false;
            ClientSize = new Size(Scaled(WIDTH), Scaled(HEIGHT));
            MinimumSize = new Size(Scaled(700), Scaled(480));

            TableLayoutPanel rows = new TableLayoutPanel();
            rows.Dock = DockStyle.Fill;
            rows.Padding = new Padding(Scaled(10));
            rows.ColumnCount = 1;
            rows.RowCount = 4;
            rows.RowStyles.Add(new RowStyle(SizeType.Absolute, Scaled(TOP_HEIGHT)));
            rows.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            rows.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            rows.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            rows.Controls.Add(Choices(), 0, 0);
            rows.Controls.Add(CheckRow(), 0, 1);
            rows.Controls.Add(ResultList(), 0, 2);
            rows.Controls.Add(Buttons(), 0, 3);
            Controls.Add(rows);
            ShowResults(null);
            if (session.Settings.WentToProject == session.Movie.Path) RunCheck();
        }

        int Scaled(int size) { return (int)Math.Round(size * scale); }

        Control Choices()
        {
            TableLayoutPanel columns = new TableLayoutPanel();
            columns.Dock = DockStyle.Fill;
            columns.Margin = new Padding(0);
            columns.ColumnCount = 2;
            columns.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 57));
            columns.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 43));

            FlowLayoutPanel boxes = new FlowLayoutPanel();
            boxes.Dock = DockStyle.Fill;
            boxes.FlowDirection = FlowDirection.TopDown;
            boxes.WrapContents = false;
            boxes.AutoScroll = true;
            foreach (Check each in CHECKS)
            {
                Check item = each;
                CheckBox box = new CheckBox();
                box.Text = item.Title + ": " + item.What;
                box.UseMnemonic = false;
                box.AutoSize = true;
                box.Margin = new Padding(Scaled(4), Scaled(1), 0, Scaled(1));
                box.Checked = session.Settings.IsTicked(item);
                box.CheckedChanged += delegate { session.Settings.Tick(item, box.Checked); Changed(); };
                boxes.Controls.Add(box);
            }
            columns.Controls.Add(Boxed("What to check", boxes), 0, 0);

            tracks.Dock = DockStyle.Fill;
            tracks.CheckOnClick = true;
            tracks.IntegralHeight = false;
            tracks.BorderStyle = BorderStyle.None;
            foreach (TrackInfo track in session.Movie.Tracks)
            {
                if (!track.Video) continue;
                listed.Add(track);
                tracks.Items.Add(track.Label + " (" + Count(track.Events.Count, "event") + ")", track.Footage);
            }
            tracks.ItemCheck += delegate(object sender, ItemCheckEventArgs e) { listed[e.Index].Footage = e.NewValue == CheckState.Checked; Changed(); };
            columns.Controls.Add(Boxed("Tracks with footage", tracks), 1, 0);
            return columns;
        }

        Control Boxed(string title, Control inside)
        {
            GroupBox box = new GroupBox();
            box.Text = title;
            box.Dock = DockStyle.Fill;
            box.Padding = new Padding(Scaled(8), Scaled(4), Scaled(8), Scaled(6));
            box.Controls.Add(inside);
            return box;
        }

        Control CheckRow()
        {
            FlowLayoutPanel row = new FlowLayoutPanel();
            row.AutoSize = true;
            row.Dock = DockStyle.Fill;
            row.Margin = new Padding(0, Scaled(4), 0, Scaled(4));
            SetUp(check, "Check", delegate { RunCheck(); });
            summary.AutoSize = true;
            summary.Margin = new Padding(Scaled(8), Scaled(10), 0, 0);
            ignored.AutoSize = true;
            ignored.Margin = new Padding(Scaled(4), Scaled(10), 0, 0);
            ignored.LinkClicked += delegate { session.IgnoreNone(); ShowResults(session.Next()); };
            row.Controls.Add(check);
            row.Controls.Add(summary);
            row.Controls.Add(ignored);
            return row;
        }

        Control ResultList()
        {
            results.Dock = DockStyle.Fill;
            results.View = View.Details;
            results.FullRowSelect = true;
            results.MultiSelect = false;
            results.HideSelection = false;
            results.ShowItemToolTips = true;
            results.HeaderStyle = ColumnHeaderStyle.Nonclickable;
            results.Columns.Add("Time", Scaled(100));
            results.Columns.Add("Check", Scaled(125));
            results.Columns.Add("Track", Scaled(135));
            ColumnHeader what = results.Columns.Add("What", Scaled(WHAT_WIDTH));
            // The rest of the width, with room for a scroll bar.
            results.Resize += delegate { what.Width = Math.Max(Scaled(WHAT_WIDTH), results.Width - Scaled(100 + 125 + 135) - SystemInformation.VerticalScrollBarWidth - 4); };
            results.SelectedIndexChanged += delegate { EnableButtons(); };
            results.ItemActivate += delegate { CloseWith(Act.GoTo); };
            return results;
        }

        Control Buttons()
        {
            FlowLayoutPanel row = new FlowLayoutPanel();
            row.AutoSize = true;
            row.Dock = DockStyle.Fill;
            row.Margin = new Padding(0, Scaled(6), 0, 0);
            Button close = new Button();
            SetUp(goTo, "Go to", delegate { CloseWith(Act.GoTo); });
            SetUp(ignore, "Ignore this one", delegate { IgnoreSelected(); });
            SetUp(mark, "Mark problems on the timeline", delegate { CloseWith(Act.Mark); });
            SetUp(close, "Close", delegate { CloseWith(Act.Close); });
            row.Controls.AddRange(new Control[] { goTo, ignore, mark, close });
            CancelButton = close;
            return row;
        }

        void SetUp(Button button, string text, EventHandler onClick)
        {
            button.Text = text;
            button.AutoSize = true;
            button.Padding = new Padding(Scaled(6), Scaled(2), Scaled(6), Scaled(2));
            button.Click += onClick;
        }

        /// The ticks are no longer the ones the results are for.
        void Changed()
        {
            if (session.Results == null) return;
            session.Results = null;
            ShowResults(null);
        }

        void RunCheck()
        {
            bool anyTrack = listed.Exists(delegate(TrackInfo track) { return track.Footage; });
            if (!anyTrack || !Array.Exists(CHECKS, session.Settings.IsTicked))
            {
                summary.Text = anyTrack ? "Tick at least one check." : "Tick at least one track with footage.";
                return;
            }
            Cursor = Cursors.WaitCursor;
            try { session.RunTicked(); }
            finally { Cursor = Cursors.Default; }
            ShowResults(session.Next());
        }

        Finding Selected()
        {
            return results.SelectedItems.Count == 0 ? null : results.SelectedItems[0].Tag as Finding;
        }

        void IgnoreSelected()
        {
            Finding gone = Selected();
            if (gone == null) return;
            int at = session.Results.IndexOf(gone);
            session.Ignore(gone);
            ShowResults(session.Results.Count == 0 ? null : session.Results[Math.Min(at, session.Results.Count - 1)]);
        }

        void CloseWith(Act act)
        {
            session.Act = act;
            session.Chosen = Selected();
            if (act == Act.GoTo && session.Chosen == null) return;
            Close();
        }

        /// Fills the list and selects `selected`.
        void ShowResults(Finding selected)
        {
            bool done = session.Results != null;
            results.BeginUpdate();
            results.Items.Clear();
            foreach (Finding finding in session.Results ?? new List<Finding>())
            {
                if (finding.OnPurpose && (results.Items.Count == 0 || !((Finding)results.Items[results.Items.Count - 1].Tag).OnPurpose)) results.Items.Add(Heading("Probably on purpose"));
                ListViewItem row = new ListViewItem(new string[] { session.TimeText(finding.At), finding.Check.Title, finding.Track, finding.Text });
                row.Tag = finding;
                row.ToolTipText = finding.Text;
                results.Items.Add(row);
                if (finding != selected) continue;
                row.Selected = true;
                row.Focused = true;
                row.EnsureVisible();
            }
            results.EndUpdate();
            summary.Text = done ? session.Summary() : "Tick what to check and which tracks hold your footage, then press Check.";
            ignored.Text = done && session.Ignored > 0 ? session.Ignored + " ignored: show them again" : "";
            ignored.Visible = ignored.Text.Length > 0;
            EnableButtons();
            if (selected != null) ActiveControl = results;
        }

        /// A row that names the group under it. It has no finding, so no
        /// button works on it.
        ListViewItem Heading(string text)
        {
            ListViewItem row = new ListViewItem(new string[] { "", "", "", text });
            row.Font = new Font(Font, FontStyle.Bold);
            row.BackColor = SystemColors.Control;
            row.ForeColor = SystemColors.ControlText;
            return row;
        }

        void EnableButtons()
        {
            goTo.Enabled = ignore.Enabled = Selected() != null;
            mark.Enabled = session.Results != null && (session.HasMarks || session.Problems().Count > 0);
            AcceptButton = goTo.Enabled ? goTo : check;
        }
    }
}
