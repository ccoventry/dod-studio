# docs/wiki

Source for the [GitHub wiki](https://github.com/ccoventry/dod-studio/wiki)
(#355). `.github/workflows/sync_wiki.yml` publishes it on every push to `main`
that touches this folder or the in-game command list, or when it is run by hand
from the Actions tab.

- Each `*.md` here (except this README) becomes the wiki page of the same
  name. `Home.md` is the wiki's front page.
- Each `commands/ds_*.md` becomes that command's page.
- `.github/scripts/build_wiki.py` writes the rest: the **Commands** page (its
  words are in `commands/_index.md`), a page per section, Commands A to Z, the
  sidebar and the footer. Don't add those by hand, and don't rename Commands:
  links point at it.

Build locally to check: `python .github/scripts/build_wiki.py <out-dir>`.

## A command's page

A new `ds_` name needs one new file, `commands/<name>.md`, and no list to edit:
its section is the word after `ds_`, and its place in the lists is its place in
`goldsrc-hooks/ui/Commands.txt`. A renamed one's file is renamed with it, and a
removed one's deleted.

1. `# Title`: what it does in a few words, the same as on Studio's Commands
   page where it's there.
2. One to three sentences on what it does, in plain words. What a player sees,
   not how it's done: no issue numbers, source files or engine functions, which
   go in `docs/dodstudio_commands.md`.
3. A line to copy, in a code block. One longer than 36 characters goes in the
   text as `` `inline code` `` instead, which wraps on a phone.
4. `- **Values:**`, `- **Default:**` (exactly as in
   `goldsrc-hooks/cvar_defaults.tsv`) and `- **Works in:**`, where they apply.
5. `## Good to know` and `## Related`, when there's something to say. Under
   Related, write `` - [`ds_other`](ds_other.md) ``: the build adds its title.

Lists, not tables, which scroll sideways on a phone.
`source-checks/tests/wiki_pages.rs` holds the pages to this: every name has a
page, the defaults match, links lead somewhere and nothing is too wide.
