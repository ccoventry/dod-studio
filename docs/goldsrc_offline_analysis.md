# Offline analysis before a live test

For any question about how GoldSrc, DoD or HLAE behaves internally, read the shipped files first and propose a live test second. A live test costs a rebuild, relaunch and spectate cycle, is blocked while `hl.exe` holds the DLL, and answers by inference; several conclusions drawn from live logs were later corrected by reading the binaries. When the next step looks like "try this and send the log", ask whether the answer is already on disk. Pick the right install's files: the pre-Anniversary and the 25th Anniversary `hw.dll` differ, `client.dll` is byte-identical across installs (CLAUDE.md, "Both engine builds").

## Techniques

- **`pip install pefile capstone`.** Find call sites by scanning `.text` for `E8 rel32` or `FF 15 <slot>`; recover string arguments from `68 <imm32>`; find a function from a unique debug or error string's single reference. An `E8` scan is blind to indirect calls and to functions reached only through a vftable (`CHudSpectator::Reset`).
- **`client.dll` ships MSVC RTTI** (212 type descriptors): walk descriptor → complete-object locator → vftable to name classes. `hw.dll` has none; its `svc_*` handlers sit in a dispatch table (`goldsrc_hw_dll_survey.md`), invisible to a call-graph walk.
- **`.mdl` files:** `IDST`, `numseq` at 164, `seqindex` at 168, `mstudioseqdesc_t` 176 bytes, label first (fps +32, numframes +56).
- **Demos:** the `dem` crate (`dem-patch/`); a one-off probe goes in `analysis/examples/*_probe.rs` or `native/examples/`, never in a bin.
- **Cross-check against real source:** Xash3D-FWGS and `FWGS/hlsdk-portable`, ReHLDS (HLTV `DemoPlayer.cpp` and `World.cpp`), and Valve's unstripped Linux builds (`goldsrc_linux_symbols.md`, `goldsrc_linux_debug_symbols.md`). Fetch raw files with `curl` or `gh api`, not a summarising fetch agent: a summarised 66 KB read disagreed with itself between two passes. DoD Studio is MIT (`third_party_notices.md`), so GPL sources such as Xash3D-FWGS and ReHLDS are read for names, structure and how a thing works, and no code or constant is copied from them; offsets and values come from the shipped binaries.
- **Each hook module that touches `hw.dll` gets a `tools/verify_*_offsets.py`** that re-derives its signatures from the real DLL for both builds, parsing the Rust tables rather than hard-coding them (CLAUDE.md, "Both engine builds").

## Traps

- **Linear disassembly runs past a function's end** when there is no padding (`CHudSpectator::Draw` read as 879 bytes; it is 45). Check whether a long function's tail is called from elsewhere.
- **A compiler reuses one global for unrelated values** at different points; disassemble the whole function before naming a global.
- **A string table can't say which switches take an argument** (HLAE's `-afxForceAlpha8` takes an explicit `0` or `1`; bare, it does nothing): read the source that parses them.
- **`HashMap` Debug order is random per process and `BitVec` Debug embeds a heap pointer:** canonicalise before diffing two parses.
- **Verify every specific claim** (bit values, byte ranges, which function owns an address) against the disassembly before it goes in a doc; three errors were caught that way in one sitting.

## Before concluding

The same discipline applies to what a test shows:

- **Test the isolating case before asserting a negative.** Cheap experiments overturned confident "structurally impossible" claims twice: stitching the first and last minute of a corrupted demo worked (the real cause was one frame with a bogus length), and `gaitsequence` turned out to be an exact replicated sprint state. Diff the installs' files, not just the binaries.
- **A success test can be too weak.** "It parses" once recovered nothing (the entry ended at the first boundary). Check that the result has the property wanted.
- **Check `#[cfg]` gates before calling code dead** (CLAUDE.md, WASM): rustc's dead-code lint and a bare grep both missed a `#[cfg(target_arch = "wasm32")]` on the line above an `include!`.
- **After an automated frame check passes, look at one whole frame.** An empty rect (0,0,0,0) drew the whole crosshair sprite sheet off-centre while a centre-only check passed.
- **"Nothing changes" needs the position checked too.** A sprint check looked only at the viewmodel's model and animation and missed `DoDGunGoOnOffScreen` lowering it (#559).
- **Match the reporter's symptom before diagnosing** (#927). Two probes found a real oddity at the reported time (duck-tapping) and called it the reported twitch; the report meant another one (the upper body flickering while strafing in chase cam, invisible on a paused frame). Before writing up a visual bug, say what was seen in the report's own terms (which body part, which camera, which movement, paused or playing) and check that against the issue text; when the issue is vague, list the candidate symptoms instead of picking one. The flicker was a one-frame 180° turn that a pause or a seek almost never lands on: clips at normal speed, every frame, caught it.
- **Separate measured from inferred, and say "untested" rather than state a guess as fact** (#1739). "VEGAS 21 reads Y42B anyway", said without a test, steered an option list; a later test showed VEGAS 21 refuses it too.
- **In a review's finding, trust the claim and re-derive the citation:** twice a cited line number pointed at the wrong function while the bug was real.
