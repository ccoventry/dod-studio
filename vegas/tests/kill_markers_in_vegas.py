"""Tests the kill marker script inside VEGAS, with nobody clicking (part of #2067).

Makes test clips whose every frame shows its own number, starts a VEGAS of its
own with a copy of the script and KillMarkersInVegas.cs, which builds
timelines from the clips and runs the script on them, and then reads from the
picture under each marker whether that is the kill's frame. The clips it
trims, slows and speeds up are judged by what VEGAS shows, not by the
script's own sums.

usage: python -I kill_markers_in_vegas.py <new folder> [--clips <folder>] [--kills <folder>]
           [--vegas <VEGAS's folder>] [--ffmpeg <ffmpeg.exe>] [--only make|check]

--clips is a folder of clips DoD Studio made (its test clips, not an edit's);
they are copied, and --kills is the clip_kills folder of the Studio that made
them. Their markers are checked by time, and their pictures are left to look
at. --only make stops before VEGAS, --only check reads an earlier run again.

Everything is written in the new folder, whose path can't have a space. It
won't start while a VEGAS is open, or while the VEGAS it starts has a project
of a crashed session waiting in its usual folder; other versions' folders are
left alone. When VEGAS starts with a project in it, it
changes nothing. When nothing new comes for three minutes (a window of VEGAS's
own may be up) it gives up. Either way it leaves that VEGAS open and says so.
It never saves a project or answers a window. The backups VEGAS keeps of old
automatic saves don't stop it: every project file beside them is copied to the
new folder first, and checked to be unchanged afterwards.
Exits non-zero when a check fails.
"""
import argparse
import filecmp
import glob
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, '..', '[DoD Studio] Kill Markers.cs')
KEY = 'dodstudio_kills'
FPS = 60
BITS = 10
WIDTH, HEIGHT = 640, 360
CELL = WIDTH // BITS
# The rows of the frame number, its opposite, and a white and a black half.
BIT_ROW, NOT_ROW, SCALE_ROW, ROW_HEIGHT = 40, 160, 280, 60
MB = 1024 * 1024
QUIET_SECONDS = 180

# Each test clip's kill times, as DoD Studio writes them.
MOV_KILLS = 'v1/10.000/1.500,hs,K98/4.000,,MP40/6.200,hs,Garand/8.300,,Colt'
MP4_KILLS = 'v1/10.000/0.800,,BAR/3.300,hs,Thompson/5.000,,/9.100,hs,Knife'
TWO_KILLS = 'v1/10.000/5.000,hs,K98/5.000,,K98'
CLIPS = {
    'clip.mov': MOV_KILLS,
    'hud.mov': MOV_KILLS,
    'clip.mp4': MP4_KILLS,
    'two.mov': TWO_KILLS,
    'listed.mp4': None,
    'old.mp4': None,
    'cut.mp4': MP4_KILLS,
}
# Kept in the list folder instead of inside the file.
LISTED = {'listed.mp4': MP4_KILLS}

checks = failures = 0


def check(name, ok, detail=''):
    global checks, failures
    checks += 1
    failures += not ok
    print(('ok    ' if ok else 'FAIL  ') + name + ('' if ok or not detail else ': ' + detail))


# ---- Making the clips ---------------------------------------------------


def number_filter():
    """Draws each frame's number: a white cell per set bit, and the opposite
    row below, so a blend of two frames can't pass for a third."""
    boxes = []
    for bit in range(BITS):
        is_set = f'mod(floor(n/{2 ** bit})\\,2)'
        for row, when in ((BIT_ROW, is_set), (NOT_ROW, f'not({is_set})')):
            boxes.append(f"drawbox=x={bit * CELL}:y={row}:w={CELL}:h={ROW_HEIGHT}:color=white:t=fill:enable='{when}'")
    boxes.append(f'drawbox=x=0:y={SCALE_ROW}:w={WIDTH // 2}:h={ROW_HEIGHT}:color=white:t=fill')
    return ','.join(boxes)


def make_clips(folder, ffmpeg):
    for name, kills in CLIPS.items():
        seconds = 7 if name == 'cut.mp4' else 10
        # listed.mp4 and old.mp4 differ, or the second would find the first's list.
        quality = '18' if name != 'old.mp4' else '20'
        codec = ['-c:v', 'prores_ks', '-pix_fmt', 'yuv422p10le'] if name.endswith('.mov') else ['-c:v', 'libx264', '-crf', quality, '-pix_fmt', 'yuv420p']
        tags = [] if kills is None else ['-metadata', f'{KEY}={kills}', '-movflags', 'use_metadata_tags']
        source = f'color=black:s={WIDTH}x{HEIGHT}:r={FPS}:d={seconds},{number_filter()}'
        subprocess.run([ffmpeg, '-v', 'error', '-f', 'lavfi', '-i', source, *codec, *tags, os.path.join(folder, name)], check=True)
    kill_folder = os.path.join(folder, 'kills')
    os.mkdir(kill_folder)
    for name, kills in LISTED.items():
        write(os.path.join(kill_folder, content_hash(os.path.join(folder, name)) + '.txt'), kills)
    shutil.copyfile(os.path.join(folder, 'listed.mp4'), os.path.join(folder, 'renamed copy.mp4'))


def content_hash(path):
    """The name DoD Studio gives a video's kill list
    (native/src/hlcr/clip_id/fingerprint.rs)."""
    with open(path, 'rb') as file:
        size = os.path.getsize(path)
        data = file.read(MB) if size > 2 * MB else file.read()
        if size > 2 * MB:
            file.seek(-MB, os.SEEK_END)
            data += file.read()
    return hashlib.sha256(data).hexdigest()[:32]


def copy_real_clips(folder, clips, kills, ffmpeg):
    """Copies the clips and their kill lists, and notes what each should give."""
    real = os.path.join(folder, 'real')
    os.mkdir(real)
    expected = {}
    for path in sorted(glob.glob(os.path.join(glob.escape(clips), '*'))):
        name = os.path.basename(path)
        if not name.lower().endswith(('.mov', '.mp4', '.m4v', '.avi', '.mkv')):
            continue
        shutil.copyfile(path, os.path.join(real, name))
        text = tag_of(path, ffmpeg)
        listed = kills and os.path.join(kills, content_hash(path) + '.txt')
        if text is None and listed and os.path.exists(listed):
            shutil.copy(listed, os.path.join(folder, 'kills'))
            text = read(listed).strip()
        expected[name] = text
    write(os.path.join(folder, 'real.json'), json.dumps(expected, indent=1))


def tag_of(path, ffmpeg):
    """The kill times inside a video, asked of FFmpeg rather than read as the
    script does."""
    run = subprocess.run([ffmpeg, '-v', 'error', '-i', path, '-f', 'ffmetadata', '-'], capture_output=True, check=True)
    for line in run.stdout.decode('utf-8', 'replace').splitlines():
        if line.startswith(KEY + '='):
            return line[len(KEY) + 1:].replace('\\', '')
    return None


def make_script(folder):
    script = read(SCRIPT)
    if script.count('public class EntryPoint') != 1:
        sys.exit('The kill marker script has no single EntryPoint class.')
    script = script.replace('public class EntryPoint', 'public class KillMarkersScript')
    runner = read(os.path.join(HERE, 'KillMarkersInVegas.cs')).replace('%FOLDER%', folder)
    path = os.path.join(folder, 'KillMarkersInVegas.cs')
    write(path, script + runner)
    os.mkdir(os.path.join(folder, 'pictures'))
    return path


# ---- Running VEGAS ------------------------------------------------------


def run_vegas(folder, script, vegas):
    exes = glob.glob(os.path.join(glob.escape(vegas), 'vegas[0-9]*.exe'))
    if len(exes) != 1:
        sys.exit(f'No single vegas<version>.exe in {vegas}: pass --vegas.')
    build(folder, script, vegas)
    saves = saves_folder(exes[0], os.environ['LOCALAPPDATA'])
    stop_if_in_use(saves)
    backups = copy_project_files(folder, saves)
    process = subprocess.Popen([exes[0], '-SCRIPT:' + script])
    trouble = wait_for_end(process, os.path.join(folder, 'results.txt'))
    if trouble:
        # For a VEGAS that gets to the test only now.
        write(os.path.join(folder, 'given_up'), '')
        print(trouble)
    else:
        close(process)
    check_project_files(backups)
    if trouble:
        sys.exit(1)


def saves_folder(exe, app_data):
    """Where the VEGAS that `exe` starts keeps its automatic saves by default:
    vegas210.exe in `VEGAS Pro\\21.0` under `app_data`."""
    name = re.fullmatch(r'vegas(\d{2,})\.exe', os.path.basename(exe), re.IGNORECASE)
    if name is None:
        sys.exit(f'{exe} doesn\'t say which version of VEGAS it is. Nothing was started.')
    digits = name.group(1)
    folder = os.path.join(app_data, 'VEGAS Pro', f'{digits[:-1]}.{digits[-1]}')
    if not os.path.isdir(folder):
        sys.exit(f'{folder} isn\'t there, so nothing says whether VEGAS has a project to recover. Nothing was started.')
    return folder


def stop_if_in_use(saves):
    """Stops when a VEGAS is open, of any version, or when a crash left a
    project to recover in `saves`: VEGAS may drop it when a later one closes."""
    running = subprocess.run(['tasklist', '/FO', 'CSV', '/NH'], capture_output=True, text=True, check=True).stdout.lower()
    if any(line.startswith('"vegas') for line in running.splitlines()):
        sys.exit('VEGAS is open. Nothing was started: run this with it closed.')
    waiting = projects_to_recover(saves)
    if waiting:
        sys.exit('VEGAS may have a project to recover. Nothing was started, and these were only looked at:\n' + '\n'.join(waiting))


def projects_to_recover(saves):
    """The automatic saves in the folder `saves`, which VEGAS deletes when it
    closes normally (measured on VEGAS 21: `<PID in hex>.autosave.veg`). Their
    `.bak` files stay behind after that, and the VEGAS bridge (`vegas-mcp` on
    `main`) starts beside them too."""
    return [path for path in project_files(saves) if '.autosave.veg' in path.lower() and not path.lower().endswith('.bak')]


def project_files(saves):
    return sorted(glob.glob(os.path.join(glob.escape(saves), '*.veg*')))


def copy_project_files(folder, saves):
    """Copies the project files in the folder `saves`, backups of old automatic
    saves mostly: a VEGAS that gets the PID of an old one would write over its
    backup. Returns each one's copy."""
    copies = {}
    kept = os.path.join(folder, 'autosave backups')
    os.mkdir(kept)
    for path in project_files(saves):
        copies[path] = os.path.join(kept, os.path.basename(path))
        shutil.copy2(path, copies[path])
    return copies


def check_project_files(copies):
    changed = [path for path, copy in copies.items() if not is_same(path, copy)]
    check(f"VEGAS's {len(copies)} old project files are as they were", not changed, f"{changed}: their copies are in the test folder's \"autosave backups\"")


def is_same(path, copy):
    try:
        return filecmp.cmp(path, copy, shallow=False)
    except OSError:
        return False


def build(folder, script, vegas):
    """Builds the test, since one that doesn't build would open a window in
    VEGAS."""
    csc = os.path.join(os.environ['WINDIR'], r'Microsoft.NET\Framework64\v4.0.30319\csc.exe')
    dll = os.path.join(vegas, 'ScriptPortal.Vegas.dll')
    subprocess.run([csc, '/nologo', '/noconfig', '/target:library', '/out:' + os.path.join(folder, 'built.dll'), '/reference:System.dll',
                    '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll', '/reference:' + dll, script], check=True)


def wait_for_end(process, results):
    """Waits until the results are whole. Else says what went wrong, with VEGAS
    left as it is."""
    seen, since = '', time.monotonic()
    while True:
        time.sleep(1)
        now = read(results) if os.path.exists(results) else ''
        if now != seen:
            seen, since = now, time.monotonic()
        if 'DONE' in seen.splitlines():
            return None
        if 'STOPPED' in seen.splitlines():
            return 'VEGAS started with a project in it. Nothing was changed, and it was left open: don\'t close it, save or discard anything.'
        if process.poll() is not None:
            return f'VEGAS closed before the test was done (exit {process.returncode}). Don\'t start it again: what it offers to recover may be the test\'s.'
        if time.monotonic() - since > QUIET_SECONDS:
            return 'Nothing new from VEGAS for three minutes. It was left open: look at its window, and don\'t answer it.'


def close(process):
    """Asks VEGAS to close, as its own close button does; never by force."""
    subprocess.run(['taskkill', '/PID', str(process.pid)], capture_output=True)
    try:
        process.wait(60)
        closed = True
    except subprocess.TimeoutExpired:
        closed = False
    check('VEGAS closed', closed, 'it is still open: look at its window, and don\'t answer it')


# ---- Reading the results ------------------------------------------------


def frame_shown(folder, picture, ffmpeg):
    """The frame number a picture shows, or None when it shows no one frame."""
    path = os.path.join(folder, 'pictures', picture)
    if not os.path.exists(path):
        return None
    run = subprocess.run([ffmpeg, '-v', 'error', '-i', path, '-vf', f'scale={WIDTH}:{HEIGHT}', '-f', 'rawvideo', '-pix_fmt', 'gray', '-'], capture_output=True)
    if run.returncode != 0 or len(run.stdout) < WIDTH * HEIGHT:
        return None

    def light(x, y):
        spot = [run.stdout[(y + dy) * WIDTH + x + dx] for dy in range(-8, 9, 4) for dx in range(-8, 9, 4)]
        return sum(spot) / len(spot)

    middle = ROW_HEIGHT // 2
    white, black = light(WIDTH // 4, SCALE_ROW + middle), light(WIDTH * 3 // 4, SCALE_ROW + middle)
    if white - black < 100:
        return None
    number = 0
    for bit in range(BITS):
        x = bit * CELL + CELL // 2
        share = [(light(x, row + middle) - black) / (white - black) for row in (BIT_ROW, NOT_ROW)]
        if sorted(round(s) for s in share) != [0, 1] or max(abs(s - round(s)) for s in share) > 0.25:
            return None
        number |= round(share[0]) << bit
    return number


def kills_of(text):
    """`(seconds, label, weapon)` for each kill of a list, in order."""
    parts = [kill.split(',') for kill in text.split('/')[2:]]
    return [(float(at), f"{'HS kill' if hs else 'Kill'} {i} of {len(parts)}", weapon) for i, (at, hs, weapon) in enumerate(parts, 1)]


def read_results(folder):
    """`{scene: [run]}`, each run with its texts, events and markers."""
    scenes, run, trouble, previews = {}, None, [], []
    for line in read(os.path.join(folder, 'results.txt')).splitlines():
        kind, *parts = line.split('\t')
        if kind == 'SCENE':
            name, scenes[parts[0]] = parts[0], []
        elif kind == 'RUN':
            run = {'ASK': '', 'END': '', 'EVENT': [], 'MARK': []}
            scenes[name].append(run)
        elif kind in ('ASK', 'END'):
            run[kind] = parts[0].replace('\\n', '\n')
        elif kind in ('EVENT', 'MARK'):
            run[kind].append(parts)
        elif kind == 'PREVIEW':
            previews.append(parts[0])
        elif kind == 'LENGTH':
            print(f'      {parts[0]}: VEGAS says {parts[1]} s')
        elif kind != 'DONE':
            trouble.append(line)
    check('the preview is set as it was', len(previews) == 2 and previews[0] == previews[1], ' / '.join(previews))
    return scenes, trouble


def labels(run):
    return [mark[0] for mark in run['MARK']]


def spots(run):
    return [(mark[0], mark[1]) for mark in run['MARK']]


def check_events(name, run, shown, off, weapon=False, skip=()):
    """Every event has a marker for each kill between the first and the last
    frame it shows, and no other, each on that kill's frame give or take
    `off`; a kill that near to either end may have one or not."""
    for path, start, length, first, last in run['EVENT']:
        clip = path.replace('/', '\\').split('\\')[-1]
        if clip in skip:
            continue
        where = f'{name}, {clip} at {start} s'
        first, last = shown(first), shown(last)
        check(where + ': its first and last frame can be read', None not in (first, last), f'{first}, {last}')
        if None in (first, last):
            continue
        begin, end = float(start), float(start) + float(length)
        marks = [m for m in run['MARK'] if begin <= float(m[1]) < end]
        got = [m[0] for m in marks]
        kills = []
        for seconds, label, gun in kills_of(CLIPS.get(clip) or MP4_KILLS):
            label += ', ' + gun if weapon and gun else ''
            inside = min(round(seconds * FPS) - first, last - round(seconds * FPS))
            if inside >= off or (inside >= -off and label in got):
                kills.append((seconds, label, gun))
        wanted = [k[1] for k in kills]
        check(f'{where}: shows frames {first} to {last}, so {len(wanted)} markers', got == wanted, f'wanted {wanted}, got {got}')
        for (seconds, label, _), mark in zip(kills, marks):
            frame, kill = shown(mark[2]), round(seconds * FPS)
            check(f'{where}: {label} is on its kill', frame is not None and abs(frame - kill) <= off, f'the kill is frame {kill}, the marker shows {frame}')


def check_results(folder, ffmpeg):
    scenes, trouble = read_results(folder)
    for line in trouble:
        check('no trouble in VEGAS', False, line)
    cache = {}

    def shown(picture):
        if picture not in cache:
            cache[picture] = frame_shown(folder, picture, ffmpeg)
        return cache[picture]

    def runs(name, count):
        # One that ended in an error has no events written down.
        found = [run for run in scenes.get(name, []) if run['EVENT']]
        check(f'{name}: ran', len(found) == count, f'{len(found)} of {count} runs')
        return found if len(found) == count else None

    if r := runs('plain', 1):
        check('plain: the start window', r[0]['ASK'] == '8 kill markers to add on 2 clips.', r[0]['ASK'])
        check('plain: the end box', r[0]['END'] == 'Added 8 kill markers on 2 clips.', r[0]['END'])
        check_events('plain', r[0], shown, 0)
    if r := runs('changed', 1):
        # At up to twice the speed a frame of the timeline is two of the clip.
        check_events('changed', r[0], shown, 2)
        check('changed: 6 events', len(r[0]['EVENT']) == 6)
        starts = [shown(e[3]) for e in r[0]['EVENT']]
        check('changed: the trimmed ones start late', None not in starts and sorted(f >= 50 for f in starts) == [False] + [True] * 5, str(starts))
    if r := runs('others', 1):
        check_events('others', r[0], shown, 0, skip=('old.mp4', 'cut.mp4'))
        check('others: 12 markers, none doubled by the HUD pass', len(r[0]['MARK']) == 12, str(spots(r[0])))
        end = r[0]['END']
        check('others: the shared kills', '4 kills shown on more than one track got one marker each.' in end, end)
        check('others: the old clip is named', 'Skipped 1 clip with no kill times saved: old.mp4.' in end, end)
        check('others: the cut clip is named', 'cut by another program after DoD Studio made it: cut.mp4.' in end, end)
    if r := runs('rerun', 3):
        before, after, again = r
        own = [m for m in after['MARK'] if m[0] in ('Beat', 'mine') or m[0].endswith('sync here')]
        check('rerun: your markers and the changed one stay', [m[0] for m in own] == ['mine', 'Beat', 'HS kill 3 of 4, sync here'], str(spots(after)))
        kept = dict((label, at) for label, at in spots(before))
        check('rerun: they stay in place', [m[1] for m in own] == ['0.500', kept['Kill 2 of 4'], kept['HS kill 3 of 4']] if len(own) == 3 else False, str(spots(after)))
        script_marks = dict(after, MARK=[m for m in after['MARK'] if m not in own])
        # Two of them give way to a marker on their frame.
        check_events('rerun', script_marks, shown, 1, weapon=True)
        check('rerun: nothing where the clip was', len(script_marks['MARK']) == 8, str(spots(after)))
        check('rerun: running it again changes nothing', spots(again) == spots(after), str(spots(again)))
    if r := runs('selected', 3):
        check_events('selected', r[1], shown, 0)
        check('selected: the cut on a kill', spots(r[1]) == spots(r[0]), str(spots(r[1])))
        check('selected: the first piece alone', '1 selected clip.' in r[2]['ASK'] and spots(r[2]) == spots(r[0]), r[2]['ASK'] + str(spots(r[2])))
    if r := runs('copies', 2):
        check('copies: both have their markers', len(r[0]['MARK']) == 8, str(spots(r[0])))
        check('copies: still so with one selected', '1 selected clip.' in r[1]['ASK'] and spots(r[1]) == spots(r[0]), r[1]['ASK'] + str(spots(r[1])))
    if r := runs('subclips', 1):
        backwards = [shown(p) for p in r[0]['EVENT'][0][3:5]]
        check('subclips: the reversed one plays backwards', None not in backwards and backwards[0] > backwards[1], str(backwards))
        check('subclips: it is named', 'played backwards (a reversed subclip): clip.mov.' in r[0]['END'], r[0]['END'])
        check('subclips: only the two kills in the part, once', labels(r[0]) == ['Kill 2 of 4', 'HS kill 3 of 4'], str(spots(r[0])))
        for mark, kill in zip(r[0]['MARK'], (240, 372)):
            frame = shown(mark[2])
            check(f'subclips: {mark[0]} is on its kill', frame == kill, f'the kill is frame {kill}, the marker shows {frame}')
    if r := runs('two', 1):
        at = [round(float(m[1]) * FPS) for m in r[0]['MARK']]
        check('two on one frame: two markers side by side', labels(r[0]) == ['HS kill 1 of 2', 'Kill 2 of 2'] and at == [300, 301], str(spots(r[0])))
    if r := runs('ntsc', 1):
        check_events('59.94 fps', r[0], shown, 1)
    if os.path.exists(os.path.join(folder, 'real.json')):
        check_real(folder, runs('real', 1))


def check_real(folder, found):
    """Clips DoD Studio made: a marker at each saved time, and which pictures
    to look at."""
    if not found:
        return
    expected = json.loads(read(os.path.join(folder, 'real.json')))
    for path, start, length, _, _ in found[0]['EVENT']:
        name = path.replace('/', '\\').split('\\')[-1]
        kills = kills_of(expected[name]) if expected[name] else []
        begin = float(start)
        marks = [m for m in found[0]['MARK'] if begin <= float(m[1]) < begin + float(length)]
        placed = len(marks) == len(kills) and all(is_near(kills, i, float(m[1]) - begin) for i, m in enumerate(marks))
        check(f'{name}: {len(kills)} kills at their saved times', placed and [m[0] for m in marks] == [k[1] for k in kills], str([(m[0], m[1]) for m in marks]))
        print(f"      look at: {', '.join(m[2] for m in marks) or 'nothing'}")
    note_small_pictures(folder, found[0])
    print('      the end box: ' + found[0]['END'].replace('\n', ' '))


def note_small_pictures(folder, run):
    """Says when the real clips' pictures came out small: VEGAS takes them at
    its preview's size, which may not have changed in time."""
    for _, _, picture in run['MARK'][:1]:
        path = os.path.join(folder, 'pictures', picture)
        if not os.path.exists(path):
            return
        with open(path, 'rb') as file:
            # A PNG's width and height come first in it.
            width, height = struct.unpack('>II', file.read(24)[16:])
        if width < 1920:
            print(f'      the pictures are {width}x{height}, not 1920x1080: maybe too small to read')


def is_near(kills, i, at):
    """Whether a marker `at` seconds is where kill `i` belongs: within the
    rounding of its time, and a frame on for each kill just before it, since
    VEGAS keeps one marker a frame."""
    seconds = kills[i][0]
    before = sum(1 for k in kills[:i] if k[0] > seconds - 3 / FPS)
    return abs(at - seconds) <= (1.5 + before) / FPS + 0.001


def read(path):
    with open(path, encoding='utf-8-sig', newline='') as file:
        return file.read()


def write(path, text):
    with open(path, 'w', encoding='utf-8', newline='') as file:
        file.write(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('folder')
    parser.add_argument('--clips')
    parser.add_argument('--kills')
    parser.add_argument('--vegas', default=r'C:\Program Files\VEGAS\VEGAS Pro 21.0')
    parser.add_argument('--ffmpeg', default='ffmpeg')
    parser.add_argument('--only', choices=('make', 'check'))
    args = parser.parse_args()
    folder = os.path.abspath(args.folder)
    if ' ' in folder:
        sys.exit('The folder can\'t have a space in its path.')
    if args.only != 'check':
        if os.path.exists(folder):
            sys.exit(f'{folder} is there already: name a new folder.')
        os.makedirs(folder)
        make_clips(folder, args.ffmpeg)
        if args.clips:
            copy_real_clips(folder, args.clips, args.kills, args.ffmpeg)
        script = make_script(folder)
        if args.only == 'make':
            print(script)
            return
        run_vegas(folder, script, args.vegas)
    check_results(folder, args.ffmpeg)
    print(f'{failures} of {checks} checks failed' if failures else f'All {checks} checks passed')
    sys.exit(1 if failures else 0)


if __name__ == '__main__':
    main()
