/**
 * Test-only (#1863): puts the clips direct_nvenc_in_vegas.py made into the empty project a VEGAS
 * starts with, and writes down what VEGAS shows for each. Never saves, never renders, and leaves
 * an empty project behind. In a VEGAS with anything in it, it changes nothing. It writes only in
 * the test folder. Built like vegas/tests/KillMarkersInVegas.cs.
 */
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using ScriptPortal.Vegas;

public class EntryPoint
{
    const string FOLDER = @"%FOLDER%";
    const int SECONDS = %SECONDS%;
    const double FRAME = 1 / 60.0;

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
        Try(Scenes);
        Try(delegate { SetPreview(quality, fullSize, size); });
        // Drops the test timeline, so closing VEGAS asks nothing.
        Try(delegate { vegas.NewProject(false, false); });
        Try(delegate { SetPreview(quality, fullSize, size); });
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

    static void SetPreview(VideoRenderQuality quality, bool fullSize, VideoPreviewSize size)
    {
        vegas.Project.Preview.RenderQuality = quality;
        vegas.Project.Preview.FullSize = fullSize;
        vegas.Project.Preview.PreviewSize = size;
    }

    static void Scenes()
    {
        vegas.Project.Video.Width = 2560;
        vegas.Project.Video.Height = 1440;
        vegas.Project.Video.FrameRate = 60;
        vegas.Project.Video.FieldOrder = VideoFieldOrder.ProgressiveScan;
        Try(delegate { SetPreview(VideoRenderQuality.Best, true, VideoPreviewSize.Full); });
        string[] names = { "today.mov", "direct.mov", "direct.mp4", "direct_g30.mov", "hud.mov" };
        foreach (string name in names) Scene(delegate { Frames(name); });
        foreach (string name in new string[] { "today.mov", "direct.mov", "direct_g30.mov" }) Scene(delegate { Jumps(name); });
        foreach (string name in new string[] { "bars_today.mov", "bars_direct.mp4", "bars_today_709.mov", "bars_direct_709.mp4" }) Scene(delegate { Bars(name); });
        foreach (string path in File.ReadAllLines(Path.Combine(FOLDER, "real.txt"))) if (path.Length > 0) Scene(delegate { Real(path); });
    }

    /// The first frames, some in the middle and the last ones.
    static void Frames(string name)
    {
        VideoEvent ev = PutWhole(name, true);
        double end = Seconds(ev.Length);
        double[] at = { 0, FRAME, 2 * FRAME, 1, 5, 10, 15, SECONDS - 1, SECONDS - 3 * FRAME, SECONDS - 2 * FRAME };
        foreach (double t in at) if (t < end) Log("SHOWS", name, Number(t), Picture(t));
    }

    /// How long VEGAS takes to show a frame far from the last one, and the next one: scrubbing, and stepping.
    static void Jumps(string name)
    {
        PutWhole(name, false);
        Picture(0);
        Random random = new Random(1863);
        for (int i = 0; i < 24; i++) Log("JUMP", name, Number(Took(Math.Floor(random.NextDouble() * (SECONDS - 1) * 60) * FRAME)));
        double sum = 0;
        Picture(3);
        for (int i = 1; i <= 60; i++) sum += Took(3 + i * FRAME);
        Log("STEP", name, Number(sum / 60));
    }

    static void Bars(string name)
    {
        PutWhole(name, false);
        Log("BARS", name, Picture(0.5));
    }

    static void Real(string path)
    {
        VideoEvent ev = PutWhole(path, true, Path.GetFileName(path));
        double end = Seconds(ev.Length);
        bool shown = true;
        foreach (double t in new double[] { 0, end / 2, end - 3 * FRAME }) shown = Picture(t).EndsWith(".png") && shown;
        // The sound's length was logged beside the picture's by PutWhole.
        Log("REAL", path, Number(end), Number(lastSound), shown ? "ok" : "no picture");
    }

    static double lastSound;

    static VideoEvent PutWhole(string file, bool withSound)
    {
        return PutWhole(Path.Combine(FOLDER, file), withSound, file);
    }

    static VideoEvent PutWhole(string path, bool withSound, string name)
    {
        Media media = new Media(path);
        MediaStream picture = media.GetVideoStreamByIndex(0);
        if (picture == null) throw new Exception(name + " has no picture in VEGAS");
        VideoTrack track = new VideoTrack(vegas.Project, vegas.Project.Tracks.Count, null);
        vegas.Project.Tracks.Add(track);
        VideoEvent ev = track.AddVideoEvent(Timecode.FromSeconds(0), LengthOf(picture, media));
        ev.AddTake(picture);
        ev.ResampleMode = VideoResampleMode.Disable;
        lastSound = 0;
        if (withSound)
        {
            MediaStream sound = media.GetAudioStreamByIndex(0);
            if (sound != null)
            {
                AudioTrack heard = vegas.Project.AddAudioTrack();
                heard.AddAudioEvent(Timecode.FromSeconds(0), LengthOf(sound, media)).AddTake(sound);
                lastSound = Seconds(LengthOf(sound, media));
            }
            Log("LENGTH", name, Number(Seconds(ev.Length)), Number(lastSound));
        }
        return ev;
    }

    /// Asked for by name, so that a VEGAS without the stream's own length still builds the test.
    static Timecode LengthOf(MediaStream stream, Media media)
    {
        System.Reflection.PropertyInfo length = stream.GetType().GetProperty("Length");
        return length == null ? media.Length : (Timecode)length.GetValue(stream, null);
    }

    static void Scene(Step build)
    {
        Try(build);
        Try(delegate { vegas.Project.Tracks.Clear(); });
    }

    static double Took(double at)
    {
        Stopwatch watch = Stopwatch.StartNew();
        string name = Picture(at);
        watch.Stop();
        try { File.Delete(Path.Combine(Path.Combine(FOLDER, "pictures"), name)); } catch (Exception) { }
        return watch.Elapsed.TotalMilliseconds;
    }

    /// Saves what the timeline shows on the frame at `at`, a quarter into it: on its edge, rounding would decide.
    static string Picture(double at)
    {
        vegas.UpdateUI();
        string name = (++pictures).ToString("0000", CultureInfo.InvariantCulture) + ".png";
        RenderStatus status = vegas.SaveSnapshot(Path.Combine(Path.Combine(FOLDER, "pictures"), name), ImageFileFormat.PNG, Timecode.FromSeconds(at + 0.25 * FRAME));
        return status == RenderStatus.Complete ? name : "no picture: " + status;
    }

    static double Seconds(Timecode time)
    {
        return time.ToMilliseconds() / 1000.0;
    }

    static string Number(double value)
    {
        return value.ToString("0.0000", CultureInfo.InvariantCulture);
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
