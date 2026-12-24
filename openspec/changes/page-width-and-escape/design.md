# Design

## Measurements

From `openspec/research/2026-12-23-screenplay-layout-and-editing.md`, section 2, which was checked against PDFs made by Final
Draft. One letter is a tenth of an inch. The mock-up the owner approved (`manuscript-light.png`) agrees within two letters.

| Paragraph | Letters from the left of the column | Letters per line |
|---|---|---|
| Scene heading, action, centered text, everything not listed | 0 | 61 |
| Character | 20 | 38 |
| Parenthetical | 14 | 26 |
| Dialogue | 10 | 35 |
| Lyric | 10 | 49 |
| Transition | ends 4 letters before the right edge | 16, but a longer one may use the whole line |

## Decisions

### D1. The column is 61 letters wide and stands in the middle
The width is measured in letters of the page's font, so it grows with the text size. The scroll bar stays at the edge of the
window. In the space at both sides the mouse works as if it were at the nearest place in the text: click, drag to select,
drop, wheel, middle button and menu.

### D2. A narrow window gets a narrow look
When 61 letters and a small edge do not fit, the column is as wide as the window, nothing is cut off, and there is no
sideways scrolling. The steps from the left and right shrink, so that dialogue stays readable. There are only these two
looks, so the script is dressed again only when the window passes that point, not at every resize.

### D3. Resizing a wide window costs nothing
As long as the full column fits, no line breaks change, so nothing is laid out again.

### D4. Escape, not F6
Tab will be used for writing (step 7), so it cannot leave the page. Escape is the usual way out of such a field.
- On the page, Escape moves to the controls. In the controls, Escape goes back to the page.
- Something open closes first: a list, a menu, unfinished text of an input method.
- It is told on the screen and in the page's name for screen readers.

### D5. No F keys anywhere
Many keyboards and all Macs use them for brightness, sound and the like. The wider design is corrected: Escape in place of
F6, and Alt+M in place of F10 for the Menu button. This is a rule for every later step.

### D6. Courier Prime ships with the app
The four styles of Courier Prime (SIL Open Font License, may be shipped with a GPL app) are part of the package, with their
license file, and are loaded when the first page is made. The page uses it by default. Every letter is 0.6 of its size
wide, so the column is the same on every system. Nothing is installed on the computer, and nothing is downloaded when the
app runs. If the files are missing, the self-check says so, as for a missing core. Letters that the font lacks come from
the system's fonts, as before. Lines stand 1.5 times the letter size apart, as in the first-pass-screens research.
