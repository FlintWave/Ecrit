# Desktop check of the typing page (task 5.3), 2026-12-24

## Setup

- Commit ba02786, release core, abi3 wheel. PySide6-Essentials and Qt 6.12.1 from PyPI, Python 3.15.0.
- QEMU 11.1.3 with KVM, 4 CPUs, 4 GB, no host window. Fedora Workstation 45 live (1.4), checksum verified against
  Fedora's signed CHECKSUM. Kernel 7.2.11, GNOME Shell and mutter 51.0 on Wayland, IBus 1.5.35 beta (libpinyin
  1.16.5, anthy 1.5.18, hangul 1.5.5), Orca 51.0, Text Editor 51.0.
- Qt ran on its Wayland backend with Fedora's `QT_IM_MODULES=wayland;ibus`.
- Input went through QEMU's virtual keyboard and tablet. A probe opened the real `TypingTest` window on a
  7-paragraph script and recorded core and page; look tests used `python -m ecrit --typing-test`.
- `ECRIT_STRICT=1`, plus a shorter pass without it. In 1,469 recorded states core and page never differed. No crash,
  drift error or warning was seen.
- "Plain Qt" below means a bare QTextEdit in the same VM, used to tell app faults from Qt or desktop behaviour.

## Problems, most serious first

**1. Middle-click paste goes to the wrong place (app bug).**
Start the typing test. Double-click or Shift+arrow to select the word "clock". Click at the start of "Rain.".
Middle-click at the start of the dialogue line. Result: "clockRain." - the text lands where the keyboard cursor was,
not where the mouse is. With a selection still active, middle-clicking elsewhere
replaces that selection instead. With text selected in Text Editor, it lands at the page's old cursor, for example
the very top of the script. Plain Qt pastes at the mouse.
Likely cause, from reading the code: `insertFromMimeData` edits at `self._selected`, which is not yet updated when
Qt calls it from the mouse release. GNOME 51 turns middle-click paste off for GTK apps, but Qt apps still do it.

**2. Orca mostly does not say the line type when it changes.**
Turn on Orca, start on the scene heading, press Down several times. Only the text is spoken; "Line type: ..." comes
now and then. Orca drops it itself; its debug log says "The new description ('Line type: Dialogue. Press F6 to
leave the page.') is too similar to the old description ('Line type: Character. Press F6 ...')". 24 changes were
dropped this way, against 8 spoken on their own. The fixed F6 sentence makes the descriptions look alike.
Workaround: Where Am I (keypad Enter) speaks the type. It is also spoken when focus enters the page.

**3. Orca is silent after several actions.** Move Up, Move Down, the Undo and Redo buttons, Copy Everything, and Tab
or Shift+Tab on the page say nothing. Ctrl+Z says only "undo", not what was undone. Enter and Shift+Enter say
nothing (Text Editor is also silent on Enter), so a new line and its type are not confirmed.

**4. GNOME's large text is ignored.** With `text-scaling-factor` 2.0 the window text stays at 16 px. Only the window's own "Text size" box works.

**5. At 200% in a half-screen window** (Super+Left on 1920x1080) the size box reads "200", with "%" cut off.

**6. Dark style is not followed.** Only the title bar turns dark. Text stays readable.

**7. Smaller notes.** Arrowing through the closed "Line type" box changes the script at every step. Ctrl+Y does not
redo (Ctrl+Shift+Z does, as is usual on GNOME). Enter after a character name gives another Character line.

## Behaviour that comes from Qt or the desktop, not from Écrit

- Ctrl pressed after a drag has started is ignored: the words move. Plain Qt does the same; Text Editor copies.
  Holding Ctrl before the press copies correctly.
- A drag to another program (Text Editor, or a second Qt app) is a copy unless Shift is pressed during the drag.
- Switching windows during a Korean syllable loses that syllable. Text Editor and plain Qt lose it too.
- Clicking elsewhere during pinyin drops the unfinished text, as in plain Qt.

## Results

| Test | What happened | Result |
|---|---|---|
| Letters, Enter, Shift+Enter, Backspace, Ctrl+Backspace, Delete, joining lines | As expected | Pass |
| Holding a letter and Backspace | Repeats correctly | Pass |
| Undo and redo by keys and buttons | Restored correctly | Pass |
| Spanish dead keys and AltGr; Compose key (set to Right Ctrl), with cancel | As expected, also over a selection | Pass |
| Time per key shown (VM) | 1-5 ms; once 268 ms in the first pinyin run | Noted |
| Pinyin, anthy: finish, undo, redo, Escape, over a selection (finish, cancel) | As expected. Anthy needs Escape twice after conversion | Pass |
| Hangul: the same | As expected; Escape keeps the syllables, as ibus-hangul does (its "Escape turns Hangul off" setting was cleared) | Pass |
| Composing, then click elsewhere | Pinyin and anthy drop it; hangul keeps it in place | Pass (desktop) |
| Composing, then leave the window (calendar, click on other window) and return | Unfinished text dropped, core and page agree | Pass (desktop) |
| Composing Hangul, then F6, Ctrl+Z, Undo, Move Up, Left, Enter, Ctrl+A | Syllable committed first, then the action | Pass |
| Emoji picker (Ctrl+., Ctrl+Shift+E, Super+.), Ctrl+Shift+U | No picker or code entry in Écrit, Text Editor or plain Qt | Not tested |
| Drag inside page: words and paragraphs, move and Ctrl+copy (Ctrl first) | Correct, kinds kept | Pass |
| Drag page to Text Editor: plain, Ctrl | Copied; page unchanged | Pass (copy) |
| Drag page to Text Editor with Shift (move), word and three paragraphs | Left the page exactly once | Pass |
| Drag Text Editor to page: mid-word, line start, two lines | Arrived where dropped, editor kept its text | Pass |
| Drag cancelled with Escape, or dropped on desktop, top bar, window label | Nothing changed | Pass |
| Ctrl+C, X, V both ways; multi-line paste | As expected; pasted lines become Action | Pass |
| Middle-click page to Text Editor | Arrived | Pass |
| Middle-click into the page | Wrong place (problem 1) | Fail |
| Copy or cut, close the app, paste in Text Editor | Text still there, clean exit | Pass |
| Cut and paste a whole scene inside the page | Kinds kept | Pass |
| Orca: entering the page | Name, first line, line type, F6 hint | Pass |
| Orca: letters, words, lines, selecting, Say All, typing echo | Text read correctly (letters echo twice, also in Text Editor) | Pass |
| Orca: line type changes | Mostly silent (problem 2) | Fail |
| Orca: Enter, undo, Tab, buttons | Silent or vague (problem 3) | Fail |
| Orca: F6, type box, size box, button names, "typing has stopped" message | Spoken | Pass |
| Look: 100% and 200% in the default window; type list | Readable, nothing cut off | Pass |
| Look: 200% half screen; GNOME large text; dark style | Problems 4 to 6 | Fail |

## Not tested

- Emoji picker and Ctrl+Shift+U (could not be opened in any app here).
- What Orca says during input-method composition, braille, and actual sound.
- The right-click menu. KDE, X11 sessions, touchpads, real hardware, fractional scaling, high contrast.
- A real core failure: the "stopped" message was triggered by calling the window's `_stop()`, so only its text,
  announcement, look and buttons were checked, not the read-only page.
- Alt+Tab while the pinyin candidate list was open did not switch windows; not compared with another app.

## Recheck of 672ece5

Same setup (release core rebuilt from 672ece5, fresh live VM). Both fixes hold on the real desktop; no new problem
found. Core and page never differed, and no drift error or app warning appeared.

| Test | What happened | Result |
|---|---|---|
| Middle click, original steps and selection before or after the click, strict and not | Pasted at the mouse; selected words stayed; Ctrl+Z took back the paste alone | Pass |
| Words and several lines from Text Editor (primary paste turned on in GNOME) | At the mouse; several lines split into paragraphs; Ctrl+Z took back the paste alone | Pass |
| Whole paragraph selected in the page (strict) | Words only, as designed for this button: joins the line, or takes an empty line's type | Pass |
| Middle click elsewhere while composing pinyin, strict and not | Unfinished text dropped (as on a plain click); nothing written lost or moved | Pass |
| The same with hangul | Syllable finished where it was begun, then pasted at the mouse; Ctrl+Z took the paste only | Pass |
| Orca, six line types down and up | Type spoken at all 12 changes; none dropped (last time 24 dropped, 8 spoken) | Pass |
| Orca entering the page | "Script page, F6 to leave", "text", the first line, "Scene Heading" | Pass |
| Ctrl+Y and Ctrl+Shift+Z | Both redo | Pass |
| Typing after a click, drag move and Ctrl-copy inside the page | As before | Pass |
| Composition over a selection (finish, Escape), click elsewhere while composing | As before for pinyin and hangul | Pass |

Orca's log still shows 9 "too similar" drops, all for the key-timing label under the page, none for the line type.
One non-strict undo check with Text Editor words read as wrong once; three repeats were correct, and the failing
run did not record the text, so it was most likely a fault of the test script.
Afterwards the same action was repeated 64,720 times offscreen in the same mode, and every undo was right.
Not rechecked: the other findings (problems 3 to 7).

## The page column, 394ba87
Same setup, release core, fresh live VM, `ECRIT_STRICT=1`; QEMU's plain VGA was used so screenshots show the pointer.
Core and page never differed (488 states in the last run's history), no drift error, nothing lost or doubled.

**Problems**

1. **A drag that enters the page over the scroll bar is refused beside the column (new).** Tile the window left, Text
   Editor right. Drag a word from Text Editor straight left, across the scroll bar, into the empty space right of a
   line: no drop, the word does not arrive. Same for a selection dragged from the page out to Text Editor and back.
   Passing over the text first, or entering from above, works. The page ignores `DragEnter` over its scroll bar, and
   Qt then sends it nothing more while the drag stays in the margin or on the bar.
2. **One Escape during a Korean syllable also leaves the page.** With ibus-hangul's own settings, compose "한글" and
   press Escape once: the engine commits 글 and passes Escape on, and the focus is in "Line type". Pinyin is right.
3. **The cursor's line can go out of view.** (a) Put the cursor on the last visible line, make the window shorter, or
   narrow it to 760 px so the footer wraps: the line is hidden until the next key. (b) Set Text size to 200% with the
   cursor mid-screen or lower: the scroll position does not move. Probably older than this change.
4. At 200% in half a screen the size box still reads "200", with "%" cut off.

| Test | What happened | Result |
|---|---|---|
| Empty space: click, double, triple, selecting in and out, middle-click, right-click menu and Paste | As at the nearest end of the line; menu Paste goes to the cursor, as usual | Pass |
| Wheel and two-finger touchpad scroll (virtual device), over margins, text, bar; select and hold below page | Same everywhere, scrolls on | Pass |
| Pointer: I-beam in margins and text, arrow on the scroll bar | As said | Pass |
| Drags into the margins: move, Ctrl-copy, from Text Editor, out of the window and back, Escape, Shift-move out | Correct, one undo each, no drop mark left (except problem 1) | Fail (1) |
| Edge drag slow and fast, wavering at the threshold, tile, maximize and back | One switch each way (about 646 and 669 px), no flicker, no cut words; narrowest window 551 px | Pass |
| Escape page and controls, open type list, held key, pinyin (also over a selection) | As said | Pass |
| Escape during hangul | Problem 2 | Fail |
| Pinyin candidate list | At the text | Pass |
| Orca: entering, Escape both ways | "Script page, Escape to leave", line, type; "Line type, ..., combo box" | Pass |
| 200% maximized and half screen: wrapping and words | Clean; problems 3b and 4 | Fail |
