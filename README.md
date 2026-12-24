<p align="center">
  <img src="public/icon.svg" alt="" width="80" height="80">
</p>

# Écrit

Écrit is a writing program for scripts of every kind. You pick a template, and it takes care of the formatting that kind
of script calls for, whether you're working on a feature film, a graphic novel, a podcast or a stage play.

It's free and open source, and it runs entirely on your own computer. You don't need an account, a license key or a
subscription, and you never have to be online to write.

Écrit is in active development and doesn't have a public release yet. This page describes what it's being built to do,
and the [roadmap](openspec/ROADMAP.md) shows what's finished so far.

## Templates

A template defines the format of a script: the types of line it uses, how each one is laid out on the page and which keys
switch between them. Everything else in Écrit works the same way in every template, so a screenwriter who starts a comic
already knows the program.

| Template | Written for | Planned for |
|---|---|---|
| Screenplay | Film and television | First release |
| Comic script | Comics and graphic novels | First release |
| Podcast | Scripted shows | After the first release |
| Audio play | Radio and audio drama | After the first release |
| Stage play | Theater | After the first release |
| Game script | Games with branching dialogue | Later |

## Writing

Scripts are formatted as you type, on a page that looks like the finished one. The page numbers you see while you write
are the page numbers in the exported PDF, so a script that comes to 110 pages on screen is 110 pages when you send it.

The story map shows the same script from above, as a single line that runs down the page from the opening to the end. Acts
open to show their scenes and scenes open to show their action and dialogue, so you can study the structure of the whole
story and then go straight to one line of it. When you drag a scene to a new place on the map, the script is rearranged
to match. You can also color scenes by storyline, by point of view or by anything else you want to keep track of. In a
comic script, the map shows pages and panels.

## Undo, versions and drafts

Undo has no limit and keeps working after you close the program, so you can still take back a change you made last month.
Écrit can also show you the script as it was after any earlier writing session, and you can name the versions you want to
find again. If you'd like to take the story in another direction, start a new draft and compare the two side by side.

All of that history stays on your computer. Because it contains everything you've ever cut, it's stored apart from the
project folder, and you can send that folder to a producer or a co-writer without sending your deleted scenes along.

## Your files

Écrit saves scripts as [Fountain](https://fountain.io), an open plain-text format that many other writing programs can
read, so your work is never locked inside it. If you're moving from Fade In, export your scripts as Fountain and they'll
open directly. Support for Final Draft's own files is the first addition planned after the release, together with spell
checking.

## Accessibility

Écrit has light and dark themes, text sizes up to 200% and an optional font for dyslexic readers. Every part of it is
designed to work from the keyboard and with a screen reader.

## Platforms

The first release will be for Linux. Windows and macOS versions will follow, and the test suite already runs on all three.

## Development

Écrit is developed by FlintWave using AI coding agents, which write the code and most of the documentation under
FlintWave's direction. The full plan is in the [design document](openspec/changes/first-working-version/design.md).

Bug reports and ideas are welcome as [issues](https://github.com/FlintWave/Ecrit/issues), and
[CONTRIBUTING.md](CONTRIBUTING.md) explains how the project works and how to run the tests.

## License

Écrit is released under the [GNU General Public License v3.0](LICENSE) or later. The script font, Courier Prime, is
included under the [SIL Open Font License 1.1](ecrit/fonts/OFL.txt), and the feather in the icon comes from
[Lucide](https://lucide.dev) under [its own license](public/LICENSE-lucide.txt).
