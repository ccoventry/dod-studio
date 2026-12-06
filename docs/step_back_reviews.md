# Step-back reviews

Housekeeping (`housekeeping.md`) keeps the project tidy. It never asks whether the way something is built is still the best way to build it. A step-back review does: it takes one area of the app, looks at how it works today and what that costs, checks what else exists now, and ends with one recommendation the owner decides on.

## When

**Cadence: on demand.** A review runs when the owner asks for one and has the time; several in a month is fine. After the first few, the owner picks a fixed cadence (weekly, every two weeks or monthly). Changing it is this one line, plus a session-start offer in CLAUDE.md like the housekeeping one, added in the same PR.

A review takes about 1 to 2 hours: one research agent, and one decision for the owner at the end.

## Areas, in rotation

One area per review. The next review takes the area after the last one logged below, unless the owner names another.

1. **Capture:** HLAE and the hook DLL (`goldsrc-hooks`). How footage is taken out of the game and customised for movies; which capture work the hook DLL could take over; recording formats.
2. **Rendering:** FFmpeg, output formats, NVENC and other encoders, render speed and quality.
3. **Capture → render → VEGAS:** the whole path from a highlight to a clip on the VEGAS timeline: hand steps, waits, file sizes, relinking.
4. **Highlight finding and analysis:** the demo parsers, the analyzer, highlight detection.
5. **Studio in everyday use:** the app's pages and flows as the owner uses them: clicks, waits, confusing screens.
6. **Dev workflow:** CI, agents, reviews, the merge process.

## What a review contains

1. **The current way:** what the area does today and how, with file and doc pointers. Short.
2. **Measured pain:** what it costs, from evidence, not impressions: activity logs, failed batches, workarounds in the docs and notes, open issues in the area, timings. Each claim names its source.
3. **Alternatives:** what else exists now (other tools, newer versions, a different split of work between our code and a third party's), each with evidence: release notes, docs, measurements others published, our own past R&D. Say what each would cost to try.
4. **One recommendation**, one of three:
   - **Keep:** checked, still the best way. Say what was checked, so the next review of this area starts from there.
   - **Timed R&D spike:** an `[R&D]` issue with a measured test and a time box, for an alternative that looks better but isn't proven.
   - **Switch:** only when an earlier spike or measurement already proved it. Research alone never switches anything.

The owner gets the recommendation as one question they can answer in a word. Anything else the review turns up (bugs, small fixes, ideas) is filed as issues or listed for the owner, not acted on in the review.

## Where it goes

The review itself is a report kept outside the repo (it cites logs and local files). What the repo keeps: a row in the log below, and any issue the review files. A finding that is a lasting fact about the area (a measurement, why an alternative was turned down) goes into that area's doc in `docs/`, so the next review doesn't redo it.

## Log

| Date | Area | Recommendation | Owner's decision |
|---|---|---|---|
| 2026-12-06 | Capture | Keep HLAE; time-boxed R&D spike on the render step, the slowest part (~17x the footage length): DNxHR HQ and direct NVENC capture against Ut Video + ProRes 422 | Spike: #1816 |
