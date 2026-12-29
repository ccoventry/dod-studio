"""Tests the timeline audit script inside VEGAS, with nobody clicking (part of #2067).

Makes a clip whose every frame shows its own number, starts a VEGAS of its own
with a copy of the script and TimelineAuditInVegas.cs, which builds timelines
from the clip and runs the checks on them, and then holds the results against
the frame numbers VEGAS shows there.

usage: python -I timeline_audit_in_vegas.py <new folder> [--vegas <VEGAS's folder>]
           [--ffmpeg <ffmpeg.exe>] [--kit <folder>] [--only make|check]

It starts and closes VEGAS with kill_markers_in_vegas.py's code, whose header
says when it refuses to start and what it leaves alone: --kit is the folder
that file is in, when it isn't this one. --only make stops before VEGAS,
--only check reads an earlier run again. Lines that start with "note" are what
VEGAS does where nobody had measured it: they pass or fail nothing.
Exits non-zero when a check fails.
"""
import argparse
import importlib.util
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, '..', '[DoD Studio] Timeline Audit.cs')
FRAMES = 600
IDLE_SECONDS = 10


def load_kit(folder):
    """kill_markers_in_vegas.py as a module: -I keeps its folder off the path."""
    path = os.path.join(folder, 'kill_markers_in_vegas.py')
    if not os.path.exists(path):
        sys.exit(f'{path} isn\'t there: pass --kit with the folder it is in.')
    spec = importlib.util.spec_from_file_location('kill_markers_in_vegas', path)
    kit = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(kit)
    close = kit.close

    def close_when_idle(process):
        # VEGAS may still be drawing the clips' sound, and asks about that
        # when it is closed.
        time.sleep(IDLE_SECONDS)
        close(process)

    kit.close = close_when_idle
    return kit


def make_clips(kit, folder, ffmpeg):
    for name, seconds, codec in (('count.mov', 10, ['-c:v', 'prores_ks', '-pix_fmt', 'yuv422p10le', '-c:a', 'pcm_s16le']),
                                 ('long sound.mp4', 8, ['-c:v', 'libx264', '-crf', '18', '-pix_fmt', 'yuv420p', '-c:a', 'aac'])):
        picture = f'color=black:s={kit.WIDTH}x{kit.HEIGHT}:r={kit.FPS}:d={seconds},{kit.number_filter()}'
        subprocess.run([ffmpeg, '-v', 'error', '-f', 'lavfi', '-i', picture, '-f', 'lavfi', '-i', 'sine=frequency=440:sample_rate=48000:duration=10',
                        *codec, os.path.join(folder, name)], check=True)


def make_script(kit, folder):
    script = kit.read(SCRIPT)
    if script.count('public class EntryPoint') != 1:
        sys.exit('The timeline audit script has no single EntryPoint class.')
    script = script.replace('public class EntryPoint', 'public class TimelineAuditScript')
    path = os.path.join(folder, 'TimelineAuditInVegas.cs')
    kit.write(path, script + kit.read(os.path.join(HERE, 'TimelineAuditInVegas.cs')).replace('%FOLDER%', folder))
    os.mkdir(os.path.join(folder, 'pictures'))
    return path


class Scene:
    def __init__(self):
        self.runs, self.shows, self.other = [], {}, []

    def found(self, run, check):
        """The results of one check in a run, as (seconds, text)."""
        return [(float(at), text) for kind, name, at, text in (line for line in self.runs[run] if line[0] == 'FOUND') if name == check]

    def lines(self, kind):
        return [line[1:] for line in self.other if line[0] == kind]


def read_results(kit, folder, ffmpeg):
    scenes, scene, previews = {}, Scene(), []
    for text in kit.read(os.path.join(folder, 'results.txt')).splitlines():
        line = text.split('\t')
        if line[0] == 'SCENE':
            scene = scenes[line[1]] = Scene()
        elif line[0] == 'RUN':
            scene.runs.append([])
        elif line[0] == 'SHOWS':
            scene.shows[line[1]] = kit.frame_shown(folder, line[2], ffmpeg)
        elif line[0] == 'PREVIEW':
            previews.append(line[1])
        elif line[0] == 'ERROR':
            kit.check('no trouble in VEGAS', False, line[1])
        elif scene.runs and line[0] in ('FOUND', 'END', 'MARK'):
            scene.runs[-1].append(line)
        else:
            scene.other.append(line)
    kit.check('the preview is set as it was', len(previews) == 2 and previews[0] == previews[1], ' / '.join(previews))
    return scenes


def note(text):
    print('note  ' + text)


def check_results(kit, folder, ffmpeg):
    check, scenes = kit.check, read_results(kit, folder, ffmpeg)
    ran = {'clean': 1, 'ends': 1, 'starts': 1, 'loop off': 1, 'curve': 1, 'long sound': 2, 'subclips': 2, 'solo': 2, 'go to': 0, 'marks': 2}

    def scene(name):
        got = scenes.get(name, Scene())
        whole = name in scenes and len(got.runs) == ran[name]
        check(f'{name}: ran', whole, f'{len(got.runs)} of {ran[name]} runs')
        return got if whole else None

    if s := scene('clean'):
        check('clean: cut and slowed clips with their sound have no results', not s.runs[0], str(s.runs[0]))
    if s := scene('ends'):
        listed = [round(at, 2) for at, _ in s.found(0, 'loops')]
        check('ends: a clip as long as its file shows its last frame', s.shows['last of +0'] == FRAMES - 1, str(s.shows))
        check('ends: the frame after the end is the first one again', s.shows['last of +1'] == 0, str(s.shows))
        check('ends: listed from one frame over', listed == [30, 50], str(listed))
    if s := scene('starts'):
        listed = sorted(int(at // 20) for at, _ in s.found(0, 'loops'))
        note(f'starts: offsets kept {s.lines("OFFSET")}, first frames shown {s.shows}, listed {listed}')
        ends = [i for i, frame in enumerate(s.shows.values()) if frame is not None and frame > FRAMES // 2]
        check('starts: too early by a tenth of a frame or more shows the file\'s end, and is listed', ends[:4] == listed[:4] == [0, 1, 2, 3], f'{ends}, {listed}')
        note(f'starts: too early by one step of VEGAS\'s clock: the end shows {4 in ends}, listed {4 in listed}')
    if s := scene('loop off'):
        check('loop off: the last frame is held', list(s.shows.values()) == [FRAMES - 1] * 2, str(s.shows))
        check('loop off: not listed', not s.found(0, 'loops'), str(s.runs[0]))
    if s := scene('curve'):
        before, after = s.shows.get('before'), s.shows.get('after')
        check('curve: listed where the file ends', None not in (before, after) and before > FRAMES - 20 and after < 20, str(s.shows))
    if s := scene('long sound'):
        note(f'long sound: lengths {s.lines("LENGTH")}, shows {s.shows}')
        note(f'long sound: backwards, sync says {s.found(1, "sync")}')
        check('long sound: listed where the picture ends', [round(at, 2) for at, _ in s.found(0, 'loops')] == [8], str(s.runs[0]))
    if s := scene('subclips'):
        backwards = s.shows['reversed']
        note(f'subclips: the reversed one shows frame {backwards} two seconds in, 479 by the script\'s sums')
        check('subclips: the reversed one plays backwards', backwards is not None and abs(backwards - 479) <= 1, str(s.shows))
        check('subclips: the others play as thought', [s.shows['part'], s.shows['slowed part']] == [240, 270], str(s.shows))
        check('subclips: in sync, backwards and slowed too', not s.found(0, 'sync'), str(s.runs[0]))
        slipped = s.found(1, 'sync')
        check('subclips: slipped sound is listed', len(slipped) == 1 and slipped[0][1] == 'The sound is 30 frames early.', str(slipped))
    if s := scene('solo'):
        check('solo: a soloed sound track leaves the picture', s.shows['with a soloed sound track'] == 360, str(s.shows))
        check('solo: a soloed video track hides the other', s.shows['with the lower video track soloed'] == 60, str(s.shows))
        texts = [[text for _, text in s.found(run, 'muted')] for run in (0, 1)]
        check('solo: each says what it leaves out', texts == [["This track is soloed: the other sound tracks won't be heard."], ["This track is soloed: the other video tracks won't show."]], str(texts))
    if s := scene('go to'):
        cursor = dict(s.lines('CURSOR'))
        note(f'go to: the cursor {cursor}')
        check('go to: the cursor is on it once a window was open', cursor.get('after a window') == '610.000', str(cursor))
        check('go to: only its clip is selected', s.lines('SELECTED') == [['600.000']], str(s.lines('SELECTED')))
    if s := scene('marks'):
        marks = [[line[1:] for line in run if line[0] == 'MARK'] for run in s.runs]
        at = [m[0] for m in marks[0]]
        check('marks: one a problem, beside the user\'s own', sorted(at, key=float) == ['5.000', '5.017', '16.000'], str(marks[0]))
        check('marks: marking again changes nothing', sorted(marks[0]) == sorted(marks[1]), str(marks[1]))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('folder')
    parser.add_argument('--kit', default=HERE)
    parser.add_argument('--vegas', default=r'C:\Program Files\VEGAS\VEGAS Pro 21.0')
    parser.add_argument('--ffmpeg', default='ffmpeg')
    parser.add_argument('--only', choices=('make', 'check'))
    args = parser.parse_args()
    kit = load_kit(args.kit)
    folder = os.path.abspath(args.folder)
    if ' ' in folder:
        sys.exit('The folder can\'t have a space in its path.')
    if args.only != 'check':
        if os.path.exists(folder):
            sys.exit(f'{folder} is there already: name a new folder.')
        os.makedirs(folder)
        make_clips(kit, folder, args.ffmpeg)
        script = make_script(kit, folder)
        if args.only == 'make':
            print(script)
            return
        kit.run_vegas(folder, script, args.vegas)
    check_results(kit, folder, args.ffmpeg)
    print(f'{kit.failures} of {kit.checks} checks failed' if kit.failures else f'All {kit.checks} checks passed')
    sys.exit(1 if kit.failures else 0)


if __name__ == '__main__':
    main()
