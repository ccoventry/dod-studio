
/**
 * Runs the timeline audit script inside VEGAS on timelines it builds itself, and
 * writes down its results beside what VEGAS shows there (part of #2067). Not a
 * script on its own: timeline_audit_in_vegas.py puts it after a copy of the
 * script whose class it renames to TimelineAuditScript, starts a VEGAS with the
 * two, and reads the results.
 *
 * It works only in the empty project a VEGAS starts with, never saves, and
 * leaves an empty project behind. In a VEGAS with anything in it, it changes
 * nothing. It writes only in the test folder.
 */
public class EntryPoint
{
    // The test folder, filled in by timeline_audit_in_vegas.py.
    const string FOLDER = @"%FOLDER%";
    const double FRAME = 1 / 60.0;
    // The counting clip: 600 frames, each showing its number.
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
        try { step(); }
        catch (Exception e) { Log("ERROR", e.ToString()); }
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
        vegas.Project.Video.Width = 640;
        vegas.Project.Video.Height = 360;
        vegas.Project.Video.FrameRate = 60;
        vegas.Project.Video.FieldOrder = VideoFieldOrder.ProgressiveScan;
        Try(delegate { SetPreview(VideoRenderQuality.Best, true, VideoPreviewSize.Full); });
        Scene("clean", Clean);
        Scene("ends", Ends);
        Scene("starts", Starts);
        Scene("loop off", LoopOff);
        Scene("curve", SpedUp);
        Scene("long sound", LongSound);
        Scene("subclips", Subclips);
        Scene("solo", Solo);
        Scene("go to", GoesTo);
        Scene("marks", Marks);
    }

    // ---- The timelines ---------------------------------------------------

    /// Cut, slowed and slowed from its middle, all with their sound.
    static void Clean()
    {
        VideoTrack track = NewTrack();
        AudioTrack sound = NewSoundTrack();
        PutBoth(track, sound, Clip("count.mov"), 0, 4, 2, 1);
        PutBoth(track, sound, Clip("count.mov"), 4, 8, 3, 0.5);
        PutBoth(track, sound, Clip("count.mov"), 12, 10, 0, 1);
        Run();
    }

    /// As long as the file, then one and two frames longer.
    static void Ends()
    {
        VideoTrack track = NewTrack();
        for (int extra = 0; extra < 3; extra++)
        {
            Put(track, Clip("count.mov"), 20 * extra, WHOLE + extra * FRAME, 0, 1);
            LogPicture("last of +" + extra, 20 * extra + WHOLE + (extra - 1) * FRAME);
        }
        Run();
    }

    /// From a part of a frame, and a whole one, before the file's start. The
    /// smallest is one step of VEGAS's clock, as rounding could leave it.
    static void Starts()
    {
        VideoTrack track = NewTrack();
        double[] early = { 0.1, 0.5, 0.9, 1, 0.000006 };
        for (int i = 0; i < early.Length; i++)
        {
            VideoEvent ev = Put(track, Clip("count.mov"), 20 * i, 2, -early[i] * FRAME, 1);
            Log("OFFSET", early[i].ToString(CultureInfo.InvariantCulture), Seconds(ev.ActiveTake.Offset).ToString("0.0000000", CultureInfo.InvariantCulture));
            LogPicture("first of -" + early[i].ToString(CultureInfo.InvariantCulture), 20 * i);
        }
        Run();
    }

    static void LoopOff()
    {
        Put(NewTrack(), Clip("count.mov"), 0, WHOLE + 2, 0, 1).Loop = false;
        LogPicture("a second past the end", WHOLE + 1);
        LogPicture("the last", WHOLE + 2 - FRAME);
        Run();
    }

    /// From 100% to 200% over 8 s: the file ends on the way.
    static void SpedUp()
    {
        VideoEvent ev = Put(NewTrack(), Clip("count.mov"), 0, 8, 0, 1);
        Envelope velocity = new Envelope(EnvelopeType.Velocity);
        ev.Envelopes.Add(velocity);
        // A new curve may come with a point at its start.
        EnvelopePoint first = velocity.Points.GetPointAtX(Timecode.FromSeconds(0));
        if (first == null) velocity.Points.Add(new EnvelopePoint(Timecode.FromSeconds(0), 1));
        else first.Y = 1;
        velocity.Points.Add(new EnvelopePoint(Timecode.FromSeconds(8), 2));
        foreach (TimelineAuditScript.Finding finding in Run())
        {
            LogPicture("before", finding.At - 3 * FRAME);
            LogPicture("after", finding.At + 3 * FRAME);
        }
    }

    /// 8 s of picture and 10 s of sound in one file: which length does VEGAS
    /// give the media, and what shows after the picture's end?
    static void LongSound()
    {
        Media media = Clip("long sound.mp4");
        double length = Seconds(media.Length);
        VideoEvent ev = Put(NewTrack(), media, 0, length, 0, 1);
        Log("LENGTH", "media", Three(length));
        Log("LENGTH", "picture", Three(Seconds(ev.ActiveTake.MediaStream.Length)));
        // VEGAS takes no picture past the end of the project.
        if (length > 8.6) LogPicture("half a second past the picture's end", 8.5);
        LogPicture("the last", length - 2 * FRAME);
        Run();
        // Backwards, does VEGAS count from the picture's end or the sound's?
        Media backwards = new Subclip(vegas.Project, media.FilePath, Timecode.FromSeconds(0), Timecode.FromSeconds(length), true, "long sound backwards");
        PutBoth(NewTrack(), NewSoundTrack(), backwards, 20, 6, 0, 1);
        LogPicture("backwards, three seconds in", 23);
        Run();
    }

    /// Reversed, a part and a slowed part, each with its sound; then the
    /// sound of the last one slipped by half a second.
    static void Subclips()
    {
        VideoTrack track = NewTrack();
        AudioTrack sound = NewSoundTrack();
        PutBoth(track, sound, PartOf(0, WHOLE, true, "reversed"), 0, WHOLE, 0, 1);
        PutBoth(track, sound, PartOf(3, 4, false, "part"), 20, 4, 0, 1);
        Media slowed = PartOf(3, 4, false, "slowed part");
        AudioEvent last = PutBoth(track, sound, slowed, 40, 4, 1, 0.5);
        LogPicture("reversed", 2);
        LogPicture("part", 21);
        LogPicture("slowed part", 41);
        Run();
        last.ActiveTake.Offset = last.ActiveTake.Offset + Timecode.FromSeconds(0.5);
        Run();
    }

    /// A soloed sound track mustn't hide the picture, and a soloed video track
    /// hides the other one.
    static void Solo()
    {
        VideoTrack above = NewTrack();
        VideoTrack below = NewTrack();
        AudioTrack sound = NewSoundTrack();
        AudioTrack other = NewSoundTrack();
        Put(above, Clip("count.mov"), 0, 5, 5, 1);
        PutBoth(below, sound, Clip("count.mov"), 0, 5, 0, 1);
        PutSound(other, Clip("count.mov"), 0, 5, 0, 1);
        sound.Solo = true;
        LogPicture("with a soloed sound track", 1);
        Run();
        sound.Solo = false;
        below.Solo = true;
        LogPicture("with the lower video track soloed", 1);
        Run();
    }

    /// Go to on a loop far off, with another event selected before: first on
    /// events this script has just made, which VEGAS may not have laid out, then
    /// after a window was open for a moment, as the script's own always is.
    static void GoesTo()
    {
        VideoTrack track = NewTrack();
        Put(track, Clip("count.mov"), 0, 5, 0, 1).Selected = true;
        Put(track, Clip("count.mov"), 600, 12, 0, 1);
        GoToLoop("just made");
        vegas.UpdateUI();
        vegas.Transport.CursorPosition = Timecode.FromSeconds(610);
        Log("CURSOR", "set again after an update", Three(Seconds(vegas.Transport.CursorPosition)));
        vegas.Transport.CursorPosition = Timecode.FromSeconds(0);
        OpenAWindow();
        foreach (TrackEvent ev in track.Events) ev.Selected = Seconds(ev.Start) == 0;
        GoToLoop("after a window");
        foreach (TrackEvent ev in track.Events) if (ev.Selected) Log("SELECTED", Three(Seconds(ev.Start)));
    }

    /// Lets Windows' messages through for a second and a half, and closes by
    /// itself.
    static void OpenAWindow()
    {
        using (Form window = new Form())
        using (Timer timer = new Timer())
        {
            window.Text = "Timeline Audit's test: closes by itself";
            window.Size = new Size(400, 100);
            timer.Interval = 1500;
            timer.Tick += delegate { window.Close(); };
            timer.Start();
            window.ShowDialog();
        }
    }

    static void GoToLoop(string when)
    {
        TimelineAuditScript.Run(vegas, Settings(), delegate(TimelineAuditScript.Session session)
        {
            session.RunTicked();
            session.Choose(TimelineAuditScript.Act.GoTo, session.Results.Find(delegate(TimelineAuditScript.Finding finding) { return finding.Check.Id == "loops"; }));
        }, delegate(string text) { Log("END", text); });
        Log("CURSOR", when, Three(Seconds(vegas.Transport.CursorPosition)));
    }

    /// Two problems and a marker of the user's on the first one's frame,
    /// marked twice.
    static void Marks()
    {
        VideoTrack track = NewTrack();
        Put(track, Clip("count.mov"), 0, 5, 0, 1);
        Put(track, Clip("count.mov"), 6, 12, 0, 1);
        vegas.Project.Markers.Add(new Marker(Timecode.FromSeconds(5), "mine"));
        for (int i = 0; i < 2; i++)
        {
            Log("RUN");
            TimelineAuditScript.Run(vegas, Settings(), delegate(TimelineAuditScript.Session session)
            {
                session.RunTicked();
                session.Choose(TimelineAuditScript.Act.Mark, null);
            }, delegate(string text) { Log("END", text); });
            foreach (Marker marker in vegas.Project.Markers) Log("MARK", Three(Seconds(marker.Position)), marker.Label);
        }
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

    static AudioTrack NewSoundTrack()
    {
        return vegas.Project.AddAudioTrack();
    }

    static Media Clip(string name)
    {
        return new Media(Path.Combine(FOLDER, name));
    }

    /// `length` seconds of the counting clip from its second `start`.
    static Media PartOf(double start, double length, bool reversed, string name)
    {
        return new Subclip(vegas.Project, Clip("count.mov").FilePath, Timecode.FromSeconds(start), Timecode.FromSeconds(length), reversed, name);
    }

    /// `media` on the timeline from `start` for `length` seconds, playing it
    /// from its second `from` at `rate`. Frames aren't blended, so a picture
    /// of the timeline shows one frame of the clip.
    static VideoEvent Put(VideoTrack track, Media media, double start, double length, double from, double rate)
    {
        VideoEvent ev = track.AddVideoEvent(Timecode.FromSeconds(start), Timecode.FromSeconds(length));
        Fill(ev, media.GetVideoStreamByIndex(0), length, from, rate);
        ev.ResampleMode = VideoResampleMode.Disable;
        return ev;
    }

    static AudioEvent PutSound(AudioTrack track, Media media, double start, double length, double from, double rate)
    {
        AudioEvent ev = track.AddAudioEvent(Timecode.FromSeconds(start), Timecode.FromSeconds(length));
        Fill(ev, media.GetAudioStreamByIndex(0), length, from, rate);
        return ev;
    }

    static void Fill(TrackEvent ev, MediaStream stream, double length, double from, double rate)
    {
        if (stream == null) throw new Exception("a test clip has no such stream");
        Take take = ev.AddTake(stream);
        ev.PlaybackRate = rate;
        // A take's offset is in the timeline's time (#1536).
        take.Offset = Timecode.FromSeconds(from / rate);
        ev.Length = Timecode.FromSeconds(length);
    }

    static AudioEvent PutBoth(VideoTrack track, AudioTrack sound, Media media, double start, double length, double from, double rate)
    {
        VideoEvent picture = Put(track, media, start, length, from, rate);
        AudioEvent heard = PutSound(sound, media, start, length, from, rate);
        TrackEventGroup group = new TrackEventGroup(vegas.Project);
        vegas.Project.TrackEventGroups.Add(group);
        group.Add(picture);
        group.Add(heard);
        return heard;
    }

    // ---- Running it ------------------------------------------------------

    /// Runs every check and writes down its results.
    static List<TimelineAuditScript.Finding> Run()
    {
        Log("RUN");
        List<TimelineAuditScript.Finding> results = new List<TimelineAuditScript.Finding>();
        TimelineAuditScript.Run(vegas, Settings(), delegate(TimelineAuditScript.Session session)
        {
            session.RunTicked();
            results.AddRange(session.Results);
        }, delegate(string text) { Log("END", text); });
        foreach (TimelineAuditScript.Finding finding in results) Log("FOUND", finding.Check.Id, Three(finding.At), finding.Text);
        return results;
    }

    static string Settings()
    {
        return Path.Combine(FOLDER, "settings.txt");
    }

    /// Saves what the timeline shows on the frame at `at`. It is taken a
    /// quarter into the frame: on its edge, rounding would decide which shows.
    static void LogPicture(string what, double at)
    {
        vegas.UpdateUI();
        string name = (++pictures).ToString("0000", CultureInfo.InvariantCulture) + ".png";
        RenderStatus status = vegas.SaveSnapshot(Path.Combine(Path.Combine(FOLDER, "pictures"), name), ImageFileFormat.PNG, Timecode.FromSeconds(at + 0.25 * FRAME));
        Log("SHOWS", what, status == RenderStatus.Complete ? name : "no picture: " + status);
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
