/**
 * [DoD Studio] Nameplates (#429), a VEGAS Pro 21 script.
 *
 * Puts each player's nameplate picture on its own video track above their
 * highlight clips, lined up with each clip's start and length, so the
 * nameplate can be moved, resized, faded or removed per clip and is drawn at
 * the project's resolution (never upscaled with the footage).
 *
 * Who each clip is, and which picture, comes from the clip list DoD Studio
 * saves beside its VEGAS EDL (Render tab > Export VEGAS EDL...): a file
 * ending in .dodstudio.json. Pictures are set per player on Configuration >
 * Players > Nameplate. How to use it: docs/vegas_nameplates.md.
 *
 * A clip cut into several back-to-back events (slowed or sped up in VEGAS)
 * gets one nameplate over the whole run, not one per piece. So do back-to-back
 * clips of the same player (JOIN_SAME_PLAYER below).
 *
 * Each one fades in and out; IN_STYLE and OUT_STYLE below make it cut or
 * slide instead (#1404).
 *
 * Run it from Tools > Scripting > Run Script... with the clips on the
 * timeline. With some clips selected it does only those (File > Import > EDL
 * leaves the first imported clip selected: use Edit > Select None first); with
 * none selected, every clip. It looks for clip lists in the clips' own folders (and the
 * folder above each), and asks for one when it finds none that fits.
 *
 * It never saves the project. Everything it adds is one undo step
 * (Edit > Undo "DoD Studio nameplates", or Ctrl+Z). Running it again reuses
 * the "Nameplates" track and adds only the clips that have no nameplate over
 * their exact start and length yet (one showing another listed player's
 * picture doesn't count).
 */

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Windows.Forms;
using ScriptPortal.Vegas;

public class EntryPoint
{
    // ---- Defaults: change these to taste, then run the script again. ----

    // The nameplate's height, as a share of the frame's height (0.2 = a fifth).
    // Its width follows from the picture's own shape.
    const double NAMEPLATE_HEIGHT = 0.20;

    // The gap between the nameplate and the frame's edges, as a share of the
    // frame's height.
    const double MARGIN = 0.04;

    // Which corner it sits in: "BottomLeft", "BottomRight", "TopLeft" or
    // "TopRight".
    const string CORNER = "BottomLeft";

    // How a nameplate comes in at the clip's start and goes out at its end:
    // "Fade", "Cut" (there from the first frame to the last) or "Slide" (in
    // from, and out to, the side of the frame its corner is on). The two can
    // differ.
    const string IN_STYLE = "Fade";
    const string OUT_STYLE = "Fade";

    // How long the fade or slide takes, in seconds; 0 is a cut. It never takes
    // more than a third of a short clip.
    const double IN_SECONDS = 0.25;
    const double OUT_SECONDS = 0.25;

    // The new track's name.
    const string TRACK_NAME = "Nameplates";

    // Events of one clip that touch within this many frames (or overlap, like
    // a crossfade) share one nameplate: a clip cut into pieces and slowed
    // down in VEGAS is still one clip.
    const int JOIN_FRAMES = 4;

    // Back-to-back clips of the same player (the same nameplate picture in the
    // clip list), on the same track and touching as above, share one
    // nameplate too, so it doesn't fade out and straight back in at the cut.
    // false gives every clip its own fade-in.
    const bool JOIN_SAME_PLAYER = true;

    // What the clip lists' file names end with, and the undo step's name.
    const string MANIFEST_SUFFIX = ".dodstudio.json";
    const string MANIFEST_FORMAT = "dodstudio-clip-manifest";
    const string UNDO_NAME = "DoD Studio nameplates";
    const string TITLE = "[DoD Studio] Nameplates";

    // ---------------------------------------------------------------------

    /// One clip of a clip list: its file, its player's name and nameplate.
    internal class ClipEntry
    {
        public string Path;
        public string Player;
        // The player's SteamID from the clip list: who they are when two
        // players share a name or one has several.
        public string SteamId;
        public string Nameplate;
        // A HUD-only render laid over its clip: ours, but it takes no nameplate.
        public bool Hud;
    }

    /// The clip lists read so far: each clip by its full path, and by its
    /// file name alone (for clips moved since the list was saved).
    internal class Manifests
    {
        public Dictionary<string, ClipEntry> ByPath = new Dictionary<string, ClipEntry>();
        public Dictionary<string, List<ClipEntry>> ByName = new Dictionary<string, List<ClipEntry>>();
        // Every folder a listed clip is in.
        public Dictionary<string, bool> Folders = new Dictionary<string, bool>();
        public List<string> Read = new List<string>();
        public List<string> Unreadable = new List<string>();
    }

    public void FromVegas(Vegas vegas)
    {
        string problem = SettingsProblem(IN_STYLE, OUT_STYLE, CORNER);
        if (problem != null)
        {
            Say(problem);
            return;
        }

        Project project = vegas.Project;
        bool selectedOnly;
        List<VideoEvent> clips = ClipsToDo(project, out selectedOnly);
        if (clips.Count == 0)
        {
            Say("There are no video clips on the timeline.");
            return;
        }

        Manifests manifests = new Manifests();
        foreach (string file in ManifestsNear(clips)) ReadManifest(file, manifests);
        if (CountMatches(clips, manifests) == 0)
        {
            string[] picked = AskForManifests(clips);
            if (picked == null) return;
            foreach (string file in picked) ReadManifest(file, manifests);
        }

        Dictionary<VideoEvent, ClipEntry> matched = new Dictionary<VideoEvent, ClipEntry>();
        int notListed = 0;
        int hudPasses = 0;
        foreach (VideoEvent clip in clips)
        {
            ClipEntry entry = Find(manifests, MediaPath(clip));
            if (entry == null) notListed++;
            else if (entry.Hud) hudPasses++;
            else matched[clip] = entry;
        }

        List<VideoEvent> placed = new List<VideoEvent>();
        int noNameplate = 0;
        List<string> missingFiles = new List<string>();
        foreach (KeyValuePair<VideoEvent, ClipEntry> pair in matched)
        {
            string nameplate = pair.Value.Nameplate;
            if (string.IsNullOrEmpty(nameplate)) noNameplate++;
            else if (!File.Exists(nameplate)) { if (!missingFiles.Contains(nameplate)) missingFiles.Add(nameplate); }
            else placed.Add(pair.Key);
        }

        // A clip split into back-to-back events (cut, ctrl-dragged to slow
        // motion) gets one nameplate over the whole run, not one per piece.
        List<Run> runs = RunsToDo(clips, placed, matched);
        int pieces = 0;
        int samePlayerJoins = 0;
        foreach (Run run in runs)
        {
            pieces += run.Events.Count;
            samePlayerJoins += run.SamePlayerJoins;
        }

        // A run that already has a nameplate over its span (or inside one, as
        // when only the middle clip of a joined run is selected) is left alone,
        // unless that nameplate shows another listed player's picture (#1647).
        VideoTrack existing = FindTrack(project);
        PlateSet known = KnownPlates(manifests);
        List<Run> todo = new List<Run>();
        int alreadyThere = 0;
        foreach (Run run in runs)
        {
            if (existing != null && HasNameplate(existing, run.Start, run.Length, matched[run.Events[0]].Nameplate, IdentityOf(matched[run.Events[0]].SteamId, matched[run.Events[0]].Player), known)) alreadyThere++;
            else todo.Add(run);
        }

        int added = 0;
        int oldNameplates = 0;
        KeptTally kept = new KeptTally();
        if (todo.Count > 0)
        {
            using (UndoBlock undo = new UndoBlock(project, UNDO_NAME))
            {
                VideoTrack track = existing;
                if (track == null)
                {
                    track = new VideoTrack(project, TopTrackIndex(project), TRACK_NAME);
                    project.Tracks.Add(track);
                }
                List<VideoEvent> everyClip = AllClips(project);
                double tolerance = JOIN_FRAMES * 1000.0 / Math.Max(1.0, project.Video.FrameRate);
                List<TrackEvent> addedNow = new List<TrackEvent>();
                foreach (Run run in todo)
                {
                    // Nameplates an earlier run left inside this span (one per
                    // clip before they were joined, or over a clip since
                    // stretched) are replaced by the new one, not left under
                    // it. Collected first, so the new event isn't among them,
                    // and removed only once the new one is in. Another listed
                    // player's nameplate with that player's clip still under
                    // it is kept and counted, never replaced.
                    List<TrackEvent> old = new List<TrackEvent>();
                    ClipEntry own = matched[run.Events[0]];
                    string who = IdentityOf(own.SteamId, own.Player);
                    double runStart = run.Start.ToMilliseconds();
                    double runEnd = (run.Start + run.Length).ToMilliseconds();
                    foreach (TrackEvent ev in track.Events)
                    {
                        // One that starts before the clip and reaches into it
                        // stays, and is counted once so the box can say so;
                        // not one this pass just added, nor another clip's own.
                        if (StartsBeforeAndReaches(ev.Start.ToMilliseconds(), ev.End.ToMilliseconds(), runStart, tolerance)
                            && !kept.Has(ev)
                            && CountsAsKept(addedNow.Contains(ev), FitsAnotherClip(ev, run, everyClip, manifests)))
                        {
                            kept.Keep(ev, KeptTally.ReasonBefore);
                        }
                    }
                    foreach (TrackEvent ev in StartingInside(track, run.Start, run.Length))
                    {
                        bool otherClips = addedNow.Contains(ev) || FitsAnotherClip(ev, run, everyClip, manifests);
                        bool otherPlayer = ProtectsPlate(IsOtherPlayersPlate(ev, own.Nameplate, who, known), ev.Start.ToMilliseconds(), ev.End.ToMilliseconds(), ClipsOfPicture(ev, run, everyClip, manifests, known));
                        if (Replaces(ev.Start.ToMilliseconds(), ev.End.ToMilliseconds(), runStart, runEnd, tolerance, otherClips, otherPlayer)) old.Add(ev);
                        else if (!addedNow.Contains(ev)) kept.Keep(ev, otherPlayer ? KeptTally.ReasonOtherPlayer : KeptTally.ReasonOverlapping);
                    }
                    VideoEvent plate = AddNameplate(project, track, run.Start, run.Length, matched[run.Events[0]]);
                    if (plate == null) continue;
                    added++;
                    addedNow.Add(plate);
                    // One an earlier run of this pass counted as kept may be replaced by this one
                    // (a stale plate reaching into one clip and starting inside another): not both.
                    kept.Replace(old);
                    foreach (TrackEvent ev in old) track.Events.Remove(ev);
                    oldNameplates += old.Count;
                }
                // No picture opened: leave no empty track behind.
                if (existing == null && added == 0) project.Tracks.Remove(track);
            }
        }

        Say(Summary(added, todo.Count - added, alreadyThere, pieces, runs.Count, samePlayerJoins, oldNameplates, kept.Overlapping, kept.Before, kept.OtherPlayers, notListed, hudPasses, noNameplate, missingFiles, manifests, selectedOnly, clips.Count));
    }

    /// The first video track named TRACK_NAME, or null.
    static VideoTrack FindTrack(Project project)
    {
        foreach (Track track in project.Tracks)
        {
            if (track.IsVideo() && track.Name == TRACK_NAME) return (VideoTrack)track;
        }
        return null;
    }

    /// True when `track` has an event over this start and length, or one that
    /// covers all of it (the exact match is the common case), unless that
    /// event is another listed player's nameplate (#1647). `plate` and
    /// `identity` are the run's own picture and player. The times are checked
    /// first: the picture lookup reads VEGAS properties, and it runs for
    /// every run and event.
    static bool HasNameplate(VideoTrack track, Timecode start, Timecode length, string plate, string identity, PlateSet known)
    {
        double from = start.ToMilliseconds();
        double to = from + length.ToMilliseconds();
        foreach (TrackEvent ev in track.Events)
        {
            double evStart = ev.Start.ToMilliseconds();
            if (Covers(evStart, evStart + ev.Length.ToMilliseconds(), from, to) && !IsOtherPlayersPlate(ev, plate, identity, known)) return true;
        }
        return false;
    }

    /// Who a clip-list entry's player is: the SteamID when the list has one,
    /// else the player's name, else nobody (then the picture decides).
    internal static string IdentityOf(string steamId, string name)
    {
        string id = SteamId64Of(steamId);
        if (id != null) return "id:" + id;
        if (!string.IsNullOrEmpty(name)) return "name:" + name;
        return "";
    }

    // The 64-bit SteamID of account 0; a player's id is this plus the account number.
    const long STEAM_ID_BASE = 76561197960265728L;

    /// The 64-bit SteamID (digits) of a clip-list steam_id, or null when it
    /// isn't one: only a 17-digit player id or STEAM_[01]:y:z with a non-zero
    /// account part counts, so a hand-made list's placeholder ("BOT", "STEAM_ID_LAN",
    /// "0", a space, STEAM_0:0:0) falls back to the name instead of making
    /// several players one. STEAM_x:y:z is converted, so both spellings of
    /// one player are one identity.
    internal static string SteamId64Of(string steamId)
    {
        if (steamId == null) return null;
        string text = steamId.Trim();
        long number;
        // By content, not length: STEAM_0:1:6155141 is also 17 characters.
        // The range is the one studio/src/steam_ids.js takes: account 1 to 2^32 - 1.
        if (long.TryParse(text, NumberStyles.None, CultureInfo.InvariantCulture, out number))
        {
            return text.Length == 17 && number > STEAM_ID_BASE && number <= STEAM_ID_BASE + 4294967295L ? text : null;
        }
        string[] parts = text.Split(':');
        if (parts.Length != 3 || !parts[0].StartsWith("STEAM_", StringComparison.OrdinalIgnoreCase) || parts[0].Length != 7) return null;
        long y, account;
        if ((parts[0][6] != '0' && parts[0][6] != '1') || !long.TryParse(parts[1], NumberStyles.None, CultureInfo.InvariantCulture, out y) || y > 1) return null;
        if (!long.TryParse(parts[2], NumberStyles.None, CultureInfo.InvariantCulture, out account) || account == 0 || account > 2147483647L) return null;
        // The universe digit (0 or 1) is ignored: STEAM_0:y:z and STEAM_1:y:z are one account.
        return (STEAM_ID_BASE + account * 2 + y).ToString(CultureInfo.InvariantCulture);
    }

    /// One clip-list nameplate picture and who it is listed for. A caller
    /// gives PlatesOf `Picture` and `Identity`; the entries it returns carry
    /// `Identity` and the lookup keys `Key` and `Name` (not `Picture`).
    internal class PlateEntry
    {
        public string Picture;
        public string Identity;
        public string Key;
        public string Name;
    }

    /// Every picture the clip lists give a nameplate to, with its players.
    internal class PlateSet
    {
        public List<PlateEntry> Entries = new List<PlateEntry>();
    }

    static PlateSet KnownPlates(Manifests manifests)
    {
        List<PlateEntry> given = new List<PlateEntry>();
        foreach (ClipEntry entry in manifests.ByPath.Values)
        {
            PlateEntry e = new PlateEntry();
            e.Picture = entry.Nameplate;
            e.Identity = IdentityOf(entry.SteamId, entry.Player);
            given.Add(e);
        }
        return PlatesOf(given);
    }

    /// The pure part of KnownPlates: entries with no picture add nothing, and
    /// one picture of one player is listed once (one picture of two players
    /// is two entries).
    internal static PlateSet PlatesOf(List<PlateEntry> given)
    {
        PlateSet known = new PlateSet();
        foreach (PlateEntry g in given)
        {
            if (string.IsNullOrEmpty(g.Picture)) continue;
            string key = PathKey(g.Picture);
            string identity = g.Identity ?? "";
            bool seen = false;
            foreach (PlateEntry e in known.Entries) if (e.Key == key && e.Identity == identity) seen = true;
            if (seen) continue;
            PlateEntry entry = new PlateEntry();
            entry.Key = key; entry.Name = NameKey(g.Picture); entry.Identity = identity;
            known.Entries.Add(entry);
        }
        return known;
    }

    /// True when a clip list gives a nameplate to the picture at `key` (a PathKey).
    static bool IsListed(PlateSet known, string key)
    {
        foreach (PlateEntry e in known.Entries) if (e.Key == key) return true;
        return false;
    }

    /// The players (identities) `path` is listed for: by its own path, or, for
    /// a path in no list (a moved picture), by file name.
    static List<string> PlayersOfPicture(string path, PlateSet known)
    {
        string key = PathKey(path);
        bool listed = IsListed(known, key);
        List<string> players = new List<string>();
        foreach (PlateEntry e in known.Entries)
        {
            if (listed ? e.Key == key : e.Name == NameKey(path)) players.Add(e.Identity);
        }
        return players;
    }

    /// True when `ev` is a still of a picture that is another listed player's
    /// nameplate than the run's own (`plate`, `identity`). An event with no file
    /// (generated media) or a picture in no list is not.
    static bool IsOtherPlayersPlate(TrackEvent ev, string plate, string identity, PlateSet known)
    {
        VideoEvent video = ev as VideoEvent;
        string path = video == null ? null : MediaPath(video);
        return IsOtherPlayersPicture(path, plate, identity, known);
    }

    /// The pure part of IsOtherPlayersPlate. A picture at its own listed path
    /// belongs to the players the list gives it to, whatever its file name;
    /// only a path in no list falls back to the file name (a moved picture),
    /// and a moved picture with the run's own file name counts as the run's
    /// own. A picture is another player's when none of its listed players is
    /// the run's player (identity: SteamID, else name; with neither, the picture decides).
    internal static bool IsOtherPlayersPicture(string path, string plate, string identity, PlateSet known)
    {
        if (string.IsNullOrEmpty(path) || string.IsNullOrEmpty(plate)) return false;
        string key = PathKey(path);
        if (key == PathKey(plate)) return false;
        bool listed = IsListed(known, key);
        if (!listed && NameKey(path) == NameKey(plate)) return false;
        List<string> players = PlayersOfPicture(path, known);
        if (players.Count == 0) return false;
        return string.IsNullOrEmpty(identity) || !players.Contains(identity);
    }

    /// True when another player's nameplate is worth keeping: that player has
    /// a clip (`ownerClips`, [start, end] pairs) still under it. Without one
    /// it is stale and the usual replace rule applies.
    internal static bool ProtectsPlate(bool otherPlayers, double plateStart, double plateEnd, List<double[]> ownerClips)
    {
        if (!otherPlayers) return false;
        foreach (double[] clip in ownerClips) if (clip[0] < plateEnd - 0.5 && clip[1] > plateStart + 0.5) return true;
        return false;
    }

    /// The [start, end] of every clip outside `run` that belongs to a player
    /// the picture `ev` shows is listed for.
    static List<double[]> ClipsOfPicture(TrackEvent ev, Run run, List<VideoEvent> everyClip, Manifests manifests, PlateSet known)
    {
        List<double[]> found = new List<double[]>();
        VideoEvent video = ev as VideoEvent;
        string path = video == null ? null : MediaPath(video);
        if (string.IsNullOrEmpty(path)) return found;
        foreach (VideoEvent clip in everyClip)
        {
            if (run.Events.Contains(clip)) continue;
            ClipEntry entry = Find(manifests, MediaPath(clip));
            if (entry == null || entry.Hud || string.IsNullOrEmpty(entry.Nameplate)) continue;
            if (ClipBelongsToPlate(path, entry.Nameplate, IdentityOf(entry.SteamId, entry.Player), known)) found.Add(new double[] { clip.Start.ToMilliseconds(), clip.End.ToMilliseconds() });
        }
        return found;
    }

    /// The pure part of ClipsOfPicture: a clip (its listed picture and
    /// player) belongs to the picture at `path` when its player is one the
    /// picture is listed for (path first, file name only for an unlisted
    /// path); a clip with no player identity falls back to its picture.
    internal static bool ClipBelongsToPlate(string path, string clipPlate, string clipIdentity, PlateSet known)
    {
        if (string.IsNullOrEmpty(path)) return false;
        if (!string.IsNullOrEmpty(clipIdentity)) return PlayersOfPicture(path, known).Contains(clipIdentity);
        string key = PathKey(path);
        return IsListed(known, key) ? PathKey(clipPlate) == key : NameKey(clipPlate) == NameKey(path);
    }

    /// True when an event that starts before a run and reaches into it is a
    /// stale nameplate to report: not one this pass just added, and not
    /// another clip's own exact-fit one.
    internal static bool CountsAsKept(bool addedThisPass, bool fitsAnotherClip)
    {
        return !addedThisPass && !fitsAnotherClip;
    }

    /// The nameplates a pass kept and counted, each once, by reason. An event
    /// kept by one run and replaced by a later one is dropped from its count.
    internal class KeptTally
    {
        public const int ReasonBefore = 0, ReasonOverlapping = 1, ReasonOtherPlayer = 2;
        readonly Dictionary<object, int> reasons = new Dictionary<object, int>();
        readonly int[] counts = new int[3];
        public int Before { get { return counts[ReasonBefore]; } }
        public int Overlapping { get { return counts[ReasonOverlapping]; } }
        public int OtherPlayers { get { return counts[ReasonOtherPlayer]; } }
        public bool Has(object ev) { return reasons.ContainsKey(ev); }
        public void Keep(object ev, int reason)
        {
            if (reasons.ContainsKey(ev)) return;
            reasons[ev] = reason;
            counts[reason]++;
        }
        /// Events a run replaced: none of them is kept any more.
        public void Replace(IEnumerable<object> old)
        {
            foreach (object ev in old) Drop(ev);
        }
        public void Drop(object ev)
        {
            int reason;
            if (!reasons.TryGetValue(ev, out reason)) return;
            reasons.Remove(ev);
            counts[reason]--;
        }
    }

    /// The box's lines about nameplates that were kept, one per reason.
    internal static string KeptLines(int overlapping, int before, int otherPlayers)
    {
        StringBuilder text = new StringBuilder();
        if (overlapping > 0) text.AppendLine(Count(overlapping, "nameplate") + " overlapping the new ones " + (overlapping == 1 ? "was" : "were") + " kept: " + (overlapping == 1 ? "it reaches" : "they reach") + " past the clip or " + (overlapping == 1 ? "belongs" : "belong") + " to another clip. Check " + (overlapping == 1 ? "it" : "them") + " and delete any you don't want.");
        if (before > 0) text.AppendLine(Count(before, "nameplate") + " starting before a clip and reaching into it " + (before == 1 ? "was" : "were") + " kept (was the clip moved later?). Delete " + (before == 1 ? "it" : "them") + " if you don't want " + (before == 1 ? "it" : "them") + ".");
        if (otherPlayers > 0) text.AppendLine(Count(otherPlayers, "nameplate") + " of another player " + (otherPlayers == 1 ? "was" : "were") + " kept: that player's clip is still under " + (otherPlayers == 1 ? "it" : "them") + ".");
        return text.ToString();
    }

    /// True when an event starting before the run reaches more than
    /// `tolerance` into it: it overlaps the new nameplate, and is kept.
    internal static bool StartsBeforeAndReaches(double evStart, double evEnd, double runStart, double tolerance)
    {
        return evStart < runStart - 0.5 && evEnd > runStart + tolerance;
    }

    /// True when [outerStart, outerEnd] holds [start, end], give or take half a millisecond.
    internal static bool Covers(double outerStart, double outerEnd, double start, double end)
    {
        return outerStart <= start + 0.5 && outerEnd >= end - 0.5;
    }

    /// The events of `track` that start inside the span: nameplates an earlier
    /// run put there, which the new one replaces.
    static List<TrackEvent> StartingInside(VideoTrack track, Timecode start, Timecode length)
    {
        List<TrackEvent> found = new List<TrackEvent>();
        foreach (TrackEvent ev in track.Events)
        {
            if (StartsInside(ev.Start.ToMilliseconds(), start.ToMilliseconds(), length.ToMilliseconds())) found.Add(ev);
        }
        return found;
    }

    /// True when an old nameplate starting inside a run's span is the run's own
    /// to replace: it ends within the span (give or take `tolerance`, the
    /// join gap), so it covers no clip past the run, as a joined nameplate
    /// over a partly selected run or the next clip's crossfaded one would;
    /// and it isn't one this pass just added or another clip's exact-fit one
    /// (`otherClips`), nor another listed player's nameplate (`otherPlayer`).
    internal static bool Replaces(double oldStart, double oldEnd, double runStart, double runEnd, double tolerance, bool otherClips, bool otherPlayer)
    {
        return !otherClips && !otherPlayer && StartsInside(oldStart, runStart, runEnd - runStart) && oldEnd <= runEnd + tolerance;
    }

    /// True when `ev` lines up with the exact start and end of a clip outside
    /// `run` that takes a nameplate (on any track, selected or not): that
    /// clip's own nameplate. HUD passes and clips in no list take none, so a
    /// HUD pass laid over a clip doesn't shield the clip's old nameplate.
    static bool FitsAnotherClip(TrackEvent ev, Run run, List<VideoEvent> everyClip, Manifests manifests)
    {
        double start = ev.Start.ToMilliseconds();
        double end = ev.End.ToMilliseconds();
        foreach (VideoEvent clip in everyClip)
        {
            if (run.Events.Contains(clip)) continue;
            ClipEntry entry = Find(manifests, MediaPath(clip));
            if (entry == null || entry.Hud || string.IsNullOrEmpty(entry.Nameplate)) continue;
            if (Math.Abs(clip.Start.ToMilliseconds() - start) <= 0.5 && Math.Abs(clip.End.ToMilliseconds() - end) <= 0.5) return true;
        }
        return false;
    }

    /// True when `at` falls in [from, from + length), give or take half a
    /// millisecond: an event starting right where the span ends is the next
    /// clip's, not this one's.
    internal static bool StartsInside(double at, double from, double length)
    {
        return at >= from - 0.5 && at < from + length - 0.5;
    }

    /// One nameplate's worth of events: one clip, several pieces of it, or
    /// back-to-back clips of one player.
    class Run
    {
        public List<VideoEvent> Events = new List<VideoEvent>();
        public Timecode Start;
        public Timecode Length;
        // How many events joined the one before them as another clip of the
        // same player (a different media file), not as a piece of the same clip.
        public int SamePlayerJoins;
    }

    /// Joins the pieces of a split clip and back-to-back clips of one player
    /// (see GroupPieces) among `clips`, and
    /// keeps the runs whose events are in `placed`. Events of other media
    /// (a HUD pass, a clip not in any list) are in the sequence and so break
    /// a run; they just get no nameplate.
    static List<Run> RunsToDo(List<VideoEvent> clips, List<VideoEvent> placed, Dictionary<VideoEvent, ClipEntry> matched)
    {
        List<Piece> pieces = new List<Piece>();
        foreach (VideoEvent clip in clips)
        {
            Piece piece = new Piece();
            piece.Track = clip.Track.Index;
            piece.Key = PathKey(MediaPath(clip));
            // Only a clip that gets a nameplate has a player's picture to share.
            piece.Plate = placed.Contains(clip) ? PathKey(matched[clip].Nameplate) : null;
            piece.Start = clip.Start.ToMilliseconds();
            piece.End = clip.End.ToMilliseconds();
            pieces.Add(piece);
        }
        double frame = 1000.0 / Math.Max(1.0, clips[0].Project.Video.FrameRate);
        List<Run> runs = new List<Run>();
        foreach (List<int> group in GroupPieces(pieces, JOIN_FRAMES * frame, JOIN_SAME_PLAYER))
        {
            if (!placed.Contains(clips[group[0]])) continue;
            Run run = new Run();
            run.SamePlayerJoins = SamePlayerJoins(pieces, group);
            Timecode end = clips[group[0]].End;
            foreach (int i in group)
            {
                run.Events.Add(clips[i]);
                if (clips[i].End > end) end = clips[i].End;
            }
            run.Start = run.Events[0].Start;
            run.Length = end - run.Start;
            runs.Add(run);
        }
        return runs;
    }

    /// An event reduced to what the joining rule looks at.
    internal class Piece
    {
        public int Track;
        public string Key;
        // The nameplate picture, or null when the event gets none (it never
        // joins another event by player).
        public string Plate;
        public double Start;
        public double End;
    }

    /// How many pieces of `group` (indexes into `pieces`, in group order) joined
    /// the one before them by being the same player's clip, not the same media.
    internal static int SamePlayerJoins(List<Piece> pieces, List<int> group)
    {
        int n = 0;
        for (int k = 1; k < group.Count; k++)
        {
            if (pieces[group[k]].Key != pieces[group[k - 1]].Key) n++;
        }
        return n;
    }

    /// Groups of indexes into `pieces`, each group one nameplate's worth of
    /// back-to-back events: pieces of one clip, or clips of one player. Per track, in start order, a piece joins the group before it
    /// when it is the same media (`Key`: speed and length don't matter) and
    /// starts no later than `toleranceMs` after the group's end (an overlap,
    /// like a crossfade, joins too). Anything between them on the track, or a
    /// real gap, starts a new group. With `joinSamePlayer`, a piece also joins
    /// when it has the same non-null `Plate` as the one before it, whatever its
    /// media: back-to-back clips of one player share a nameplate.
    internal static List<List<int>> GroupPieces(List<Piece> pieces, double toleranceMs, bool joinSamePlayer)
    {
        List<int> order = new List<int>();
        for (int i = 0; i < pieces.Count; i++) order.Add(i);
        order.Sort(delegate(int a, int b)
        {
            int c = pieces[a].Track.CompareTo(pieces[b].Track);
            if (c == 0) c = pieces[a].Start.CompareTo(pieces[b].Start);
            return c == 0 ? a.CompareTo(b) : c;
        });
        List<List<int>> groups = new List<List<int>>();
        List<int> current = null;
        double currentEnd = 0;
        foreach (int i in order)
        {
            Piece p = pieces[i];
            Piece last = current == null ? null : pieces[current[current.Count - 1]];
            bool joins = last != null && last.Track == p.Track
                && (last.Key == p.Key || (joinSamePlayer && p.Plate != null && last.Plate == p.Plate))
                && p.Start <= currentEnd + toleranceMs;
            if (!joins)
            {
                current = new List<int>();
                groups.Add(current);
                currentEnd = p.End;
            }
            else currentEnd = Math.Max(currentEnd, p.End);
            current.Add(i);
        }
        return groups;
    }

    /// The selected video clips, or every video clip when none is selected.
    /// The nameplate track's own stills are never clips. `selectedOnly` says
    /// which of the two it returned.
    static List<VideoEvent> ClipsToDo(Project project, out bool selectedOnly)
    {
        List<VideoEvent> all = AllClips(project);
        List<VideoEvent> selected = all.FindAll(delegate(VideoEvent video) { return video.Selected; });
        selectedOnly = selected.Count > 0;
        return selectedOnly ? selected : all;
    }

    /// Every video event that plays a file, on every track but the Nameplates one.
    static List<VideoEvent> AllClips(Project project)
    {
        List<VideoEvent> all = new List<VideoEvent>();
        foreach (Track track in project.Tracks)
        {
            if (!track.IsVideo() || track.Name == TRACK_NAME) continue;
            foreach (TrackEvent ev in track.Events)
            {
                VideoEvent video = ev as VideoEvent;
                if (video != null && MediaPath(video) != null) all.Add(video);
            }
        }
        return all;
    }

    /// The file an event plays, or null for generated media and empty events.
    static string MediaPath(VideoEvent ev)
    {
        Take take = ev.ActiveTake;
        if (take == null || take.Media == null || take.Media.IsGenerated()) return null;
        string path = take.Media.FilePath;
        return string.IsNullOrEmpty(path) ? null : path;
    }

    /// The clip lists in each clip's folder and the folder above it.
    static List<string> ManifestsNear(List<VideoEvent> clips)
    {
        List<string> folders = new List<string>();
        foreach (VideoEvent clip in clips)
        {
            string folder = SafeFolder(MediaPath(clip));
            for (int up = 0; up < 2 && !string.IsNullOrEmpty(folder); up++)
            {
                if (!folders.Contains(folder)) folders.Add(folder);
                folder = SafeFolder(folder);
            }
        }
        List<string> files = new List<string>();
        foreach (string folder in folders)
        {
            try
            {
                foreach (string file in Directory.GetFiles(folder, "*" + MANIFEST_SUFFIX)) files.Add(file);
            }
            catch (Exception)
            {
                // A folder that can't be listed (gone, no access) has no list to offer.
            }
        }
        return files;
    }

    static string SafeFolder(string path)
    {
        try { return string.IsNullOrEmpty(path) ? null : Path.GetDirectoryName(path); }
        catch (Exception) { return null; }
    }

    /// Asks for the clip lists, starting in the first clip's folder. Null on Cancel.
    static string[] AskForManifests(List<VideoEvent> clips)
    {
        using (OpenFileDialog dialog = new OpenFileDialog())
        {
            dialog.Title = "Pick DoD Studio's clip list (saved beside the EDL)";
            dialog.Filter = "DoD Studio clip list (*" + MANIFEST_SUFFIX + ")|*" + MANIFEST_SUFFIX + "|All files (*.*)|*.*";
            dialog.Multiselect = true;
            string folder = SafeFolder(MediaPath(clips[0]));
            if (!string.IsNullOrEmpty(folder) && Directory.Exists(folder)) dialog.InitialDirectory = folder;
            return dialog.ShowDialog() == DialogResult.OK ? dialog.FileNames : null;
        }
    }

    /// Reads one clip list into `into`; a file that isn't one is noted, not fatal.
    internal static void ReadManifest(string file, Manifests into)
    {
        if (into.Read.Contains(file) || into.Unreadable.Contains(file)) return;
        try
        {
            Dictionary<string, object> root = Json.Parse(File.ReadAllText(file, Encoding.UTF8)) as Dictionary<string, object>;
            if (root == null || Str(root, "format") != MANIFEST_FORMAT) throw new FormatException("not a DoD Studio clip list");
            List<object> list = Get(root, "clips") as List<object>;
            if (list == null) throw new FormatException("no clips");
            foreach (object item in list)
            {
                Dictionary<string, object> clip = item as Dictionary<string, object>;
                if (clip == null || string.IsNullOrEmpty(Str(clip, "path"))) continue;
                Dictionary<string, object> player = Get(clip, "player") as Dictionary<string, object>;
                ClipEntry entry = new ClipEntry();
                entry.Path = Str(clip, "path");
                entry.Player = player != null ? Str(player, "name") : null;
                entry.SteamId = player != null ? Str(player, "steam_id") : null;
                entry.Nameplate = Str(clip, "nameplate");
                entry.Hud = Get(clip, "hud") is bool && (bool)Get(clip, "hud");
                // A later list wins: it is the newer export of the same clip.
                into.ByPath[PathKey(entry.Path)] = entry;
                into.Folders[FolderKey(entry.Path)] = true;
                string name = NameKey(entry.Path);
                if (!into.ByName.ContainsKey(name)) into.ByName[name] = new List<ClipEntry>();
                into.ByName[name].Add(entry);
            }
            into.Read.Add(file);
        }
        catch (Exception e)
        {
            into.Unreadable.Add(Path.GetFileName(file) + " (" + e.Message + ")");
        }
    }

    /// The entry for a clip's file: by its full path, else by its file name
    /// when exactly one listed clip has that name and no listed clip is in
    /// the clip's own folder. The name is for a folder moved since the list
    /// was saved; in a folder the lists know, a clip not listed by its path
    /// is not another folder's clip of that name (a clip renamed onto a
    /// name another folder also has would get that clip's nameplate, #1526).
    internal static ClipEntry Find(Manifests manifests, string mediaPath)
    {
        ClipEntry entry;
        if (manifests.ByPath.TryGetValue(PathKey(mediaPath), out entry)) return entry;
        if (manifests.Folders.ContainsKey(FolderKey(mediaPath))) return null;
        List<ClipEntry> sameName;
        if (manifests.ByName.TryGetValue(NameKey(mediaPath), out sameName))
        {
            Dictionary<string, ClipEntry> distinct = new Dictionary<string, ClipEntry>();
            foreach (ClipEntry e in sameName) distinct[PathKey(e.Path)] = e;
            if (distinct.Count == 1) foreach (ClipEntry e in distinct.Values) return e;
        }
        return null;
    }

    static int CountMatches(List<VideoEvent> clips, Manifests manifests)
    {
        int n = 0;
        foreach (VideoEvent clip in clips) if (Find(manifests, MediaPath(clip)) != null) n++;
        return n;
    }

    internal static string PathKey(string path)
    {
        string p = (path ?? "").Replace('/', Path.DirectorySeparatorChar);
        try { p = Path.GetFullPath(p); } catch (Exception) { /* keep it as written */ }
        return p.ToLowerInvariant();
    }

    static string FolderKey(string path)
    {
        string folder;
        try { folder = Path.GetDirectoryName(PathKey(path)); } catch (Exception) { folder = null; }
        return folder ?? "";
    }

    internal static string NameKey(string path)
    {
        string p = (path ?? "").Replace('/', Path.DirectorySeparatorChar);
        try { return Path.GetFileName(p).ToLowerInvariant(); } catch (Exception) { return p.ToLowerInvariant(); }
    }

    /// The index of the topmost video track other than the nameplate track:
    /// the new track goes there, which puts it above every clip and above any
    /// HUD pass laid over one, so a HUD pass never covers a nameplate.
    static int TopTrackIndex(Project project)
    {
        int top = int.MaxValue;
        foreach (Track track in project.Tracks)
        {
            if (track.IsVideo() && track.Name != TRACK_NAME) top = Math.Min(top, track.Index);
        }
        return top == int.MaxValue ? 0 : top;
    }

    /// The nameplate as a still on `track`, over the span given, in its corner,
    /// coming in and going out in its styles. Null when VEGAS can't open the
    /// picture.
    static VideoEvent AddNameplate(Project project, VideoTrack track, Timecode start, Timecode clipLength, ClipEntry entry)
    {
        Media media = project.MediaPool.Find(entry.Nameplate);
        if (media == null) media = Media.CreateInstance(project, entry.Nameplate);
        VideoStream picture = media == null ? null : media.GetVideoStreamByIndex(0);
        if (picture == null) return null;

        VideoEvent plate = track.AddVideoEvent(start, clipLength);
        plate.AddTake(picture);
        if (!string.IsNullOrEmpty(entry.Player)) plate.Name = entry.Player;
        double length = clipLength.ToMilliseconds() / 1000.0;
        PlateStyle? comesIn = StyleNamed(IN_STYLE), goesOut = StyleNamed(OUT_STYLE);
        double fadeIn = SecondsFor(PlateStyle.Fade, comesIn, IN_SECONDS, length);
        double fadeOut = SecondsFor(PlateStyle.Fade, goesOut, OUT_SECONDS, length);
        if (fadeIn > 0) plate.FadeIn.Length = Timecode.FromSeconds(fadeIn);
        if (fadeOut > 0) plate.FadeOut.Length = Timecode.FromSeconds(fadeOut);
        if (picture.Width <= 0 || picture.Height <= 0 || NAMEPLATE_HEIGHT <= 0) return plate;
        double frameWidth = project.Video.Width * project.Video.PixelAspectRatio;
        PanBox rest = RestingBox(frameWidth, project.Video.Height, picture.Width, picture.Height, CORNER);
        PanBox away = AwayBox(rest, project.Video.Width, picture.Width, CORNER);
        double slideIn = SecondsFor(PlateStyle.Slide, comesIn, IN_SECONDS, length);
        double slideOut = SecondsFor(PlateStyle.Slide, goesOut, OUT_SECONDS, length);
        SetPanCrop(project, plate, PanSteps(rest, away, length, slideIn, slideOut));
        return plate;
    }

    /// How a nameplate comes in or goes out; the settings spell these names.
    internal enum PlateStyle { Fade, Cut, Slide }

    /// The style a setting names, whatever its case, or null when it names none.
    internal static PlateStyle? StyleNamed(string name)
    {
        foreach (PlateStyle style in Enum.GetValues(typeof(PlateStyle)))
        {
            if (string.Equals(style.ToString(), name.Trim(), StringComparison.OrdinalIgnoreCase)) return style;
        }
        return null;
    }

    /// The corners CORNER can name.
    static readonly string[] CORNERS = { "BottomLeft", "BottomRight", "TopLeft", "TopRight" };

    /// What the box says when a setting that takes a name has a typo, or null
    /// when none has. Nameplates added another way than the one asked for would
    /// have to be undone first.
    internal static string SettingsProblem(string inStyle, string outStyle, string corner)
    {
        StringBuilder text = new StringBuilder();
        string[] styles = Enum.GetNames(typeof(PlateStyle));
        if (StyleNamed(inStyle) == null) text.AppendLine(NotOneOf("IN_STYLE", inStyle, styles));
        if (StyleNamed(outStyle) == null) text.AppendLine(NotOneOf("OUT_STYLE", outStyle, styles));
        if (!Array.Exists(CORNERS, delegate(string known) { return string.Equals(known, corner, StringComparison.OrdinalIgnoreCase); })) text.AppendLine(NotOneOf("CORNER", corner, CORNERS));
        if (text.Length == 0) return null;
        return text + "Change it at the top of the script and run it again. No nameplates were added.";
    }

    static string NotOneOf(string setting, string value, string[] names)
    {
        return setting + " is \"" + value + "\", and it has to be one of these: " + string.Join(", ", names) + ".";
    }

    /// How many seconds `wanted` takes at one end of a nameplate `length`
    /// seconds long: none when that end has another style.
    internal static double SecondsFor(PlateStyle wanted, PlateStyle? style, double seconds, double length)
    {
        return style == wanted && seconds > 0 ? Math.Min(seconds, length / 3.0) : 0;
    }

    /// The part of a picture that fills the frame, in the picture's own pixels.
    ///
    /// Pan/Crop works backwards: a box larger than the picture shrinks it, and
    /// moving the box moves the picture the other way.
    internal class PanBox
    {
        public double Left, Upper, Width, Height;
    }

    /// The box, and when in the event (seconds from its start) it is reached.
    internal class PanStep
    {
        public double Seconds;
        public PanBox Box;
    }

    static bool IsRight(string corner) { return corner.EndsWith("Right", StringComparison.OrdinalIgnoreCase); }

    /// The box that shows the picture NAMEPLATE_HEIGHT of the frame tall,
    /// MARGIN in from `corner`, with the rest of the frame clear. It keeps the
    /// frame's shape, so nothing is stretched.
    internal static PanBox RestingBox(double frameWidth, double frameHeight, int pictureWidth, int pictureHeight, string corner)
    {
        PanBox box = new PanBox();
        box.Height = pictureHeight / NAMEPLATE_HEIGHT;
        box.Width = box.Height * frameWidth / frameHeight;
        // Frame pixels per picture pixel, so the margin can be given in the
        // picture's pixels.
        double scale = frameHeight / box.Height;
        double margin = MARGIN * frameHeight / scale;
        bool top = corner.StartsWith("Top", StringComparison.OrdinalIgnoreCase);
        box.Left = IsRight(corner) ? pictureWidth - box.Width + margin : -margin;
        box.Upper = top ? -margin : pictureHeight - box.Height + margin;
        return box;
    }

    /// `rest` moved sideways until the picture is just out of the frame, past
    /// the side `corner` is on. One of the frame's `frameColumns` further, so
    /// that no blended edge of the picture shows.
    internal static PanBox AwayBox(PanBox rest, int frameColumns, int pictureWidth, string corner)
    {
        double column = rest.Width / frameColumns;
        PanBox box = new PanBox();
        box.Width = rest.Width;
        box.Height = rest.Height;
        box.Upper = rest.Upper;
        box.Left = IsRight(corner) ? -rest.Width - column : pictureWidth + column;
        return box;
    }

    /// The Pan/Crop steps of a nameplate `length` seconds long: `rest` all the
    /// way, but for a slide in from `away` or out to it that takes any time.
    /// The first step is always at 0.
    internal static List<PanStep> PanSteps(PanBox rest, PanBox away, double length, double slideIn, double slideOut)
    {
        List<PanStep> steps = new List<PanStep>();
        AddStep(steps, 0, slideIn > 0 ? away : rest);
        if (slideIn > 0) AddStep(steps, slideIn, rest);
        if (slideOut > 0)
        {
            AddStep(steps, length - slideOut, rest);
            AddStep(steps, length, away);
        }
        return steps;
    }

    static void AddStep(List<PanStep> steps, double seconds, PanBox box)
    {
        PanStep step = new PanStep();
        step.Seconds = seconds;
        step.Box = box;
        steps.Add(step);
    }

    /// Gives a new event's Pan/Crop these steps, one keyframe each. The event
    /// already has the keyframe at 0.
    static void SetPanCrop(Project project, VideoEvent plate, List<PanStep> steps)
    {
        VideoMotionKeyframes keyframes = plate.VideoMotion.Keyframes;
        foreach (PanStep step in steps)
        {
            VideoMotionKeyframe keyframe = keyframes[0];
            if (step.Seconds > 0)
            {
                keyframe = new VideoMotionKeyframe(project, Timecode.FromSeconds(step.Seconds));
                keyframes.Add(keyframe);
            }
            PanBox box = step.Box;
            float left = (float)box.Left, upper = (float)box.Upper;
            float right = (float)(box.Left + box.Width), lower = (float)(box.Upper + box.Height);
            keyframe.Bounds = new VideoMotionBounds(
                new VideoMotionVertex(left, upper),
                new VideoMotionVertex(right, upper),
                new VideoMotionVertex(right, lower),
                new VideoMotionVertex(left, lower));
            if (steps.Count == 1) continue;
            // The box's middle goes with it, and each step eases into the next
            // in a straight line, so the nameplate rests still between slides.
            keyframe.Center = new VideoMotionVertex((left + right) / 2, (upper + lower) / 2);
            keyframe.Smoothness = 0;
            keyframe.Type = VideoKeyframeType.Smooth;
        }
    }

    static string Summary(int added, int unopened, int alreadyThere, int pieces, int runCount, int samePlayerJoins, int oldNameplates, int keptOverlapping, int keptBefore, int keptOtherPlayers, int notListed, int hudPasses, int noNameplate, List<string> missingFiles, Manifests manifests, bool selectedOnly, int clipCount)
    {
        StringBuilder text = new StringBuilder();
        if (added > 0) text.AppendLine("Added " + Count(added, "nameplate") + " on the \"" + TRACK_NAME + "\" track. Ctrl+Z takes them all away again.");
        else text.AppendLine("No nameplates were added.");
        int splitPieces = pieces - runCount - samePlayerJoins;
        if (pieces > runCount) text.AppendLine(Count(runCount, "nameplate") + " for " + Count(pieces, "event") + ".");
        if (splitPieces > 0) text.AppendLine(Count(splitPieces, "split piece") + " joined into the clip before " + (splitPieces == 1 ? "it" : "them") + ".");
        if (samePlayerJoins > 0) text.AppendLine(Count(samePlayerJoins, "clip") + " of the same player joined into the clip before " + (samePlayerJoins == 1 ? "it" : "them") + ".");
        if (oldNameplates > 0) text.AppendLine(Count(oldNameplates, "nameplate") + " from an earlier run under the new ones " + (oldNameplates == 1 ? "was" : "were") + " replaced (Ctrl+Z brings " + (oldNameplates == 1 ? "it" : "them") + " back).");
        text.Append(KeptLines(keptOverlapping, keptBefore, keptOtherPlayers));
        if (alreadyThere > 0) text.AppendLine(Count(alreadyThere, "clip") + " already had a nameplate over its exact start and length, so " + (alreadyThere == 1 ? "it was" : "they were") + " left alone.");
        text.AppendLine();
        if (selectedOnly) text.AppendLine("Worked on the " + Count(clipCount, "selected clip") + " only. With nothing selected (Edit > Select None) it does every clip.");
        else text.AppendLine("Nothing was selected, so it worked on every clip (" + clipCount + ").");
        if (manifests.Read.Count == 0) text.AppendLine("No DoD Studio clip list was found. Save one with Render > Export VEGAS EDL... in DoD Studio.");
        else text.AppendLine("Read " + Count(manifests.Read.Count, "clip list") + ": " + Names(manifests.Read) + ".");
        if (notListed > 0) text.AppendLine(Count(notListed, "clip") + " on the timeline " + (notListed == 1 ? "isn't" : "aren't") + " in any clip list.");
        if (hudPasses > 0) text.AppendLine(Count(hudPasses, "HUD pass") + " on the timeline " + (hudPasses == 1 ? "was" : "were") + " left alone: the clip under " + (hudPasses == 1 ? "it carries" : "them carries") + " the nameplate.");
        if (noNameplate > 0) text.AppendLine(Count(noNameplate, "clip") + " had no nameplate: the player has none on DoD Studio's Players tab, or the clip isn't one player's.");
        if (missingFiles.Count > 0) text.AppendLine("These nameplate files aren't there any more: " + string.Join(", ", missingFiles.ToArray()));
        if (unopened > 0) text.AppendLine(Count(unopened, "nameplate") + " couldn't be opened as a picture by VEGAS.");
        if (manifests.Unreadable.Count > 0) text.AppendLine("Couldn't read: " + string.Join(", ", manifests.Unreadable.ToArray()));
        return text.ToString().TrimEnd();
    }

    internal static string Count(int n, string what) { return n + " " + what + (n == 1 ? "" : "s"); }

    static string Names(List<string> files)
    {
        List<string> names = new List<string>();
        foreach (string f in files) names.Add(Path.GetFileName(f));
        return string.Join(", ", names.ToArray());
    }

    static void Say(string text)
    {
        MessageBox.Show(text, TITLE, MessageBoxButtons.OK, MessageBoxIcon.Information);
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
}
