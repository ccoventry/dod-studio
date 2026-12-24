"""Builds a copy of the relink script for a test run inside VEGAS (#1526).

The copy renames the script's class to RelinkCore and adds an EntryPoint that
runs RelinkCore.Run with every question answered from the arguments and every
box written to a results file instead of shown, then lists which media each
event uses and what Project Media holds. Run the built .cs in VEGAS (Tools >
Scripting > Run Script..., or a script runner) on a test project and read
the results file. Never on a project or clips of your own edit.

usage: python -I vegas_harness.py <script.cs> <out.cs> <results.txt>
           <which list: Yes|No|Cancel> <older list: Yes|No> <pick: path;path | cancel>
"""
import sys

if len(sys.argv) != 7:
    sys.exit(__doc__)
script, out, results, answer, older, pick = sys.argv[1:7]
for value, allowed in ((answer, ('Yes', 'No', 'Cancel')), (older, ('Yes', 'No'))):
    if value not in allowed:
        sys.exit(f'{value!r} is not one of {", ".join(allowed)}')
s = open(script, encoding='utf-8').read()
s = s.replace('public class EntryPoint', 'public class RelinkCore', 1)


def cs(text):
    return '@"' + text.replace('"', '""') + '"'


picks = 'null' if pick == 'cancel' else 'new string[] { ' + ', '.join(cs(p) for p in pick.split(';') if p) + ' }'
harness = '''
public class EntryPoint
{
    const string OUT = %(out)s;

    static void Log(string text)
    {
        File.AppendAllText(OUT, text + "\\r\\n", new UTF8Encoding(false));
    }

    public void FromVegas(Vegas vegas)
    {
        File.WriteAllText(OUT, "", new UTF8Encoding(false));
        RelinkCore.Prompts p = new RelinkCore.Prompts();
        p.WhichList = delegate(List<string> found, Predicate<string> older)
        {
            Log("== WHICH LIST asked:\\r\\n" + RelinkCore.WhichListText(found, delegate(string f) { return File.GetLastWriteTime(f); }, older) + "\\r\\n-> answered %(answer)s");
            return DialogResult.%(answer)s;
        };
        p.OlderList = delegate(List<string> lists)
        {
            Log("== OLDER LIST asked:\\r\\n" + RelinkCore.OlderListText(lists) + "\\r\\n-> answered %(older)s");
            return DialogResult.%(older)s;
        };
        p.PickLists = delegate(string why)
        {
            string[] picked = %(picks)s;
            Log("== PICKER opened: " + why + " -> " + (picked == null ? "cancelled" : string.Join(";", picked)));
            return picked;
        };
        p.Show = delegate(string text) { Log("== BOX:\\r\\n" + text); };
        RelinkCore.Run(vegas, p);
        Log("== EVENTS:");
        foreach (Track track in vegas.Project.Tracks)
        {
            foreach (TrackEvent ev in track.Events)
            {
                Take take = ev.ActiveTake;
                string path = take == null || take.Media == null ? "(none)" : take.Media.FilePath;
                bool offline = false;
                try { offline = take != null && take.Media != null && take.Media.IsOffline(); } catch (Exception) { }
                Log(ev.Name + " -> " + path + (offline ? " [offline]" : ""));
            }
        }
        Log("== MEDIA POOL:");
        foreach (object item in vegas.Project.MediaPool)
        {
            Media m = item as Media;
            if (m == null && item is System.Collections.DictionaryEntry) m = ((System.Collections.DictionaryEntry)item).Value as Media;
            if (m == null) continue;
            string sub = "";
            try { if (m.IsSubclip()) sub = " [subclip]"; } catch (Exception) { }
            Log(m.FilePath + " uses=" + m.UseCount + sub);
        }
    }
}
''' % {'out': cs(results), 'answer': answer, 'older': older, 'picks': picks}
open(out, 'w', encoding='utf-8').write(s + harness)
print('wrote', out)
