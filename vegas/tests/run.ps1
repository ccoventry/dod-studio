# Builds and runs the VEGAS scripts' tests: the nameplate script's joining
# rule, the relink script's matching (#1514) and the kill marker script's
# reading and placing (#2067). No VEGAS needed to run them;
# its API DLL is needed to compile the scripts they test. Each script defines
# its own EntryPoint, so each is built into its own test program.
# Runs inside VEGAS: vegas_harness.py builds a copy of the relink script that
# answers its questions in code and writes its boxes to a file (see its header).
# kill_markers_in_vegas.py starts a VEGAS and tests the kill marker script on
# timelines of its own, with nobody clicking (see its header).
param([string]$Vegas = "C:\Program Files\VEGAS\VEGAS Pro 21.0")
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot
$csc = Join-Path $env:WINDIR "Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$out = Join-Path ([IO.Path]::GetTempPath()) "dodstudio-vegas-tests"
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item (Join-Path $Vegas "ScriptPortal.Vegas.dll") $out -Force
# The scripts' names start "[DoD Studio] ": Join-Path (no -Resolve) and csc take them as
# written; only a -Path that PowerShell resolves would read the brackets as a wildcard.
$suites = @(
    @{ Script = "[DoD Studio] Nameplates.cs"; Test = "NameplateMergeTest" },
    @{ Script = "[DoD Studio] Relink Clips.cs"; Test = "RelinkMatchTest" },
    @{ Script = "[DoD Studio] Kill Markers.cs"; Test = "KillMarkersTest" }
)
# VEGAS compiles scripts without System.Core (a HashSet failed to load): /noconfig drops csc's default
# references so the same mistake fails here.
$failed = 0
foreach ($suite in $suites) {
    $exe = Join-Path $out "$($suite.Test).exe"
    & $csc /nologo /noconfig /out:$exe /reference:System.dll "/reference:$(Join-Path $Vegas 'ScriptPortal.Vegas.dll')" /reference:System.Windows.Forms.dll `
        (Join-Path $here "..\$($suite.Script)") (Join-Path $here "$($suite.Test).cs")
    if ($LASTEXITCODE -ne 0) { throw "csc failed for $($suite.Test) (exit $LASTEXITCODE)" }
    Write-Output "== $($suite.Test)"
    & $exe
    if ($LASTEXITCODE -ne 0) { $failed++ }
}
exit $failed
