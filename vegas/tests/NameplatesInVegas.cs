
/**
 * Runs copies of the nameplate script inside VEGAS, each with other settings, on timelines it
 * builds itself, and saves pictures of the nameplates coming in, resting and going out (#1404). Not
 * a script on its own: nameplates_in_vegas.py puts it after the copies, starts a VEGAS with it and
 * reads the results.
 *
 * It works only in the empty project a VEGAS starts with, never saves, never renders, and leaves an
 * empty project behind. In a VEGAS with anything in it, it changes nothing. It writes only in the
 * test folder.
 */
public class EntryPoint
{
    // The test folder, filled in by nameplates_in_vegas.py.
    const string FOLDER = @"%FOLDER%";
    const double FPS = 60;

    delegate void Step();

    static Vegas vegas;
    static int pictures;

    public void FromVegas(Vegas app)
    {
        vegas = app;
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

    /// Where the copies' boxes go instead of the screen.
    public static void Said(string text)
    {
        Log("BOX", text);
    }

    static void Scenes()
    {
        vegas.Project.Video.FrameRate = FPS;
        vegas.Project.Video.FieldOrder = VideoFieldOrder.ProgressiveScan;
        Log("VERSION", vegas.Version);
%SCENES%
    }

    static void Scene(string name, int width, int height, double pixelAspect, Step timeline)
    {
        Log("SCENE", name);
        try
        {
            vegas.Project.Video.Width = width;
            vegas.Project.Video.Height = height;
            vegas.Project.Video.PixelAspectRatio = pixelAspect;
            Try(delegate { SetPreview(VideoRenderQuality.Best, true, VideoPreviewSize.Full); });
            timeline();
        }
        catch (Exception e) { Log("ERROR", name, e.ToString()); }
        Try(delegate { vegas.Project.Tracks.Clear(); });
    }

    // ---- The timelines ---------------------------------------------------

    /// One long clip, one too short for a full move, and one cut in two with
    /// the parts touching. The clip in no list keeps the project going past
    /// the last nameplate: VEGAS gives no picture after a project's end.
    static void Usual(Step script)
    {
        VideoTrack track = NewTrack();
        Put(track, "long.mp4", 0, 3, 0);
        Put(track, "short.mp4", 4, 0.3, 0);
        Put(track, "long.mp4", 6, 1, 0);
        Put(track, "long.mp4", 7, 1, 1);
        Put(track, "unlisted.mp4", 9, 1, 0);
        script();
        script();
        foreach (VideoEvent plate in Plates()) Show(plate, Ends(plate));
    }

    static void One(Step script)
    {
        VideoTrack track = NewTrack();
        Put(track, "long.mp4", 0, 3, 0);
        Put(track, "unlisted.mp4", 4, 1, 0);
        script();
        foreach (VideoEvent plate in Plates()) Show(plate, Ends(plate));
    }

    /// Clips of one and of two frames.
    static void Tiny(Step script)
    {
        VideoTrack track = NewTrack();
        Put(track, "long.mp4", 0, 1 / FPS, 0);
        Put(track, "short.mp4", 1, 2 / FPS, 0);
        script();
        foreach (VideoEvent plate in Plates()) Show(plate, new List<int>());
    }

    /// Two players' clips with half a second of crossfade, so their nameplates
    /// overlap as well.
    static void Overlap(Step script)
    {
        VideoTrack track = NewTrack();
        Put(track, "long.mp4", 0, 2, 0);
        Put(track, "short.mp4", 1.5, 1, 0);
        script();
        foreach (VideoEvent plate in Plates()) Show(plate, new List<int>());
        for (int frame = 84; frame <= 126; frame += 3) Log("OVERLAP", frame.ToString(), Picture(frame / FPS));
    }

    /// What docs/vegas_nameplates.md says about changing a sliding nameplate:
    /// its end moved, then its track moved 100 pixels to the right.
    static void Changed(Step script)
    {
        VideoTrack track = NewTrack();
        Put(track, "long.mp4", 0, 3, 0);
        script();
        foreach (VideoEvent plate in Plates())
        {
            plate.Length = Timecode.FromSeconds(2);
            Show(plate, new List<int>());
            // The first look at a track's Track Motion fails outside an undo block.
            using (UndoBlock undo = new UndoBlock(vegas.Project, "nameplate test"))
            {
                ((VideoTrack)plate.Track).TrackMotion.MotionKeyframes[0].PositionX = 100;
            }
            for (int frame = 0; frame <= 16; frame++) Log("MOVED", frame.ToString(), Picture(frame / FPS));
        }
    }

    static VideoTrack NewTrack()
    {
        VideoTrack track = new VideoTrack(vegas.Project, 0, null);
        vegas.Project.Tracks.Add(track);
        return track;
    }

    static void Put(VideoTrack track, string file, double start, double length, double offset)
    {
        Media media = new Media(Path.Combine(FOLDER, file));
        VideoEvent ev = track.AddVideoEvent(Timecode.FromSeconds(start), Timecode.FromSeconds(length));
        ev.AddTake(media.GetVideoStreamByIndex(0));
        ev.ActiveTake.Offset = Timecode.FromSeconds(offset);
        ev.ResampleMode = VideoResampleMode.Disable;
    }

    // ---- What came of it -------------------------------------------------

    static List<VideoEvent> Plates()
    {
        List<VideoEvent> found = new List<VideoEvent>();
        foreach (Track track in vegas.Project.Tracks)
        {
            if (track.Name != "Nameplates") continue;
            foreach (TrackEvent ev in track.Events) found.Add((VideoEvent)ev);
        }
        return found;
    }

    /// A nameplate's times, fades and Pan/Crop, and a picture of each of `frames`.
    static void Show(VideoEvent plate, List<int> frames)
    {
        double start = Seconds(plate.Start);
        Log("PLATE", Text(start), Text(Seconds(plate.Length)), Text(Seconds(plate.FadeIn.Length)), Text(Seconds(plate.FadeOut.Length)));
        foreach (VideoMotionKeyframe key in plate.VideoMotion.Keyframes)
        {
            Log("KEY", Text(Seconds(key.Position)), Text(key.Bounds.TopLeft.X), Text(key.Bounds.TopLeft.Y), Text(key.Bounds.BottomRight.X), Text(key.Bounds.BottomRight.Y), key.Type.ToString(), Text(key.Smoothness));
        }
        foreach (int frame in frames) Log("SHOWS", frame.ToString(), Picture(start + frame / FPS));
    }

    /// The frames to look at, counted from the nameplate's start: around both
    /// ends, in the middle, and one just outside each end; every frame of a
    /// short one.
    static List<int> Ends(VideoEvent plate)
    {
        int frames = (int)Math.Round(Seconds(plate.Length) * FPS);
        List<int> found = new List<int>();
        for (int frame = -1; frame <= frames; frame++)
        {
            int fromEnd = Math.Min(frame, frames - 1 - frame);
            if (frames <= 20 || fromEnd <= 1 || (fromEnd <= 16 && fromEnd % 2 == 0) || frame == frames / 2) found.Add(frame);
        }
        return found;
    }

    /// The picture VEGAS shows a little into the frame that starts at `at`.
    static string Picture(double at)
    {
        if (at < 0) return "none";
        string file = (++pictures).ToString("0000") + ".png";
        vegas.UpdateUI();
        RenderStatus status = vegas.SaveSnapshot(Path.Combine(Path.Combine(FOLDER, "pictures"), file), ImageFileFormat.PNG, Timecode.FromSeconds(at + 0.002));
        return status == RenderStatus.Complete ? file : "no picture: " + status;
    }

    static double Seconds(Timecode time) { return time.ToMilliseconds() / 1000.0; }

    static string Text(double number) { return number.ToString("0.0000", CultureInfo.InvariantCulture); }

    static void Try(Step step)
    {
        try { step(); }
        catch (Exception e) { Log("ERROR", "the test itself", e.ToString()); }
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

    static string ResultsFile()
    {
        return Path.Combine(FOLDER, "results.txt");
    }

    static void Log(params string[] parts)
    {
        string line = string.Join("\t", parts).Replace("\r", "").Replace("\n", "\\n");
        File.AppendAllText(ResultsFile(), line + "\r\n", new UTF8Encoding(false));
    }
}
