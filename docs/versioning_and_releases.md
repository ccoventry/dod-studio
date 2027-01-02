# Versioning & Releases (studio)

How version numbers get assigned, where they live, and how the two update
channels (`stable`, `experimental`) relate to `main`, `dev` and the release branches. Written up because
this isn't obvious from the workflow files alone and is easy to forget
between releases — refer back here instead of re-deriving it.

## Two kinds of dev build

"Dev" names two different things, and they behave differently, so the docs, issues and PRs use two terms:

- **Local dev:** Studio run from the repo with `npm run tauri dev` or `cargo run`. No installer; resources load from the repo tree.
- **Experimental build** (the older name was "dev channel build"): the installed, on-demand build the "Release studio (Experimental)" workflow publishes (tag `experimental-latest`, the experimental channel below).

The distinction is load-bearing for anything about resource or localization loading: the weapon-name bug (PRs #176, #177, #178) only ever showed in the installed build, since local dev ran from inside the repo tree. When a report says "the dev build" and the two would behave differently, ask which one before diagnosing.

## Where a version number lives

Four files carry a `version` field, but they don't all mean the same thing:

| File | What it's for |
|---|---|
| `studio/src-tauri/Cargo.toml` | **The real one.** Rust bakes this into the compiled binary as `CARGO_PKG_VERSION`, and `tauri-action` reads it for bundle filenames and the published `latest.json` manifest the updater actually polls. |
| `studio/src-tauri/tauri.conf.json` | Display value only (About box, window title). Stamped to match Cargo.toml's version at release time so they never disagree. |
| `studio/package.json` | Same — display/tooling only, stamped to match. |
| Root `Cargo.toml` | The Cargo **workspace's** own version (currently `0.10.0`) — unrelated to the app's version above. This is the whole `dod-studio` workspace (native/analysis/dem-patch/etc.), not studio specifically. Don't confuse the two when checking "what version are we on."

**Important:** the release workflows stamp `tauri.conf.json`/`package.json`/`Cargo.toml` with the computed release version *during the CI run only* — that stamp is **not committed back** to the repo. The checked-in versions in these files stay whatever they were (`Cargo.toml` is `0.3.0`, starting the 0.3 line; `tauri.conf.json`/`package.json` still say `0.1.0`, display-only) until someone deliberately bumps them in a PR into `dev` (see "Bumping minor/major" below). So `git grep version` in this repo will not tell you what's actually been released — check GitHub Releases instead.

## Release branches

A release is cut from `dev` onto a branch of its own, `release/X.Y.Z`, so `dev` can take new work while the release is tested. Only fixes for that release go into it, and it is the only kind of branch `main` accepts.

**Cutting one:**
1. Check that `studio/src-tauri/Cargo.toml` on `dev` says the release's `X.Y` ("Bumping to a new minor or major version", below), that `main` has been merged back into `dev` (`git log origin/dev..origin/main` lists nothing), and that `dev`'s own runs of CI and Release build check on the commit are green: with the ruleset below, GitHub refuses a release branch on a commit without its required checks. The branch runs the workflows it holds, so the commit must have `main_only_from_release.yml` (#2603), which 0.3.0 is the first release to have.
2. Make `release/X.Y.Z` on that commit: `git push origin <commit>:refs/heads/release/X.Y.Z`. If GitHub refuses it with "Changes must be made through a pull request", the owner sets `release-protection` to Disabled, the branch is made, and the ruleset goes back to Active.
3. Check that it is protected: `gh api repos/ccoventry/dod-studio/rules/branches/release/X.Y.Z` lists the same rule types and required checks as for `dev`, unless they differ on purpose. If it lists none, `release-protection` is missing, not Active or not on `release/*` ("Rulesets", below).
4. Move `dev` on to the next version in a PR of its own, with a number the owner picks. The next release takes its number from that line, so without the bump it can't ship under its own name. The release branch never changes the line, so the two don't clash.

**A fix for the release** starts from the release branch and is a PR into it (`gh pr create -B release/X.Y.Z`), with the same checks, review and findings comment as a PR into `dev`. It goes in with `python -I tools/agent-kit/merge_batch.py N M ... --into release/X.Y.Z`, one PR or up to five with one test run; `merge_train.py` takes PRs into `dev` only. Start a release's first group with `--dry-run`, which reads GitHub's answers for that branch and merges nothing, and check after the merge that each PR reads as merged, its issue is closed, and `dev` and `main` haven't moved. A PR opened into `dev` by mistake is closed, and its fix cherry-picked onto a new branch off the release branch. Changing the base of the old PR instead would keep the green checks it got with `dev`, and could bring `dev`'s new work along. `merge_batch.py` refuses a PR whose branch holds commits of `dev` that neither the release branch nor `main` has, a fix `dev` already has included: that one is brought over as below.

**Back into `dev`, right after:** a PR from a new branch off `dev` that merges `origin/release/X.Y.Z` (a merge commit, never a squash or a cherry-pick, so the release notes know the fix has shipped). Its body says `Release note: none`; the fix's own PR carries the note. Never open that PR from the release branch itself: bringing it up to date would merge all of `dev` into the release. Its fixes are reviewed already, so with no clash its findings comment is `## Review findings` / `none`, and the merge train takes it; a clash solved by hand is reviewed like any change.

A fix that is already merged into `dev` is brought over with `git cherry-pick -x`, onto a branch off the release branch. The next release would then list it again, so once this one is out, set the `dev` PR's line to `Release note: none (shipped in X.Y.Z)`.

**Trying it:** the experimental build takes the branch as an input (below). Start it from `dev`, never from `main`, whose copy of the workflow is the last release's (0.2.1's knows no `branch` and always builds `dev`): `gh workflow run release_experimental.yml --ref dev -f version=X.Y.Z -f branch=release/X.Y.Z`. While a release is being tested, publish experimental builds from its branch only: the channel holds one build at a time, so one from `dev` would replace the release's for everyone testing it. The first line of its notes names the branch it was built from.

**Releasing it:** a PR from `release/X.Y.Z` into `main`. Open it once the release before it is published, or re-run its "PR into main comes from dev" check then: the check works out the next version from the tags. Then `main` goes back into `dev` ("Right after each stable release", below), which also brings any fix not yet merged back.

**A patch to a release that is out** (`X.Y.1` while `dev` is on the next minor): make `release/X.Y.1` on the last commit of `release/X.Y.0`, where the PR into `main` ran the checks, not on `main`, whose merge commit has none of its own. Make the fix's branch from `origin/main`, so its PR brings that merge commit along: a PR into `main` must contain all of `main`. When another release is being tested meanwhile, merge `main` into its branch by PR too.

**Rulesets:** release branches have one of their own, `release-protection`, on `release/*`: a copy of `dev-protection`, so a release branch takes PRs only, with the same required checks, and can't be deleted or force-pushed. The two are kept apart so that a change to `dev`'s rules doesn't reach a release being tested; a change meant for both is made in both. An experimental build of a release branch asks for that branch's checks, so without this ruleset it is refused. `main-protection` requires the check that refuses any other source (`.github/workflows/main_only_from_release.yml`); its job is still called "PR into main comes from dev", for the reason given there. The same check refuses a release branch whose number isn't the version that would ship.

## Stable channel — automatic

`.github/workflows/release_stable.yml` fires on every push to `main`. Since `main` is ruleset-protected (PR-only, no direct pushes), every push here really is the merge of a release branch — there's no other kind of push that lands on `main`. `.github/workflows/main_only_from_release.yml` enforces the other half: a PR into `main` from any branch but `release/X.Y.Z` fails its required check.

**Version is auto-computed, no manual entry required:**
1. Read `Cargo.toml`'s checked-in version, take just the `major.minor` (e.g. `0.1`).
2. Look at existing git tags matching `v<major>.<minor>.*` and find the highest patch number.
3. Next patch = highest + 1 (or `0` if no tag under that major.minor exists yet).

So a routine merge to `main` just becomes the next patch automatically — `0.1.0` → `0.1.1` → `0.1.2` → ... with zero manual steps. This is why "main is 0.1.1" even though `Cargo.toml` still says `0.1.0` on disk: `0.1.1` is a tag/release that happened, not a file edit that landed.

The workflow also accepts an optional `workflow_dispatch` `version` input — a manual override for the rare case that needs one (e.g. skipping a patch number, or re-cutting a release). Leave it blank for the normal auto-computed path. An override must be a plain `X.Y.Z`: the workflow refuses a suffix, since Studio reads a pre-release suffix as an experimental build and would then offer that stable build any version, an older one included (#2163). It must also be on the `X.Y` line `Cargo.toml` sets, unless it rebuilds a release that is out: a number typed too high (`3.0.1`) can't be taken back, since Studio refuses every release up to it. For the same reason a bad release is fixed by a higher number, never by deleting it: deleting one no longer moves its users back to the one before.

**No release with unchecked test steps (#1909).** Before the release PR into `main`, every line of the standing test checklist (#1909) that belongs to a PR in the release is ticked (these are steps of PRs merged before the test-before-merge rule, docs/pr_rules.md, "Test steps run before merge"; no new step is added for a merged PR): run it (the agent steps in one pass while the owner is away, the owner steps as a short session with them), or the owner names it in the release PR as knowingly shipped unchecked. A step that finds a bug gets its own issue, and its fix lands on the release branch before the release.

**Right after each stable release, check the web analyzer.** The same push to `main` publishes the site (`.github/workflows/deploy_web.yml`), and a failed run leaves the previous site up with no other sign. Check that:
- the "Deploy Web App to GitHub Pages" run on `main` is green (if it failed on a download, re-run it);
- `https://ccoventry.github.io/dod-studio/` loads with its styles;
- dropping `test-fixtures/ci_fixture.dem` on it fills all 8 tabs, and the Chat Log's Team filter starts with "All";
- the browser's network panel shows `assets/web_analyzer_bg-<hash>.wasm` served as `application/wasm`, and no 404.

**Right after each stable release, merge `main` back into `dev`:** a PR from a branch off `dev` that merges `origin/main` (a merge commit, never a squash, CLAUDE.md), so the release's merge commit is on `dev` too. It changes no files, or only those of fixes not yet merged back, which are reviewed already, so a check of that diff is its review: its findings comment is `## Review findings` / `none`, and the merge train takes it like any other PR (PR #1800 is the example).

Published as a real (non-draft, non-prerelease) GitHub Release tagged `v<version>` and named `DoD Studio v<version>` (releases up to v0.1.3 were named "DoD Tools Studio"). The body is "See assets below to download." followed by the release notes, covering the PRs merged since the previous stable tag (see "Release notes" below). The `stable` update channel polls this via GitHub's `/releases/latest` alias, which only ever resolves to a release like this one.

## Experimental channel — manual, on-demand

`.github/workflows/release_experimental.yml` is `workflow_dispatch`-only — it never fires automatically, not even on push to `dev`. It builds `dev`, or the release branch its `branch` input names (`release/X.Y.Z`, with the same `X.Y.Z` as the version). Anything else is refused, and so is `dev` under the version of a release that has its branch. You trigger it by hand whenever you want to publish a build for experimental-channel testing.

**Version entry is currently required, and free-text:**
- The `version` input asks for "the version this build is heading toward" (e.g. `0.1.2`) — your own guess at what the *next* stable version will eventually be, not a value read from anywhere.
- Never enter a lower version than the previous experimental build's: on its own channel Studio offers only a higher version (#2163), so a build numbered below the one experimental users run is never offered to them. The workflow refuses such an input, one that isn't a plain `X.Y.Z`, and one that is neither on the branch's `Cargo.toml` line nor on the next minor's. It can't check a wrong last number (`0.3.11` for `0.3.1`), so read it twice. When a run failed after it deleted the old `experimental-latest`, there is nothing to compare with: it warns, and the version must be at least that of the build published last. So once an experimental build of `dev` carries a later version, the branch of an earlier release can't be tried on this channel any more: publish a fix release's builds before `dev`'s next version goes out.
- The workflow appends `-<GitHub run number>` automatically (e.g. `0.1.2-47`). This isn't cosmetic — it's load-bearing for three reasons documented in the workflow itself:
  1. A semver pre-release suffix (`-47`) always sorts *below* the plain version it's attached to, so an experimental build only ever offers itself as an update to someone already on an older experimental build — never to a stable build checking the Stable channel.
  2. The run number is monotonically increasing across dispatches, unlike a git short-SHA (which sorts alphabetically, not chronologically) — so a second experimental build always looks newer than the first.
  3. The MSI/WiX bundler Tauri uses on Windows only accepts a single, purely-numeric pre-release segment. `-dev.<sha>` and `-dev.<run number>` were both tried and rejected by real builds before landing on the current bare `-<run number>` — see the workflow's own comment and [this Tauri discussion](https://github.com/tauri-apps/tauri/discussions/7600) for the failure mode.

Published as a **prerelease** named `DoD Studio <version> (experimental)`, with release notes covering the PRs merged since the **latest stable tag** (so they list what this build has that the stable channel lacks, not what an older stable already shipped), always overwriting the same fixed tag `experimental-latest` (the previous `experimental-latest` release+tag is deleted first). The `experimental` update channel polls this via the fixed URL `.../releases/download/experimental-latest/latest.json` — a direct tag reference, not `/releases/latest`, since GitHub's `/latest` alias never resolves to a prerelease.

## No tests in the release job: CI's results instead

Neither release workflow runs the tests. Every commit on `dev`, `main` and a release branch arrives through a PR whose required checks passed, so rerunning them cost 2.5-10 minutes a release for nothing (#915). Instead, a "Require passing CI on this commit" step early in the job runs `.github/scripts/require_ci_passed.py`, which reads the required status checks of the branch's ruleset (the branch being built for experimental, `dev` or `release/X.Y.Z`; `main` for stable) and fails the release, naming each check, unless every one has a passing run by its exact job name:

- **On the commit itself, or on a commit with the same tree.** A stable release builds main's merge commit of the release branch, and CI never runs on main, so its CI is on the merge's second parent: the release branch's tip, where the PR into `main` ran it. That counts because the rulesets require an up-to-date branch: the merge commit's tree equals the PR head's, and CI's pull_request run tested exactly that tree. A commit no CI run tested (an admin push, say) fails.
- **The latest run per commit counts**, so a re-run replaces a failure. `success`, `neutral` and `skipped` pass, as in the rulesets.
- **A red run on any of those commits fails the release,** also when the check is green or skipped on another. dev's push CI runs everything, while a PR's skips what the PR didn't touch, and `Rust workspace tests` and `Frontend e2e tests` are green there with nothing tested. If the red one was a one-off, re-run it on its own commit, wait until it is green, then start the release again. GitHub takes a re-run only in the 30 days after the run started; after that, merge a change to a file, since the new commit gets runs of its own (an empty commit has the same tree, so the red run would still count).
- **It waits** (up to 25 minutes, the workflows' `--timeout`) while a run is still going, e.g. dev's push CI right after a merge, or a red check's re-run once GitHub lists it. `Rust workspace tests` and `Frontend e2e tests` add up other jobs, so GitHub lists their re-run only when those are done, and until then a release still stops. Any other red check ends the wait at once.

Locally: `python .github/scripts/require_ci_passed.py --sha <commit> --branch main`.

## Release notes

Both release workflows build their release body with `.github/scripts/release_notes.py` (a "Collect release notes" step early in the job, so a failure costs seconds, not a build) and pass it to `tauri-action` as `releaseBody`, with `generateReleaseNotes` off. GitHub's own generated notes (#165, #490) listed ~290 bare PR titles, mostly under "Other changes" because few PRs carry a label, and the experimental build compared from v0.1.3 instead of the last stable v0.1.4, so it relisted shipped PRs. `.github/release.yml` still groups GitHub's notes, but only for someone clicking "Generate release notes" on the release page.

**The `Release note:` line.** Every PR body starts with one (`.github/pull_request_template.md`; CLAUDE.md has the rule):

    Release note: Fixed: The game no longer crashes on the first frame of a preview.

One plain-language line for players. The optional prefix (`New:`, `Fixed:`, `Changed:`) picks the group; without one, a `bug` label means Fixed, `enhancement` means New, and anything else is Changed. `none`, with or without a reason in brackets (`none (tests only)`), means internal work, and so does an empty or unfilled line: the PR appears only in the full list, when that fits. Only the first such line in a body counts, and HTML comments are ignored, so the template's guidance never becomes a note.

**The `Supersedes release note:` line.** When a PR renames or changes something an earlier PR in the same release added, its body can say so (v0.2.0's notes otherwise named the `dodstudio_*` commands that #719 had renamed to `ds_*`):

    Supersedes release note: #710, #731

Matched like the `Release note:` line (case-insensitive, `notes` too, bold or list forms); numbers with or without `#`, separated by commas or spaces; several such lines add up. Each listed PR that is in the same release range is dropped from the notes and from the full PR list, and this PR's own note stands for it. Chains collapse: if A supersedes B and B supersedes C, only A shows. A listed PR outside the range already shipped, so its note is already out: the script prints a notice and drops nothing. A superseding PR with no note of its own (or `none`) still drops the PRs it lists, with a warning naming the notes lost. Every drop is logged to the job log (`release notes: #731 dropped: superseded by #1013`).

**What the script does:**
1. **Previous tag.** The highest stable `vX.Y.Z` tag on `origin`: for experimental, the latest one (never `experimental-latest`); for stable, the highest one below the version being released (`--before`). Only tags on the remote count, since a local clone can also carry the upstream dod-tools tags (`v0.2.0` .. `v0.10.0`), which are not this project's releases. `--from` overrides it.
2. **PRs in the range.** Every `Merge pull request #N` merge commit in `<previous tag>..<target>`, not just first-parent ones (so a stable release on `main` reaches the PRs that landed on `dev`, and a PR merged into another PR's branch counts too), plus squash merges (`... (#N)`) on the target's first-parent history. The range works for experimental even though the last stable tag sits on `main`, not `dev`: the release merge's second parent is the release branch's tip, so everything that branch held is excluded, its own fixes too, once `dev` has them by a merge. Release plumbing PRs (`release/X.Y.Z` → `main`, and `dev` → `main` before release branches) are dropped.
3. **Bodies.** One `gh api graphql` call per 50 PRs reads title, body and labels (`pull-requests: read` on the workflows).
4. **Output.** The workflow's first line ("On-demand experimental build from `dev` …" / "See assets below to download."), then "What's new" (the summary file, below), then `## New`, `## Fixed`, `## Changed` with `- <note> (#N)` bullets, then a collapsed `<details>` list of every merged PR title, then a "Full diff" compare link. GitHub refuses a body over 125,000 characters, and only at the publish, after the build and after the experimental workflow deleted the old release (0.3.0-25 failed so and left that channel empty). So notes that would be too long leave the list of PR titles out, as the compare link leads to them, and notes too long even without it fail this step, with their length.

**A hand-written summary per version.** When `.github/release_notes/<version>.md` exists, its content is printed first under "What's new". The version is the experimental workflow's input without the `-<run number>` (an experimental `0.2.0-57` build reads `0.2.0.md`) or the stable workflow's computed version, so one file serves both the experimental builds heading to a version and its stable release. Write it for a release worth a summary (0.2.0, 0.2.1, 0.3.0 and 0.3.1 have one); routine patches need none.

**New since the previous experimental build.** The experimental workflow passes `--since-experimental`, so the body opens with `## New since <previous version>`: the `### New` / `### Fixed` / `### Changed` notes of the PRs merged after the commit the current `experimental-latest` release was built from. Everything below it (the since-the-stable-tag notes and the list of every PR title, `### All N pull requests`, when it fits) folds into one `<details>` titled "Everything since vX.Y.Z" (the app shows that fold with its New / Fixed / Changed headings and no PR titles). The script reads that release (`gh release view experimental-latest`) in the Collect release notes step, before the delete step removes it: the version from its name ("DoD Studio 0.2.1-15 (experimental)"), the commit from its body ("Built from commit <40 hex>"). With no such release, no commit line, or a commit that is not an ancestor of the target, the section is left out and the body is the old layout (stderr says why); nothing fails. `Supersedes release note:` applies first over the whole range, so a superseded PR is in neither list. Stable releases do not pass the flag and are unchanged. For a local dry run, `--since-commit <sha> --since-version 0.2.1-15` names the previous build by hand.

**In the app.** The same step copies the body to `studio/public/release_notes.md` (gitignored), which Vite puts beside `index.html`, so the build's What's New window (`whats_new.js`, #1013) shows its own notes offline. The window reads them with `release_notes_view.js`: it leaves out what comes before the first heading (the workflow's first line) and the "Full diff" link, and folds the `<details>` list of PR titles under "everything else" (in an experimental body that fold holds the grouped notes, and the "All N pull requests" title list is left out, so the app shows the new-since section first and the notes since the stable tag folded below it). Other versions come from `GET /repos/ccoventry/dod-studio/releases` (`native::shared::release_history`), so a change to the body's layout shows in the app too.

**Locally** (needs `gh` logged in; prints to stdout without `--output`):

    python .github/scripts/release_notes.py --target origin/dev --version 0.2.0
    python -m unittest discover -s .github/scripts -p "test_*.py"

## Symbols for crash reports

A crash report sent to the project (#2147) holds addresses, not names. Sentry turns the addresses in DoD Studio's own code into functions and source lines with the symbols of the exact build that crashed, so both release workflows build with line tables (`CARGO_PROFILE_RELEASE_DEBUG` and `CARGO_PROFILE_RELEASE_STRIP`, set on the job, so nobody's own build changes). The installers don't include the symbols. The game's `hw.dll` and `client.dll` have no public symbols, so they stay as a module and an offset.

After publishing, the run first keeps the symbols as an artifact named `symbols-<version>` for 90 days, since they can't be made again. Then `.github/scripts/upload_symbols.py` checks the app's exe, the hook DLL and the `.pdb` of each, and uploads them with `sentry-cli`, which `.github/sentry_cli/package-lock.json` holds to a hash. Dependabot opens no updates for that folder: to update the tool, change the version in `package.json` and run `npm install --package-lock-only --force` in that folder. A failed upload never fails a release. `release_build_check.yml` makes the same symbols and only checks them.

**The token.** The upload needs the repository secret `SENTRY_AUTH_TOKEN`: an organization token from Sentry (Settings > Developer Settings > Organization Tokens), which can upload build files and can't read reports. Only the upload step sees it. Without it the upload is skipped with a warning.

**When Sentry didn't get them**, download that artifact and unzip it into a folder named `target`. Set `SENTRY_AUTH_TOKEN`, and run (any `sentry-cli` will do):

    python .github/scripts/upload_symbols.py --cli <path to sentry-cli> --root <the folder target is in> --upload

Reports that came in before the symbols did stay as they are. Sentry removes symbols that no report has used for 90 days ([its docs](https://docs.sentry.io/platforms/native/data-management/debug-files/)), so a first crash report from an older release can show addresses only.

## Bumping to a new minor or major version

Not automatic on either channel — deliberately a human decision. Edit `studio/src-tauri/Cargo.toml`'s `version` field (e.g. `0.1.0` → `0.2.0`) on `dev`, before the release is cut: right after the previous cut, or as part of whatever PR is landing the milestone that justifies it. Run `python .github/scripts/stamp_lock_version.py --package desktop-studio --version X.Y.0` too, so `Cargo.lock` says the same. The next push to `main` after that lands will have no existing `v0.2.*` tags yet, so `release_stable.yml`'s patch computation naturally starts that new line at `0.2.0`.

## The app's Windows identity

`tauri.conf.json` holds three values that are the installed app's identity, not just labels: `productName` (`DoD Studio`: the install folder `%LOCALAPPDATA%\DoD Studio`, the Apps entry and its uninstall registry key, the Start-menu shortcut), `identifier` (`com.dodstudio.app`: the WebView2 profile in `%LOCALAPPDATA%\com.dodstudio.app`, which holds the panes' `localStorage`, and the notification app id) and `mainBinaryName` (`dod-studio`, so the shipped exe is `dod-studio.exe` whatever the cargo package is called). A new `productName` makes the next installer install beside the old one instead of upgrading it; a new identifier starts an empty WebView2 profile; a new `mainBinaryName` orphans shortcuts that point at the old exe.

They changed once, from `DoD Tools Studio` / `com.dodtools.studio` / `desktop-studio.exe` (#258). The NSIS hook `studio/src-tauri/windows/installer_hooks.nsh` handles that move: after installing, it copies the old profile's `Local Storage` into the new one and runs the old install's uninstaller silently. It is NSIS only: an MSI install of the old name has to be uninstalled by hand. Rename again only with a hook like it, and with the old identifier added to `form_history.rs`, which deletes the typed text the old profile's browser saved (#2459). The app's own data in `%APPDATA%\dod-studio` (`native::shared::paths::APPDATA_DIR_NAME`) does not depend on any of the three.

A push to `main` also runs `.github/workflows/sync_wiki.yml`, which publishes `docs/wiki/`, with its page per console command, to the GitHub wiki (#493); that is separate from the releases.

## Settled questions

The owner answered these on the standing question list: auto-detect waits until typing the version becomes a pain, an experimental release is cut only when new work has landed on `dev`, or on the branch of a release being tested, since the last one, never in lockstep with a stable release, and the app stays unsigned for now. The reasoning stays below.

**Should the experimental channel's version input auto-detect instead of staying manual?** Not yet.
Right now it asks you to type a version guess every time. It *could* mirror stable's approach — read `dev`'s own `Cargo.toml` major.minor and auto-compute a patch guess the same way (highest existing `v<major>.<minor>.*` tag + 1), making the input optional with that as the default and a manual override still available for a deliberate minor/major signal. The one thing that computation can't know on its own is *intent* — whether the work currently on `dev` is heading toward a patch or a minor/major bump — so it would still occasionally need a manual override, just less often than every single dispatch. Worth doing if the manual entry keeps being a "wait, what number was I on" moment; not worth doing if it rarely comes up. (This would mean editing `release_experimental.yml`, when the owner asks for it.)

**Should a stable release also trigger a matching experimental release, so the experimental channel doesn't fall behind?** No.
Depends on what "falls behind" means at the moment it happens. Right after a stable release, the last experimental build is usually the *same code* (the release branch it was tested from) — so re-cutting an experimental release in that exact window would just republish identical code under a different version string. The real risk isn't "the experimental channel is missing what stable has" (it never is, right after a merge) — it's "`experimental-latest` still points at an *older* prerelease build from before that merge," which could look stale to someone checking the experimental channel even though `dev` the branch has already moved on. So the trigger is: cut a fresh experimental release whenever meaningful new work has landed on `dev` (or on the branch of a release being tested) *since* the last experimental release — not automatically lockstep with every stable cutover, which would frequently be a same-commit no-op.

**Should the installer, the app and the hook DLL be code-signed?** Not now.
None of them is, so Windows SmartScreen and antivirus can warn, most of all about a DLL loaded into another program. Signing needs a certificate, usually from a paid service with an account in the owner's name (SignPath Foundation signs some open source projects free, but whether it would take a tool that loads a DLL into a game is unchecked), and a newly signed file still gets the SmartScreen warning until enough people have run it. So the README's "If Windows warns you" tells players what the warnings mean instead. Look at it again if warnings start costing players. The updater's files are a separate thing: they are signed with the project's minisign key (`TAURI_SIGNING_PRIVATE_KEY` in the release workflows, `plugins.updater.pubkey` in `tauri.conf.json`), and an update without that signature isn't installed.
