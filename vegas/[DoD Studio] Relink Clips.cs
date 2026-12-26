/**
 * [DoD Studio] Relink Clips (#1514), a VEGAS Pro 21 script.
 *
 * Points the clips of a VEGAS project you are already editing at their new
 * files after they were renamed or moved, and keeps the edit:
 * every event stays where it is, with its trims, speed, fades, effects and
 * Pan/Crop, and the nameplates on top stay too.
 *
 * It does what Project Media > right-click > Replace does by hand, for every
 * clip at once: each media file in the project that is on DoD Studio's relink
 * list is swapped for its new file (Media.ReplaceWith), and every event using
 * it follows. Timeline events themselves are never touched.
 *
 * Where each file went comes from the relink list DoD Studio saves (Render tab
 * > Export VEGAS Relink List..., or From a Project Backup...): a file ending in
 * .relink.json. The script looks for them beside the project and beside the
 * clips' old files; it asks which when it finds several (only one is read),
 * and asks for one when it finds none. A clip whose file name more than one
 * video had across the renames, whose new file is another video, or whose
 * swap would merge it with another clip, is left as it is and named in the
 * end box; every name is also written to <project>.relink-report.txt beside
 * the project. How to use it: docs/vegas_relink.md.
 *
 * It also updates the paths in DoD Studio's clip lists (.dodstudio.json, for
 * the nameplate script) it finds beside the relink list, the project and the
 * new files, keeping a copy of each as it was (.before-relink).
 *
 * It never saves the project: check the clips, then File > Save As a new .veg.
 * Every swap is one undo step (Edit > Undo "DoD Studio relink clips", or
 * Ctrl+Z); the clip lists' copies put those back.
 */

using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Windows.Forms;
using ScriptPortal.Vegas;

public class EntryPoint
{
    // Which build of this script ran, shown in the end box: VEGAS runs the
    // copy Add Scripts to VEGAS put in Documents\Vegas Script Menu, which a
    // Studio update doesn't replace by itself (#1928).
    const string SCRIPT_REVISION = "2026-12-24 (#2067)";

    // Two lengths further apart than this, in seconds (about 3 frames at 60
    // fps), are named in the end box: a new file that starts or ends
    // somewhere else no longer fits the edit's trims.
    const double LENGTH_TOLERANCE_SECONDS = 0.05;

    // How many file names a line of the end box lists before "and N more";
    // the report file beside the project names every one. At 12, 30 unsure
    // clips with long paths and 30 missing made a 426x1310 box on a
    // 1440-high screen (VEGAS 21, review of #1926).
    const int NAMES_SHOWN = 5;

    const string MAP_SUFFIX = ".relink.json";
    const string MAP_FORMAT = "dodstudio-relink-map";
    const string MANIFEST_SUFFIX = ".dodstudio.json";
    const string MANIFEST_FORMAT = "dodstudio-clip-manifest";
    // Where a clip list keeps the path of a clip at a name more than one
    // video had: the nameplate script reads only `path`, so that clip gets
    // no nameplate rather than another player's (#1526).
    // A clip's nameplate set aside by this script: the clip keeps its
    // `path`, so the nameplate script still finds it by path and, with no
    // `nameplate`, adds none, and its file name stays taken for the
    // nameplate script's by-name fallback (#1526).
    const string MANIFEST_NAMEPLATE = "nameplate";
    // DoD Studio only knows the names Find Moved Videos saw (#1526).
    internal const string NAMES_NOT_SEEN = "Renamed more than once between two Find Moved Videos runs while the VEGAS project was saved in between? Check each clip by eye: DoD Studio only knows the names it saw.";
    const string MANIFEST_UNSURE_NAMEPLATE = "nameplate_unsure";
    const string BACKUP_SUFFIX = ".before-relink";
    const string REPORT_SUFFIX = ".relink-report.txt";
    const string UNDO_NAME = "DoD Studio relink clips";
    const string TITLE = "[DoD Studio] Relink Clips";

    /// One line of the relink list.
    internal class Move
    {
        public string From;
        public string To;
        public string Why;
        // The size Studio recorded for the video at `To`; null when the list
        // doesn't say (lists from before #1526).
        public long? Size;
    }

    /// What to do with one media file of the project.
    /// Unsure: its path was more than one video's across the renames (or two
    /// lists disagree on it), so no swap can be right for every project.
    /// Held: its new file is where another media entry of the project is
    /// that isn't settled, and swapping would merge the two clips into one
    /// entry. WrongFile: the file at the new place (or at its own place,
    /// for one already there) isn't the size the list recorded, so it is
    /// another video (#1526). Each is left as it is and named in the end box.
    internal enum Outcome { Swap, AlreadyRight, TargetMissing, NotListed, Unsure, Held, WrongFile }

    internal class Plan
    {
        public string Path;
        public Outcome Outcome;
        // The move it follows (Swap, TargetMissing, WrongFile), its `To` the
        // file at the end of any chain of moves.
        public Move Move;
        public string To;
        // Unsure: where each video that had the path is now.
        public List<string> CouldBe;
    }

    /// One relink list file: its moves and its reused paths.
    internal class ListFile
    {
        public List<Move> Moves = new List<Move>();
        // Each reused path by its key: where each video that had it is now.
        public Dictionary<string, List<string>> Reused = new Dictionary<string, List<string>>();
        // False for a list from before #1526, which can't show every reused
        // name.
        public bool HasReused;
    }

    /// The relink lists read: each move by its `from`, every `to` with the
    /// size recorded for it, and the paths no move may start from.
    internal class RelinkList
    {
        public Dictionary<string, Move> ByFrom = new Dictionary<string, Move>();
        // Each `to` by its key, with the size the list recorded (null when
        // it doesn't say or two lists disagree).
        public Dictionary<string, long?> Targets = new Dictionary<string, long?>();
        // New files two moves gave different sizes: their size stays unknown.
        public Dictionary<string, bool> SizeConflicts = new Dictionary<string, bool>();
        public Dictionary<string, List<string>> Reused = new Dictionary<string, List<string>>();
        public List<string> Read = new List<string>();
        // "name (reason)" for the box, and the paths themselves.
        public List<string> Unreadable = new List<string>();
        public List<string> UnreadableFiles = new List<string>();
        // Lists read that were made before #1526.
        public List<string> Older = new List<string>();
        // Lists found but not read, because another one was picked.
        public List<string> Skipped = new List<string>();
    }

    /// Which found lists to read: `Read`, and `Skipped` the ones found but
    /// not read.
    internal class ListChoice
    {
        public List<string> Read = new List<string>();
        public List<string> Skipped = new List<string>();
    }

    /// The questions the script asks and the box it ends with, as delegates:
    /// FromVegas wires the real boxes, and vegas/tests/vegas_harness.py
    /// builds a copy of the script that answers them in code, for test runs
    /// inside VEGAS.
    internal class Prompts
    {
        // Several lists found: Yes = the newest, No = pick, Cancel = stop.
        // The predicate says which of them are in the older format.
        public WhichListAsk WhichList;
        // A list read is in the older format: Yes = use it anyway, anything
        // else = stop before any change.
        public Converter<List<string>, DialogResult> OlderList;
        // The file picker, with why it opened; null on Cancel.
        public Converter<string, string[]> PickLists;
        // The end box (and the "no media" box).
        public Action<string> Show;
    }

    internal delegate DialogResult WhichListAsk(List<string> found, Predicate<string> older);

    public void FromVegas(Vegas vegas)
    {
        Prompts prompts = new Prompts();
        prompts.WhichList = AskWhichList;
        prompts.OlderList = AskOlderList;
        string projectFolder = SafeFolder(vegas.Project.FilePath);
        prompts.PickLists = delegate(string why) { return AskForLists(projectFolder, why); };
        prompts.Show = delegate(string text) { Say(text, vegas); };
        Run(vegas, prompts);
    }

    internal static void Run(Vegas vegas, Prompts prompts)
    {
        Project project = vegas.Project;
        int subclips;
        int unusedEntries;
        List<Media> media = ProjectMedia(project, out subclips, out unusedEntries);
        if (media.Count == 0)
        {
            prompts.Show("This project has no media files in use.");
            return;
        }
        List<string> mediaPaths = new List<string>();
        foreach (Media m in media) mediaPaths.Add(m.FilePath);

        RelinkList list = ChooseAndReadLists(ListsNear(project, media), mediaPaths, prompts);
        if (list == null) return;
        if (list.Older.Count > 0 && prompts.OlderList(list.Older) != DialogResult.Yes)
        {
            prompts.Show(OlderListStopText(list.Older));
            return;
        }

        Predicate<string> exists = delegate(string path) { return File.Exists(path); };
        Converter<string, long?> sizeOf = SafeSize;
        List<Plan> plans = PlansFor(mediaPaths, list, exists, sizeOf);
        Summed sum = new Summed();
        sum.Subclips = subclips;
        sum.UnusedEntries = unusedEntries;

        using (UndoBlock undo = new UndoBlock(project, UNDO_NAME))
        {
            for (int i = 0; i < media.Count; i++)
            {
                Media old = media[i];
                Plan plan = plans[i];
                try
                {
                    if (plan.Outcome != Outcome.Swap)
                    {
                        Note(plan, sum, exists);
                        continue;
                    }
                    Media fresh = project.MediaPool.Find(plan.To);
                    if (fresh == null) fresh = Media.CreateInstance(project, plan.To);
                    if (fresh == null) throw new InvalidOperationException("VEGAS couldn't open it");
                    double before = SecondsOf(old);
                    old.ReplaceWith(fresh);
                    sum.Swapped++;
                    if (StaysUnused(old)) sum.LeftUnused++;
                    double after = SecondsOf(fresh);
                    if (LengthDiffers(before, after))
                    {
                        sum.OtherLength.Add(Path.GetFileName(plan.To) + LengthNote(before, after));
                    }
                }
                catch (Exception e)
                {
                    sum.Failed.Add(Path.GetFileName(old.FilePath) + " (" + e.Message + ")");
                }
            }
        }

        if (list.ByFrom.Count > 0 || list.Reused.Count > 0) UpdateClipLists(FilesIn(ClipListFolders(project.FilePath, list, mediaPaths), "*" + MANIFEST_SUFFIX), list, exists, sizeOf, sum);

        string box = Summary(sum, list, NAMES_SHOWN);
        string report = ReportPath(project.FilePath, list.Read);
        if (report != null) box += "\n\n" + WriteReport(report, Summary(sum, list, int.MaxValue));
        prompts.Show(box);
    }

    /// Finds which lists to read, asks when there are several, reads them,
    /// and opens the picker when none could be read or none names the
    /// project's media. Null: stop.
    static RelinkList ChooseAndReadLists(List<string> found, List<string> mediaPaths, Prompts prompts)
    {
        DialogResult answer = DialogResult.Yes;
        // Never several found lists at once: an old one would mix in moves
        // from before a later rename (#1526).
        if (found.Count > 1) answer = prompts.WhichList(found, IsOlderFormat);
        ListChoice choice = ChooseLists(found, SafeWriteTime, answer);
        if (choice == null) return null;
        RelinkList list = new RelinkList();
        list.Skipped.AddRange(choice.Skipped);
        foreach (string file in choice.Read) ReadList(file, list);
        if (list.Read.Count > 0 && CountListed(mediaPaths, list) > 0) return list;
        string[] picked = prompts.PickLists(PickReason(found.Count, list));
        if (picked == null) return null;
        RelinkList fresh = ListsAfterPick(found, list, picked);
        foreach (string file in picked) ReadList(file, fresh);
        return fresh;
    }

    /// Why the picker opens, for its title.
    internal static string PickReason(int foundCount, RelinkList list)
    {
        if (foundCount == 0) return "No relink list beside the project or the clips: pick DoD Studio's relink list (Render > Export VEGAS Relink List...)";
        if (list.Unreadable.Count > 0 && list.Read.Count == 0) return "The relink list found couldn't be read: pick another";
        if (list.Read.Count == 0) return "Pick the relink list to use";
        return "The relink list found names none of this project's clips: pick the right one";
    }

    /// A fresh list for the `picked` files, read into it next: none of the
    /// found lists' moves are kept. Every found list not picked is named as
    /// found but not read, except one that couldn't be read, which keeps
    /// its reason.
    internal static RelinkList ListsAfterPick(List<string> found, RelinkList before, string[] picked)
    {
        RelinkList fresh = new RelinkList();
        fresh.Unreadable.AddRange(before.Unreadable);
        fresh.UnreadableFiles.AddRange(before.UnreadableFiles);
        foreach (string file in found)
        {
            bool skip = !before.UnreadableFiles.Contains(file);
            foreach (string p in picked) if (PathKey(p) == PathKey(file)) skip = false;
            if (skip) fresh.Skipped.Add(file);
        }
        return fresh;
    }

    /// Writes the full report and returns the line the box ends with.
    internal static string WriteReport(string path, string text)
    {
        try
        {
            File.WriteAllText(path, text + "\r\n", new UTF8Encoding(false));
            return "Every name is in " + path + ".";
        }
        catch (Exception e)
        {
            return "Couldn't write the full report to " + path + " (" + e.Message + ").";
        }
    }

    /// The box when the user stops at the older-list question.
    internal static string OlderListStopText(List<string> older)
    {
        return "Nothing was changed. " + FilesWithDates(older) + (older.Count == 1 ? " was" : " were") + " made by an older DoD Studio, which can't mark file names two clips had, so it may put a clip on another clip's video. Export the list again in DoD Studio (Render > Export VEGAS Relink List...) and run this script again.\nScript " + SCRIPT_REVISION + ".";
    }

    /// Adds a plan that isn't a swap to the end box's counts and names.
    internal static void Note(Plan plan, Summed sum, Predicate<string> exists)
    {
        string name = Path.GetFileName(plan.Path);
        switch (plan.Outcome)
        {
            case Outcome.NotListed:
                sum.NotListed++;
                if (!exists(plan.Path)) sum.OfflineNotListed.Add(name);
                break;
            case Outcome.AlreadyRight: sum.AlreadyRight++; break;
            case Outcome.Unsure: sum.Unsure.Add(name + " (" + OrNames(plan.CouldBe, exists) + ")"); break;
            case Outcome.Held: sum.Held.Add(name + " (belongs at " + plan.To + ")"); break;
            case Outcome.WrongFile: sum.WrongFile.Add(name + " (" + plan.To + ")"); break;
            case Outcome.TargetMissing: sum.Missing.Add(Path.GetFileName(plan.To)); break;
        }
    }

    /// Where the full report goes: beside the project as
    /// <project>.relink-report.txt, or beside the first list read when the
    /// project was never saved. Null when there is neither.
    internal static string ReportPath(string projectPath, List<string> listsRead)
    {
        try
        {
            if (!string.IsNullOrEmpty(projectPath)) return Path.Combine(Path.GetDirectoryName(projectPath), Path.GetFileNameWithoutExtension(projectPath) + REPORT_SUFFIX);
            if (listsRead.Count > 0) return Path.Combine(Path.GetDirectoryName(listsRead[0]), "project" + REPORT_SUFFIX);
        }
        catch (Exception)
        {
            // A path that can't be built gets no report; the box still shows.
        }
        return null;
    }

    /// The project's media files in use: every pool entry that is a file,
    /// not a generated media (titles, solid colours), a subclip (counted in
    /// `subclips`: it follows its parent file's swap, seen in VEGAS 21 in
    /// the review of #1926), or an entry no event uses (counted in
    /// `unused`: with nothing to show it has no wrong video to fix and
    /// nothing to merge with, so it never holds another swap). Collected
    /// first, so swapping never changes the pool while it is being walked.
    static List<Media> ProjectMedia(Project project, out int subclips, out int unused)
    {
        List<Media> all = new List<Media>();
        subclips = 0;
        unused = 0;
        foreach (object item in project.MediaPool)
        {
            Media m = item as Media;
            if (m == null && item is DictionaryEntry) m = ((DictionaryEntry)item).Value as Media;
            if (m == null || m.IsGenerated() || string.IsNullOrEmpty(m.FilePath)) continue;
            if (IsSubclip(m)) { subclips++; continue; }
            if (StaysUnused(m)) { unused++; continue; }
            if (!all.Contains(m)) all.Add(m);
        }
        return all;
    }

    static bool IsSubclip(Media m)
    {
        try { return m.IsSubclip(); } catch (Exception) { return false; }
    }

    /// The plans for every media file in use, by `paths` (one per entry, in
    /// order). A swap onto the path of another entry that isn't settled
    /// (unsure, held, swapped away itself, a wrong file) is held: VEGAS's
    /// pool would hand back that entry and ReplaceWith would merge the two
    /// clips into one, which no Replace by hand can split (#1526).
    internal static List<Plan> PlansFor(List<string> paths, RelinkList list, Predicate<string> exists, Converter<string, long?> sizeOf)
    {
        List<Plan> plans = new List<Plan>();
        foreach (string path in paths) plans.Add(PlanFor(path, list, exists, sizeOf));
        HoldMerges(plans);
        return plans;
    }

    /// Holds every swap whose new file is the path of another plan that
    /// isn't AlreadyRight. One pass is enough: a swap's own path already
    /// counts as unsettled, so holding it changes nothing for the others.
    static void HoldMerges(List<Plan> plans)
    {
        Dictionary<string, bool> unsettled = new Dictionary<string, bool>();
        foreach (Plan p in plans) if (p.Outcome != Outcome.AlreadyRight) unsettled[PathKey(p.Path)] = true;
        foreach (Plan p in plans)
        {
            if (p.Outcome == Outcome.Swap && unsettled.ContainsKey(PathKey(p.To))) p.Outcome = Outcome.Held;
        }
    }

    /// What to do with the media at `mediaPath`, with no sizes known.
    internal static Plan PlanFor(string mediaPath, RelinkList list, Predicate<string> exists)
    {
        return PlanFor(mediaPath, list, exists, delegate(string p) { return (long?)null; });
    }

    /// True when both sizes are known and differ.
    static bool OtherSize(long? recorded, long? onDisk)
    {
        return recorded.HasValue && onDisk.HasValue && recorded.Value != onDisk.Value;
    }

    /// What to do with the media at `mediaPath`: swap it (the list maps it
    /// and its new file is there, the size the list recorded when it says),
    /// leave it (it already is a listed new file of that size), say its new
    /// file is missing or another video, leave it because the list doesn't
    /// name it, or leave it and name it because its path was more than one
    /// video's (#1526). `sizeOf` is a file's size, null when unknown.
    internal static Plan PlanFor(string mediaPath, RelinkList list, Predicate<string> exists, Converter<string, long?> sizeOf)
    {
        Plan plan = new Plan();
        plan.Path = mediaPath;
        string key = PathKey(mediaPath);
        List<string> couldBe;
        if (list.Reused.TryGetValue(key, out couldBe))
        {
            plan.Outcome = Outcome.Unsure;
            plan.CouldBe = couldBe;
            return plan;
        }
        Move move;
        if (!list.ByFrom.TryGetValue(key, out move))
        {
            // A listed new file that isn't there is not "already right": a
            // stale list names the old places as new (#1526). Nor is one of
            // another size than the list recorded.
            long? recorded;
            if (!list.Targets.TryGetValue(key, out recorded)) plan.Outcome = Outcome.NotListed;
            else if (!exists(mediaPath)) { plan.Outcome = Outcome.TargetMissing; plan.To = mediaPath; }
            else if (OtherSize(recorded, sizeOf(mediaPath))) { plan.Outcome = Outcome.WrongFile; plan.To = mediaPath; }
            else plan.Outcome = Outcome.AlreadyRight;
            return plan;
        }
        if (list.Targets.ContainsKey(key) && exists(mediaPath))
        {
            // A path that is one list's old place and another's new file, and
            // is there: which video this clip is can't be told.
            plan.Outcome = Outcome.Unsure;
            plan.CouldBe = new List<string>(new string[] { mediaPath, move.To });
            return plan;
        }
        // A file moved again in a later list (B to C after A to B) ends at
        // C, but only through a B that is gone: a B that is there is a file
        // some clip has now, never a step on the way. Inside one list a `to`
        // is never a `from` (AddList), so a chain always crosses lists. A
        // loop stops before it would come back round.
        string to = move.To;
        Move last = move;
        Dictionary<string, bool> seen = new Dictionary<string, bool>();
        seen[key] = true;
        Move next;
        while (!exists(to) && list.ByFrom.TryGetValue(PathKey(to), out next) && !seen.ContainsKey(PathKey(next.To)))
        {
            seen[PathKey(to)] = true;
            to = next.To;
            last = next;
        }
        plan.Move = move;
        plan.To = to;
        if (!exists(to)) plan.Outcome = Outcome.TargetMissing;
        else if (PathKey(to) == key) plan.Outcome = Outcome.AlreadyRight;
        else if (OtherSize(last.Size, sizeOf(to))) plan.Outcome = Outcome.WrongFile;
        else plan.Outcome = Outcome.Swap;
        return plan;
    }

    /// Which of the `found` lists to read. One or none: that one. Several:
    /// `answer` to the question (Yes = only the newest by `writeTime`, No =
    /// none, the picker opens; Cancel = null, stop), the rest named as
    /// found but not read.
    internal static ListChoice ChooseLists(List<string> found, Converter<string, DateTime> writeTime, DialogResult answer)
    {
        ListChoice choice = new ListChoice();
        if (found.Count <= 1)
        {
            choice.Read.AddRange(found);
            return choice;
        }
        if (answer == DialogResult.Cancel || answer == DialogResult.None) return null;
        string newest = Newest(found, writeTime);
        foreach (string file in found)
        {
            if (answer == DialogResult.Yes && file == newest) choice.Read.Add(file);
            else choice.Skipped.Add(file);
        }
        return choice;
    }

    /// The newest of `files` by `writeTime`.
    internal static string Newest(List<string> files, Converter<string, DateTime> writeTime)
    {
        string newest = null;
        DateTime best = DateTime.MinValue;
        foreach (string file in files)
        {
            DateTime at = writeTime(file);
            if (newest == null || at > best) { newest = file; best = at; }
        }
        return newest;
    }

    static DateTime SafeWriteTime(string file)
    {
        try { return File.GetLastWriteTime(file); } catch (Exception) { return DateTime.MinValue; }
    }

    static long? SafeSize(string file)
    {
        try { return new FileInfo(file).Length; } catch (Exception) { return null; }
    }

    /// True when `file` reads as a relink list without the `reused` field.
    static bool IsOlderFormat(string file)
    {
        try { return !ParseList(File.ReadAllText(file, Encoding.UTF8)).HasReused; } catch (Exception) { return false; }
    }

    static string Dated(string file)
    {
        return file + " (" + SafeWriteTime(file).ToString("yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture) + ")";
    }

    /// The which-list question's text; `older` marks lists in the older
    /// format.
    internal static string WhichListText(List<string> found, Converter<string, DateTime> writeTime, Predicate<string> older)
    {
        string newest = Newest(found, writeTime);
        StringBuilder text = new StringBuilder();
        text.AppendLine("Found " + found.Count + " relink lists:");
        foreach (string file in found) text.AppendLine("  " + file + " (" + writeTime(file).ToString("yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture) + (older(file) ? ", older format" : "") + ")");
        text.AppendLine();
        text.AppendLine("An older list may be from before a later rename, so only one is read.");
        text.AppendLine("Yes: use the newest, " + Path.GetFileName(newest) + " in " + SafeFolder(newest) + ".");
        text.AppendLine("No: pick the list yourself.");
        text.Append("Cancel: stop, nothing changed.");
        return text.ToString();
    }

    static DialogResult AskWhichList(List<string> found, Predicate<string> older)
    {
        return MessageBox.Show(WhichListText(found, SafeWriteTime, older), TITLE, MessageBoxButtons.YesNoCancel, MessageBoxIcon.Question, MessageBoxDefaultButton.Button1);
    }

    /// The older-list question's text.
    internal static string OlderListText(List<string> older)
    {
        return FilesWithDates(older) + (older.Count == 1 ? " was" : " were") + " made by an older DoD Studio, which can't mark file names two clips had across your renames, so it may put a clip on another clip's video.\n\nRecommended: No, then export the list again in DoD Studio (Render > Export VEGAS Relink List...).\n\nYes: use it anyway. No: stop, nothing changed.";
    }

    static DialogResult AskOlderList(List<string> older)
    {
        return MessageBox.Show(OlderListText(older), TITLE, MessageBoxButtons.YesNo, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2);
    }

    /// True when both lengths are known and further apart than the tolerance.
    internal static bool LengthDiffers(double a, double b)
    {
        return !double.IsNaN(a) && !double.IsNaN(b) && a > 0 && b > 0 && Math.Abs(a - b) > LENGTH_TOLERANCE_SECONDS;
    }

    /// True when the entry is in Project Media with no clip using it. Read
    /// guarded: whether ReplaceWith keeps the old entry at all is VEGAS's
    /// business.
    static bool StaysUnused(Media m)
    {
        try { return m.UseCount == 0; } catch (Exception) { return false; }
    }

    static double SecondsOf(Media m)
    {
        try { return m.Length.ToMilliseconds() / 1000.0; } catch (Exception) { return double.NaN; }
    }

    static string LengthNote(double before, double after)
    {
        return " (" + before.ToString("0.00", CultureInfo.InvariantCulture) + " s, now " + after.ToString("0.00", CultureInfo.InvariantCulture) + " s)";
    }

    /// The relink lists beside the project and beside each media file's
    /// (old) folder and the one above it, all of them: the steps save the
    /// list beside the project, Studio's save dialog opens beside the clips,
    /// and either may be the older one (#1526).
    static List<string> ListsNear(Project project, List<Media> media)
    {
        List<string> folders = new List<string>();
        AddFolder(folders, SafeFolder(project.FilePath));
        foreach (Media m in media)
        {
            string folder = SafeFolder(m.FilePath);
            AddFolder(folders, folder);
            AddFolder(folders, SafeFolder(folder));
        }
        return FilesIn(folders, "*" + MAP_SUFFIX);
    }

    /// The clip lists beside the relink lists read, the project, and the new
    /// files (and the folder above each).
    /// The folders to look for clip lists in: beside the lists read and the
    /// project, and every folder the nameplate script looks in (each
    /// project media file's folder and the one above), plus each new file's
    /// folder and the one above. A list the nameplate script reads but this
    /// script left alone would give a clip another player's nameplate.
    internal static List<string> ClipListFolders(string projectPath, RelinkList list, List<string> mediaPaths)
    {
        List<string> folders = new List<string>();
        foreach (string file in list.Read) AddFolder(folders, SafeFolder(file));
        AddFolder(folders, SafeFolder(projectPath));
        List<string> places = new List<string>(mediaPaths);
        foreach (Move move in list.ByFrom.Values) places.Add(move.To);
        foreach (string place in places)
        {
            string folder = SafeFolder(place);
            AddFolder(folders, folder);
            AddFolder(folders, SafeFolder(folder));
        }
        return folders;
    }

    /// Adds `folder` once, whatever its case or slashes.
    internal static void AddFolder(List<string> folders, string folder)
    {
        if (string.IsNullOrEmpty(folder)) return;
        foreach (string known in folders) if (PathKey(known) == PathKey(folder)) return;
        folders.Add(folder);
    }

    /// The files matching `pattern` in `folders`, each once, whatever the
    /// case or slashes of the folder it was found through.
    internal static List<string> FilesIn(List<string> folders, string pattern)
    {
        List<string> files = new List<string>();
        Dictionary<string, bool> keys = new Dictionary<string, bool>();
        foreach (string folder in folders)
        {
            try
            {
                if (!Directory.Exists(folder)) continue;
                foreach (string file in Directory.GetFiles(folder, pattern))
                {
                    if (keys.ContainsKey(PathKey(file))) continue;
                    keys[PathKey(file)] = true;
                    files.Add(file);
                }
            }
            catch (Exception)
            {
                // A folder that can't be listed (gone, no access) has nothing to offer.
            }
        }
        return files;
    }

    static string SafeFolder(string path)
    {
        try { return string.IsNullOrEmpty(path) ? null : Path.GetDirectoryName(path); }
        catch (Exception) { return null; }
    }

    /// Asks for the relink list, starting in the project's folder, saying
    /// why it asks. Null on Cancel.
    static string[] AskForLists(string projectFolder, string why)
    {
        using (OpenFileDialog dialog = new OpenFileDialog())
        {
            dialog.Title = why;
            dialog.Filter = "DoD Studio relink list (*" + MAP_SUFFIX + ")|*" + MAP_SUFFIX + "|JSON (*.json)|*.json|All files (*.*)|*.*";
            dialog.Multiselect = true;
            if (!string.IsNullOrEmpty(projectFolder) && Directory.Exists(projectFolder)) dialog.InitialDirectory = projectFolder;
            return dialog.ShowDialog() == DialogResult.OK ? dialog.FileNames : null;
        }
    }

    internal static int CountListed(List<string> paths, RelinkList list)
    {
        int n = 0;
        foreach (string path in paths)
        {
            string key = PathKey(path);
            if (list.ByFrom.ContainsKey(key) || list.Targets.ContainsKey(key) || list.Reused.ContainsKey(key)) n++;
        }
        return n;
    }

    /// Reads one relink list into `into`; a file that isn't one is noted, not fatal.
    internal static void ReadList(string file, RelinkList into)
    {
        if (into.Read.Contains(file) || into.UnreadableFiles.Contains(file)) return;
        try
        {
            ListFile parsed = ParseList(File.ReadAllText(file, Encoding.UTF8));
            AddList(parsed, into);
            into.Read.Add(file);
            if (!parsed.HasReused) into.Older.Add(file);
        }
        catch (Exception e)
        {
            into.Unreadable.Add(Path.GetFileName(file) + " (" + e.Message + ")");
            into.UnreadableFiles.Add(file);
        }
    }

    /// The moves and reused paths of a relink list's text. Throws on text
    /// that isn't one. `reused` and `size_bytes` (#1526) are missing from
    /// lists made before them.
    internal static ListFile ParseList(string text)
    {
        Dictionary<string, object> root = Json.Parse(text) as Dictionary<string, object>;
        if (root == null || Str(root, "format") != MAP_FORMAT) throw new FormatException("not a DoD Studio relink list");
        List<object> items = Get(root, "moves") as List<object>;
        if (items == null) throw new FormatException("no moves");
        ListFile file = new ListFile();
        foreach (object item in items)
        {
            Dictionary<string, object> obj = item as Dictionary<string, object>;
            if (obj == null || string.IsNullOrEmpty(Str(obj, "from")) || string.IsNullOrEmpty(Str(obj, "to"))) continue;
            Move move = new Move();
            move.From = Str(obj, "from");
            move.To = Str(obj, "to");
            move.Why = Str(obj, "why") ?? "moved";
            object size = Get(obj, "size_bytes");
            if (size is double && (double)size > 0 && (double)size < long.MaxValue) move.Size = (long)(double)size;
            file.Moves.Add(move);
        }
        List<object> reused = Get(root, "reused") as List<object>;
        if (reused == null) return file;
        file.HasReused = true;
        foreach (object item in reused)
        {
            Dictionary<string, object> obj = item as Dictionary<string, object>;
            string path = obj == null ? null : Str(obj, "path");
            if (string.IsNullOrEmpty(path)) continue;
            List<string> couldBe = new List<string>();
            List<object> places = Get(obj, "could_be") as List<object>;
            if (places != null) foreach (object place in places) AddPlace(couldBe, place as string);
            file.Reused[PathKey(path)] = couldBe;
        }
        return file;
    }

    /// Adds `file` to `into`. Reused, never a move: a path this list both
    /// starts a move from and sends a move to (in a list Studio wrote, a
    /// `to` is a video's place now, so a `from` there was another video's:
    /// lists from before the reused field wrote those as moves); a path two
    /// lists send to different files; a path one list calls reused (#1526).
    internal static void AddList(ListFile file, RelinkList into)
    {
        foreach (KeyValuePair<string, List<string>> pair in file.Reused)
        {
            foreach (string place in pair.Value) MarkReused(into, pair.Key, place);
            if (pair.Value.Count == 0) MarkReused(into, pair.Key, null);
        }
        Dictionary<string, bool> ownTargets = new Dictionary<string, bool>();
        foreach (Move move in file.Moves) ownTargets[PathKey(move.To)] = true;
        foreach (Move move in file.Moves)
        {
            string key = PathKey(move.From);
            AddTarget(into, move);
            Move known;
            if (ownTargets.ContainsKey(key))
            {
                MarkReused(into, key, move.From);
                MarkReused(into, key, move.To);
            }
            else if (into.Reused.ContainsKey(key)) MarkReused(into, key, move.To);
            else if (into.ByFrom.TryGetValue(key, out known) && PathKey(known.To) != PathKey(move.To))
            {
                into.ByFrom.Remove(key);
                MarkReused(into, key, known.To);
                MarkReused(into, key, move.To);
            }
            else into.ByFrom[key] = move;
        }
        // A path one list maps and another calls reused is reused.
        foreach (string key in new List<string>(into.Reused.Keys))
        {
            Move known;
            if (!into.ByFrom.TryGetValue(key, out known)) continue;
            into.ByFrom.Remove(key);
            MarkReused(into, key, known.To);
        }
    }

    /// Records `move.To` as a new file, with its size; two sizes that
    /// disagree leave it unknown.
    static void AddTarget(RelinkList into, Move move)
    {
        string key = PathKey(move.To);
        long? known;
        if (!into.Targets.TryGetValue(key, out known)) { into.Targets[key] = move.Size; return; }
        if (into.SizeConflicts.ContainsKey(key) || !move.Size.HasValue) return;
        if (!known.HasValue) into.Targets[key] = move.Size;
        else if (known.Value != move.Size.Value)
        {
            into.Targets[key] = null;
            into.SizeConflicts[key] = true;
        }
    }

    static void MarkReused(RelinkList into, string key, string place)
    {
        List<string> places;
        if (!into.Reused.TryGetValue(key, out places))
        {
            places = new List<string>();
            into.Reused[key] = places;
        }
        AddPlace(places, place);
    }

    static void AddPlace(List<string> places, string place)
    {
        if (string.IsNullOrEmpty(place)) return;
        foreach (string known in places) if (PathKey(known) == PathKey(place)) return;
        places.Add(place);
    }

    /// What happened to one clip list's clips.
    internal class ClipListChange
    {
        public int Moved;
        // Clips at, or moving to, a name more than one video had whose
        // nameplate this run set aside (MANIFEST_UNSURE_NAMEPLATE).
        public int LeftOff;
        // Clips whose nameplate an earlier run set aside: still none.
        public int EarlierLeftOff;
    }

    /// Rewrites each clip list in `files` whose clips name a moved file or
    /// a reused name. The old file is kept byte for byte beside it, and the
    /// new one replaces it in one step, so a failure part way leaves the old
    /// list whole.
    /// "name (N)", "name (N, M from an earlier run)" or null when the list
    /// gives every clip its nameplate.
    internal static string LeftOffNote(string name, ClipListChange change)
    {
        int all = change.LeftOff + change.EarlierLeftOff;
        if (all == 0) return null;
        return name + " (" + all + (change.EarlierLeftOff > 0 ? ", " + change.EarlierLeftOff + " from an earlier run" : "") + ")";
    }

    internal static void UpdateClipLists(List<string> files, RelinkList list, Predicate<string> exists, Converter<string, long?> sizeOf, Summed sum)
    {
        foreach (string file in files)
        {
            string temp = null;
            try
            {
                string text = File.ReadAllText(file, Encoding.UTF8);
                Dictionary<string, object> root = Json.Parse(text) as Dictionary<string, object>;
                if (root == null || Str(root, "format") != MANIFEST_FORMAT) continue;
                ClipListChange change = RelinkClipList(root, list, exists, sizeOf);
                string leftOff = LeftOffNote(Path.GetFileName(file), change);
                if (leftOff != null) sum.ClipListsLeftOff.Add(leftOff);
                if (change.Moved == 0 && change.LeftOff == 0) continue;
                temp = file + ".relinking";
                File.WriteAllText(temp, Json.Write(root) + "\n", new UTF8Encoding(false));
                // File.Replace takes the temp file away; the copy path
                // leaves it for the finally below.
                ReplaceKeepingOld(temp, file, FreeBackupName(file));
                if (change.Moved > 0) sum.ClipLists.Add(Path.GetFileName(file) + " (" + change.Moved + ")");
            }
            catch (Exception e)
            {
                sum.ClipListsFailed.Add(Path.GetFileName(file) + " (" + e.Message + ")");
            }
            finally
            {
                if (temp != null) try { File.Delete(temp); } catch (Exception) { /* a leftover temp file harms nothing */ }
            }
        }
    }

    /// Puts `fresh` in place of `file`, keeping `file` as it was at
    /// `backup` (a free name). File.Replace does it in one step. When it
    /// can't (a drive that doesn't support it, a list open elsewhere or
    /// read-only) the old file is copied byte for byte first, unless
    /// File.Replace already moved it there, then the new one. A copy that
    /// turns out not to be needed (the list was left untouched) is removed
    /// again; one that is needed is named in the error. `fresh` is left for
    /// the caller to delete, so a temp file a scanner holds can't turn an
    /// updated list into "Couldn't update".
    static void ReplaceKeepingOld(string fresh, string file, string backup)
    {
        try
        {
            File.Replace(fresh, file, backup);
            return;
        }
        catch (Exception)
        {
            // Fall through to the copies below.
        }
        bool copied = false;
        if (!File.Exists(backup))
        {
            File.Copy(file, backup, false);
            copied = true;
        }
        // `fresh` is not deleted here but in the caller's finally: a delete
        // that failed inside this try would report an updated list as not
        // updated.
        try
        {
            File.Copy(fresh, file, true);
        }
        catch (Exception e)
        {
            if (copied && SameBytes(file, backup))
            {
                // File.Copy kept a read-only list's attribute on the copy.
                try { File.SetAttributes(backup, FileAttributes.Normal); File.Delete(backup); } catch (Exception) { /* a spare copy harms nothing */ }
                throw;
            }
            throw new IOException(e.Message + "; the list as it was is " + Path.GetFileName(backup), e);
        }
    }

    static bool SameBytes(string a, string b)
    {
        try
        {
            byte[] x = File.ReadAllBytes(a);
            byte[] y = File.ReadAllBytes(b);
            if (x.Length != y.Length) return false;
            for (int i = 0; i < x.Length; i++) if (x[i] != y[i]) return false;
            return true;
        }
        catch (Exception)
        {
            return false;
        }
    }

    /// Points each clip of a parsed clip list whose `path` is a moved file at
    /// its new one, where the project's own media would be swapped
    /// (PlansFor). A clip at a name more than one video had, or whose new
    /// file is at one, keeps its path and has its nameplate set aside under
    /// MANIFEST_UNSURE_NAMEPLATE: the project's clip at that name may be
    /// either video, so its entry must give no nameplate, and keeping the
    /// path keeps the file name taken, so the nameplate script's by-name
    /// fallback can't hand the clip to another listed clip of that name
    /// (#1526). Left out of the plans, it holds nothing. A clip whose new
    /// file is missing or another video keeps its path.
    internal static ClipListChange RelinkClipList(Dictionary<string, object> root, RelinkList list, Predicate<string> exists, Converter<string, long?> sizeOf)
    {
        ClipListChange change = new ClipListChange();
        List<object> clips = Get(root, "clips") as List<object>;
        if (clips == null) return change;
        List<Dictionary<string, object>> withPath = new List<Dictionary<string, object>>();
        List<string> paths = new List<string>();
        foreach (object item in clips)
        {
            Dictionary<string, object> clip = item as Dictionary<string, object>;
            string path = clip == null ? null : Str(clip, "path");
            if (string.IsNullOrEmpty(path)) continue;
            bool setAside = !string.IsNullOrEmpty(Str(clip, MANIFEST_UNSURE_NAMEPLATE)) && string.IsNullOrEmpty(Str(clip, MANIFEST_NAMEPLATE));
            if (setAside) change.EarlierLeftOff++;
            Plan own = PlanFor(path, list, exists, sizeOf);
            if (own.Outcome == Outcome.Unsure || (own.Outcome == Outcome.Swap && list.Reused.ContainsKey(PathKey(own.To))))
            {
                string nameplate = Str(clip, MANIFEST_NAMEPLATE);
                if (!string.IsNullOrEmpty(nameplate))
                {
                    clip.Remove(MANIFEST_NAMEPLATE);
                    clip[MANIFEST_UNSURE_NAMEPLATE] = nameplate;
                    change.LeftOff++;
                }
                continue;
            }
            withPath.Add(clip);
            paths.Add(path);
        }
        List<Plan> plans = PlansFor(paths, list, exists, sizeOf);
        for (int i = 0; i < plans.Count; i++)
        {
            if (plans[i].Outcome != Outcome.Swap) continue;
            withPath[i]["path"] = plans[i].To;
            change.Moved++;
        }
        return change;
    }

    /// `file` + BACKUP_SUFFIX, or with -2, -3... when that is taken: an
    /// earlier copy is never overwritten.
    internal static string FreeBackupName(string file)
    {
        string name = file + BACKUP_SUFFIX;
        for (int n = 2; File.Exists(name); n++) name = file + BACKUP_SUFFIX + "-" + n;
        return name;
    }

    internal static string PathKey(string path)
    {
        string p = (path ?? "").Replace('/', '\\');
        try { p = Path.GetFullPath(p); } catch (Exception) { /* keep it as written */ }
        return p.ToLowerInvariant();
    }

    /// What the run did, for the end box.
    internal class Summed
    {
        public int Swapped, AlreadyRight, NotListed, LeftUnused, Subclips, UnusedEntries;
        public List<string> Missing = new List<string>();
        public List<string> OtherLength = new List<string>();
        public List<string> Failed = new List<string>();
        public List<string> Unsure = new List<string>();
        public List<string> Held = new List<string>();
        public List<string> WrongFile = new List<string>();
        public List<string> OfflineNotListed = new List<string>();
        public List<string> ClipLists = new List<string>();
        public List<string> ClipListsLeftOff = new List<string>();
        public List<string> ClipListsFailed = new List<string>();
    }

    /// The end box's text, each list of names cut at `shown` ("and N more");
    /// int.MaxValue names every one, for the report file.
    internal static string Summary(Summed s, RelinkList list, int shown)
    {
        StringBuilder text = new StringBuilder();
        if (s.Swapped > 0) text.AppendLine("Swapped " + Count(s.Swapped, "media file") + " for " + (s.Swapped == 1 ? "its" : "their") + " new file. Every clip using " + (s.Swapped == 1 ? "it" : "them") + " keeps its place and edits. Ctrl+Z undoes it all.");
        else text.AppendLine("No media files were swapped.");
        if (s.AlreadyRight > 0) text.AppendLine(Count(s.AlreadyRight, "media file") + " already pointed at the new file.");
        if (s.Unsure.Count > 0) text.AppendLine(Count(s.Unsure.Count, "media file") + " left as " + (s.Unsure.Count == 1 ? "it was" : "they were") + ": " + (s.Unsure.Count == 1 ? "its file name was" : "each file name was") + " used by more than one video across your renames, so which one this project means can't be told. Check " + (s.Unsure.Count == 1 ? "its clips" : "their clips") + " and, where one shows the wrong video, use Project Media > right-click > Replace with the right file (in brackets, where each of those videos is now): " + Names(s.Unsure, shown) + ".");
        if (s.Held.Count > 0) text.AppendLine(Count(s.Held.Count, "media file") + " left as " + (s.Held.Count == 1 ? "it was" : "they were") + ": " + (s.Held.Count == 1 ? "its new file is" : "each new file is") + " where another clip of this project is that was left as it was, and swapping would merge the two clips into one. Settle that other clip by hand first, then run the script again. If that other clip already shows the right video, use Project Media > right-click > Replace on this one with the file in brackets: " + Names(s.Held, shown) + ".");
        if (s.WrongFile.Count > 0) text.AppendLine(Count(s.WrongFile.Count, "media file") + " left as " + (s.WrongFile.Count == 1 ? "it was" : "they were") + ": the file at " + (s.WrongFile.Count == 1 ? "its" : "each") + " new place isn't the size DoD Studio recorded, so it is another video. The list is older than your last rename: run Find Moved Videos and export the list again: " + Names(s.WrongFile, shown) + ".");
        if (s.Missing.Count > 0) text.AppendLine(Count(s.Missing.Count, "new file") + (s.Missing.Count == 1 ? " isn't" : " aren't") + " there, so " + (s.Missing.Count == 1 ? "its clip was" : "their clips were") + " left as they were: " + Names(s.Missing, shown) + ". Run Find Moved Videos in DoD Studio and export the list again.");
        if (s.OtherLength.Count > 0) text.AppendLine(Count(s.OtherLength.Count, "new file") + " " + (s.OtherLength.Count == 1 ? "has" : "have") + " a different length from the old one, so check " + (s.OtherLength.Count == 1 ? "its" : "their") + " trims: " + Names(s.OtherLength, shown) + ".");
        if (s.Failed.Count > 0) text.AppendLine(Count(s.Failed.Count, "media file") + " couldn't be swapped: " + Names(s.Failed, shown) + ".");
        if (s.LeftUnused > 0 || s.UnusedEntries > 0) text.AppendLine(Count(s.LeftUnused + s.UnusedEntries, "entry") + " in Project Media " + (s.LeftUnused + s.UnusedEntries == 1 ? "is" : "are") + " used by no clip and " + (s.LeftUnused + s.UnusedEntries == 1 ? "was" : "were") + " left alone. Remove them by hand; Project Media > Remove All Unused Media also removes any other unused media you kept there.");
        if (s.NotListed > 0) text.AppendLine(Count(s.NotListed, "other media file") + " in the project " + (s.NotListed == 1 ? "isn't" : "aren't") + " on the relink list and " + (s.NotListed == 1 ? "was" : "were") + " left alone.");
        if (s.OfflineNotListed.Count > 0) text.AppendLine("Of those, " + Count(s.OfflineNotListed.Count, "file") + (s.OfflineNotListed.Count == 1 ? " isn't" : " aren't") + " where the project expects: " + Names(s.OfflineNotListed, shown) + ".");
        if (s.Subclips > 0) text.AppendLine(Count(s.Subclips, "subclip") + " left alone: a subclip follows its parent file's swap, so check " + (s.Subclips == 1 ? "it" : "them") + " after it.");
        text.AppendLine();
        if (list.Read.Count > 0) text.AppendLine("Read " + Count(list.Read.Count, "relink list") + ": " + FilesWithDates(list.Read) + ".");
        if (list.Older.Count > 0) text.AppendLine("Made by an older DoD Studio, which can't mark every file name used by more than one video: " + FilesWithDates(list.Older) + ". For clips renamed more than once, export the list again before trusting it.");
        if (list.Skipped.Count > 0) text.AppendLine("Also found, not read: " + FilesWithDates(list.Skipped) + ".");
        if (list.Unreadable.Count > 0) text.AppendLine("Couldn't read: " + string.Join(", ", list.Unreadable.ToArray()));
        if (s.ClipLists.Count > 0) text.AppendLine("Updated the paths in " + Count(s.ClipLists.Count, "clip list") + " for the nameplate script (the old one kept as " + BACKUP_SUFFIX + "): " + string.Join(", ", s.ClipLists.ToArray()) + ".");
        if (s.ClipListsLeftOff.Count > 0) text.AppendLine("Clips at, or moving to, a file name more than one video had get no nameplate from these clip lists (a nameplate left off, never another player's; the old list kept as " + BACKUP_SUFFIX + "). When every clip shows the right video and you have run this script for the last time, export the EDL again in DoD Studio, then run the nameplate script: " + string.Join(", ", s.ClipListsLeftOff.ToArray()) + ".");
        if (s.ClipListsFailed.Count > 0) text.AppendLine("Couldn't update: " + string.Join(", ", s.ClipListsFailed.ToArray()));
        if (list.Read.Count > 0) text.AppendLine(NAMES_NOT_SEEN);
        text.AppendLine("The project isn't saved: check it, then File > Save As a new .veg.");
        text.Append("Script " + SCRIPT_REVISION + ".");
        return text.ToString().TrimEnd();
    }

    /// "<path> or <path>", where each video an unsure file may be is now,
    /// each one not on disk marked.
    internal static string OrNames(List<string> paths, Predicate<string> exists)
    {
        List<string> names = new List<string>();
        bool anyThere = false;
        if (paths != null)
        {
            foreach (string p in paths)
            {
                bool there = exists(p);
                anyThere |= there;
                names.Add(there ? p : p + " (not there)");
            }
        }
        if (names.Count == 0) return "not known";
        string joined = string.Join(" or ", names.ToArray());
        return anyThere ? joined : joined + "; none of them is there now";
    }

    static string Count(int n, string what)
    {
        if (n == 1) return n + " " + what;
        return n + " " + (what.EndsWith("y") ? what.Substring(0, what.Length - 1) + "ies" : what + "s");
    }

    static string Names(List<string> names, int shown)
    {
        if (names.Count <= shown) return string.Join(", ", names.ToArray());
        return string.Join(", ", names.GetRange(0, shown).ToArray()) + " and " + (names.Count - shown) + " more";
    }

    /// Each file's name and folder with its date, so an old list stands out.
    static string FilesWithDates(List<string> files)
    {
        List<string> names = new List<string>();
        foreach (string f in files) names.Add(Dated(f));
        return string.Join(", ", names.ToArray());
    }

    static void Say(string text, Vegas vegas)
    {
        // The VEGAS build, so a report from an older one can be told apart.
        string version = "";
        try { version = "\n\nVEGAS " + vegas.Version; } catch (Exception) { /* not worth failing the box over */ }
        MessageBox.Show(text + version, TITLE, MessageBoxButtons.OK, MessageBoxIcon.Information);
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

    /// Just enough JSON for the relink list and the clip list: objects,
    /// arrays, strings, numbers, true, false and null, read and written.
    /// VEGAS compiles scripts without a JSON library.
    internal static class Json
    {
        public static object Parse(string text)
        {
            int at = 0;
            // A byte-order mark is not JSON, but an editor may have added one.
            if (text.Length > 0 && text[0] == '\uFEFF') at = 1;
            object value = ReadValue(text, ref at);
            SkipSpace(text, ref at);
            if (at != text.Length) throw new FormatException("extra text at " + at);
            return value;
        }

        /// `value` as indented JSON, objects' keys in the order they were read.
        public static string Write(object value)
        {
            StringBuilder text = new StringBuilder();
            WriteValue(text, value, 0);
            return text.ToString();
        }

        static void WriteValue(StringBuilder text, object value, int depth)
        {
            if (value == null) { text.Append("null"); return; }
            if (value is bool) { text.Append((bool)value ? "true" : "false"); return; }
            if (value is double) { text.Append(((double)value).ToString("R", CultureInfo.InvariantCulture)); return; }
            string s = value as string;
            if (s != null) { WriteString(text, s); return; }
            Dictionary<string, object> obj = value as Dictionary<string, object>;
            if (obj != null)
            {
                if (obj.Count == 0) { text.Append("{}"); return; }
                text.Append("{\n");
                int i = 0;
                foreach (KeyValuePair<string, object> pair in obj)
                {
                    Indent(text, depth + 1);
                    WriteString(text, pair.Key);
                    text.Append(": ");
                    WriteValue(text, pair.Value, depth + 1);
                    text.Append(++i < obj.Count ? ",\n" : "\n");
                }
                Indent(text, depth);
                text.Append('}');
                return;
            }
            List<object> list = value as List<object>;
            if (list != null)
            {
                if (list.Count == 0) { text.Append("[]"); return; }
                text.Append("[\n");
                for (int i = 0; i < list.Count; i++)
                {
                    Indent(text, depth + 1);
                    WriteValue(text, list[i], depth + 1);
                    text.Append(i + 1 < list.Count ? ",\n" : "\n");
                }
                Indent(text, depth);
                text.Append(']');
                return;
            }
            throw new FormatException("can't write a " + value.GetType().Name);
        }

        static void Indent(StringBuilder text, int depth)
        {
            text.Append(' ', depth * 2);
        }

        static void WriteString(StringBuilder text, string s)
        {
            text.Append('"');
            foreach (char c in s)
            {
                switch (c)
                {
                    case '"': text.Append("\\\""); break;
                    case '\\': text.Append("\\\\"); break;
                    case '\n': text.Append("\\n"); break;
                    case '\r': text.Append("\\r"); break;
                    case '\t': text.Append("\\t"); break;
                    case '\b': text.Append("\\b"); break;
                    case '\f': text.Append("\\f"); break;
                    default:
                        if (c < ' ') text.Append("\\u").Append(((int)c).ToString("x4", CultureInfo.InvariantCulture));
                        else text.Append(c);
                        break;
                }
            }
            text.Append('"');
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
