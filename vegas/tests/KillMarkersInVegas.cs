
/**
 * Runs the kill marker script inside VEGAS on timelines it builds itself, and
 * writes down what came of it (part of #2067). Not a script on its own:
 * kill_markers_in_vegas.py puts it after a copy of the kill marker script
 * whose class it renames to KillMarkersScript, starts a VEGAS with the two,
 * and reads the results.
 *
 * It works only in the empty project a VEGAS starts with, never saves, and
 * leaves an empty project behind. In a VEGAS with anything in it, it changes
 * nothing. It writes only in the test folder.
 */
public class EntryPoint
{
    // The test folder, filled in by kill_markers_in_vegas.py.
    const string FOLDER = @"%FOLDER%";
    const double FPS = 60;
    // The test clips are this long, but for cut.mp4.
    const double WHOLE = 10;

    delegate void Step();

    static Vegas vegas;
    static int pictures;

    public void FromVegas(Vegas app)
    {
        vegas = app;
        // Written when the wait for VEGAS was given up: nobody would read this.
        if (File.Exists(Path.Combine(FOLDER, "given_up"))) return;
        File.WriteAllText(ResultsFile(), "", new UTF8Encoding(false));
        if (!IsEmpty(vegas.Project))
        {
            Log("STOPPED");
            return;
        }
        VideoRenderQuality quality = vegas.Project.Preview.RenderQuality;
        bool fullSize = vegas.Project.Preview.FullSize;
        VideoPreviewSize size = vegas.Project.Preview.PreviewSize;
        LogPreview();
        Try(Scenes);
        // Before and after: VEGAS may carry them into the next project.
        Try(delegate { SetPreview(quality, fullSize, size); });
        // Drops the test timeline, so closing VEGAS asks nothing.
        Try(delegate { vegas.NewProject(false, false); });
        Try(delegate { SetPreview(quality, fullSize, size); });
        Try(LogPreview);
        Log("DONE");
    }

    static void Try(Step step)
    {
        try
        {
            step();
        }
        catch (Exception e)
        {
            Log("ERROR", e.ToString());
        }
    }

    static bool IsEmpty(Project project)
    {
        foreach (object media in project.MediaPool) return false;
        return string.IsNullOrEmpty(project.FilePath) && project.Tracks.Count == 0 && project.Markers.Count == 0;
    }

    /// The size stays on Full while FullSize is on, so it goes last.
    static void SetPreview(VideoRenderQuality quality, bool fullSize, VideoPreviewSize size)
    {
        vegas.Project.Preview.RenderQuality = quality;
        vegas.Project.Preview.FullSize = fullSize;
        vegas.Project.Preview.PreviewSize = size;
    }

    static void LogPreview()
    {
        Log("PREVIEW", vegas.Project.Preview.RenderQuality + ", " + vegas.Project.Preview.PreviewSize + ", full size " + vegas.Project.Preview.FullSize);
    }

    static void Scenes()
    {
        SetSize(640, 360);
        vegas.Project.Video.FrameRate = FPS;
        vegas.Project.Video.FieldOrder = VideoFieldOrder.ProgressiveScan;
        Try(delegate { SetPreview(VideoRenderQuality.Best, true, VideoPreviewSize.Full); });
        Scene("plain", Plain);
        Scene("changed", Changed);
        Scene("others", Others);
        Scene("rerun", Rerun);
        Scene("selected", Selected);
        Scene("copies", Copies);
        Scene("subclips", Subclips);
        Scene("two", TwoOnOneFrame);
        Scene("ntsc", Ntsc);
        Scene("real", RealClips);
    }

    static void SetSize(int width, int height)
    {
        vegas.Project.Video.Width = width;
        vegas.Project.Video.Height = height;
    }

    // ---- The timelines ---------------------------------------------------

    static void Plain()
    {
        MovAndMp4(11);
    }

    /// A MOV and an MP4 from `second` on, whole.
    static void MovAndMp4(double second)
    {
        VideoTrack track = NewTrack();
        Put(track, Clip("clip.mov"), 0, WHOLE, 0, 1);
        Put(track, Clip("clip.mp4"), second, WHOLE, 0, 1);
        Run(false);
    }

    /// One clip trimmed, slowed, sped up and with a velocity curve.
    static void Changed()
    {
        VideoTrack track = NewTrack();
        Media clip = Clip("clip.mov");
        Put(track, clip, 0, 7, 2, 1);
        Put(track, clip, 10, 20, 0, 0.5);
        Put(track, clip, 40, 12, 3, 0.5);
        Put(track, clip, 60, 4, 1, 2);
        Curve(Put(track, clip, 70, 5, 1, 1), 5);
        Curve(Put(track, clip, 80, 10, 1, 0.5), 10);
        Run(false);
    }

    /// A HUD pass over its clip, then a clip whose kill times are in the
    /// list folder, a renamed copy of it, one with none and one cut short.
    static void Others()
    {
        VideoTrack hud = NewTrack();
        VideoTrack track = NewTrack();
        Put(hud, Clip("hud.mov"), 0, WHOLE, 0, 1);
        Put(track, Clip("clip.mov"), 0, WHOLE, 0, 1);
        Put(track, Clip("listed.mp4"), 11, WHOLE, 0, 1);
        Put(track, Clip("renamed copy.mp4"), 22, WHOLE, 0, 1);
        Put(track, Clip("old.mp4"), 33, WHOLE, 0, 1);
        Put(track, Clip("cut.mp4"), 44, 7, 0, 1);
        Run(false);
    }

    /// The user's own markers, a changed label and a moved clip between runs.
    static void Rerun()
    {
        VideoTrack track = NewTrack();
        Put(track, Clip("clip.mov"), 0, WHOLE, 0, 1);
        VideoEvent moved = Put(track, Clip("clip.mp4"), 11, WHOLE, 0, 1);
        Run(false);
        List<Marker> markers = Markers();
        Timecode onKill = markers[1].Position;
        vegas.Project.Markers.Remove(markers[1]);
        vegas.Project.Markers.Add(new Marker(onKill, "Beat"));
        vegas.Project.Markers.Add(new Marker(Timecode.FromSeconds(0.5), "mine"));
        markers[2].Label = markers[2].Label + ", sync here";
        moved.Start = Timecode.FromSeconds(15);
        Run(true);
        Run(true);
    }

    /// A clip cut on a kill's marker, then a run on its first piece only.
    static void Selected()
    {
        VideoTrack track = NewTrack();
        VideoEvent first = Put(track, Clip("clip.mov"), 0, WHOLE, 0, 1);
        Run(false);
        first.Split(Markers()[1].Position - first.Start);
        Run(false);
        first.Selected = true;
        Run(false);
    }

    /// The same clip on two tracks, five frames apart.
    static void Copies()
    {
        VideoTrack above = NewTrack();
        VideoTrack track = NewTrack();
        Put(above, Clip("clip.mov"), 5 / FPS, WHOLE, 0, 1);
        VideoEvent one = Put(track, Clip("clip.mov"), 0, WHOLE, 0, 1);
        Run(false);
        one.Selected = true;
        Run(false);
    }

    /// A reversed clip with a marker of an earlier run over it, and a subclip
    /// of 3 s to 7 s drawn out past its end.
    static void Subclips()
    {
        VideoTrack track = NewTrack();
        Media clip = Clip("clip.mov");
        Media reversed = PartOf(clip, 0, WHOLE, true, "reversed");
        Media part = PartOf(clip, 3, 4, false, "part");
        Put(track, reversed, 0, WHOLE, 0, 1);
        Put(track, part, 11, 9, 0, 1);
        vegas.Project.Markers.Add(new Marker(Timecode.FromSeconds(1.5), "HS kill 1 of 4"));
        Run(false);
    }

    /// One bullet, two kills.
    static void TwoOnOneFrame()
    {
        Put(NewTrack(), Clip("two.mov"), 0, WHOLE, 0, 1);
        Run(false);
    }

    /// A 59.94 fps project, the second clip on its frame 660.
    static void Ntsc()
    {
        vegas.Project.Video.FrameRate = 60000.0 / 1001;
        try
        {
            MovAndMp4(660 * 1.001 / FPS);
        }
        finally
        {
            vegas.Project.Video.FrameRate = FPS;
        }
    }

    /// Copies of clips DoD Studio made, one after another, in a picture big
    /// enough to read the kill feed.
    static void RealClips()
    {
        string folder = Path.Combine(FOLDER, "real");
        if (!Directory.Exists(folder)) return;
        SetSize(1920, 1080);
        string[] files = Directory.GetFiles(folder);
        Array.Sort(files);
        VideoTrack track = NewTrack();
        double at = 0;
        foreach (string file in files)
        {
            try
            {
                Media media = new Media(file);
                double length = Seconds(media.Length);
                Log("LENGTH", Path.GetFileName(file), Three(length));
                Put(track, media, at, length, 0, 1);
                at = Math.Ceiling(at + length + 1);
            }
            catch (Exception e)
            {
                // A kind of file VEGAS has no reader for: the others still count.
                Log("ERROR", Path.GetFileName(file), e.Message);
            }
        }
        Run(false);
    }

    // ---- Building them ---------------------------------------------------

    static void Scene(string name, Step build)
    {
        Log("SCENE", name);
        Try(build);
        vegas.Project.Markers.Clear();
        vegas.Project.Tracks.Clear();
    }

    /// A track below the others: Project.AddVideoTrack puts it above them.
    static VideoTrack NewTrack()
    {
        VideoTrack track = new VideoTrack(vegas.Project, vegas.Project.Tracks.Count, null);
        vegas.Project.Tracks.Add(track);
        return track;
    }

    static Media Clip(string name)
    {
        return new Media(Path.Combine(FOLDER, name));
    }

    /// `length` seconds of `media` from its second `start`.
    static Media PartOf(Media media, double start, double length, bool reversed, string name)
    {
        return new Subclip(vegas.Project, media.FilePath, Timecode.FromSeconds(start), Timecode.FromSeconds(length), reversed, name);
    }

    /// `media` on the timeline from `start` for `length` seconds, playing it
    /// from its second `from` at `rate`. Frames aren't blended, so a picture
    /// of the timeline shows one frame of the clip.
    static VideoEvent Put(VideoTrack track, Media media, double start, double length, double from, double rate)
    {
        // Asked for first: a file without one mustn't leave an empty event.
        MediaStream stream = media.GetVideoStreamByIndex(0);
        if (stream == null) throw new Exception("no video stream");
        VideoEvent ev = track.AddVideoEvent(Timecode.FromSeconds(start), Timecode.FromSeconds(length));
        Take take = ev.AddTake(stream);
        ev.ResampleMode = VideoResampleMode.Disable;
        ev.PlaybackRate = rate;
        // A take's offset is in the timeline's time (#1536), and is cut to the
        // clip's length at the speed it has when set.
        take.Offset = Timecode.FromSeconds(from / rate);
        ev.Length = Timecode.FromSeconds(length);
        return ev;
    }

    /// A velocity curve from 60% to 180% over the event.
    static void Curve(VideoEvent ev, double length)
    {
        Envelope velocity = new Envelope(EnvelopeType.Velocity);
        ev.Envelopes.Add(velocity);
        // A new curve may come with a point at its start.
        EnvelopePoint first = velocity.Points.GetPointAtX(Timecode.FromSeconds(0));
        if (first == null) velocity.Points.Add(new EnvelopePoint(Timecode.FromSeconds(0), 0.6));
        else first.Y = 0.6;
        velocity.Points.Add(new EnvelopePoint(Timecode.FromSeconds(length), 1.8));
    }

    /// Runs the script, then writes down its two texts, what each event shows
    /// first and last, and each marker with the picture under it.
    static void Run(bool weapon)
    {
        Log("RUN");
        KillMarkersScript.Run(vegas, Path.Combine(FOLDER, "kills"), delegate(string text)
        {
            Log("ASK", text);
            KillMarkersScript.Choice choice = new KillMarkersScript.Choice();
            choice.Go = true;
            choice.Weapon = weapon;
            return choice;
        }, delegate(string text) { Log("END", text); });
        vegas.UpdateUI();
        double frame = 1 / vegas.Project.Video.FrameRate;
        // Pictures are taken a quarter into a frame: on its edge, rounding
        // would decide which frame shows.
        foreach (Track track in vegas.Project.Tracks)
        {
            foreach (TrackEvent ev in track.Events)
            {
                double start = Seconds(ev.Start), length = Seconds(ev.Length);
                Log("EVENT", ev.ActiveTake.Media.FilePath, Three(start), Three(length), Picture(start + 0.25 * frame), Picture(start + length - 0.75 * frame));
            }
        }
        foreach (Marker marker in Markers()) Log("MARK", marker.Label, Three(Seconds(marker.Position)), Picture(Seconds(marker.Position) + 0.25 * frame));
    }

    /// The timeline's markers in time order.
    static List<Marker> Markers()
    {
        List<Marker> markers = new List<Marker>();
        foreach (Marker marker in vegas.Project.Markers) markers.Add(marker);
        markers.Sort(delegate(Marker a, Marker b) { return Seconds(a.Position).CompareTo(Seconds(b.Position)); });
        return markers;
    }

    /// Saves what the timeline shows at `at`, and returns the picture's name.
    static string Picture(double at)
    {
        string name = (++pictures).ToString("0000", CultureInfo.InvariantCulture) + ".png";
        RenderStatus status = vegas.SaveSnapshot(Path.Combine(Path.Combine(FOLDER, "pictures"), name), ImageFileFormat.PNG, Timecode.FromSeconds(at));
        return status == RenderStatus.Complete ? name : "no picture: " + status;
    }

    static double Seconds(Timecode time)
    {
        return time.ToMilliseconds() / 1000.0;
    }

    static string Three(double value)
    {
        return value.ToString("0.000", CultureInfo.InvariantCulture);
    }

    static string ResultsFile()
    {
        return Path.Combine(FOLDER, "results.txt");
    }

    /// One line: `parts` with tabs between them, line ends written as \n.
    static void Log(params string[] parts)
    {
        string line = string.Join("\t", parts).Replace("\r", "").Replace("\n", "\\n");
        File.AppendAllText(ResultsFile(), line + "\r\n", new UTF8Encoding(false));
    }
}
