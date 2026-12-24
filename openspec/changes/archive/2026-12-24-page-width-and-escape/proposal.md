# Page width and Escape

## Why

The owner tried the typing test on 2026-12-24. Typing felt right. Two things did not:

- Dialogue ran far too wide and everything hung to the left, because the text is as wide as the window.
- F6, the way out of the page, only typed letters on his keyboard. Its F keys belong to other things, as on a Mac.

## What changes

- The page gets the width of a real script page and stands in the middle of the window.
- The script font, Courier Prime, comes with the app. Without it a computer may offer a font whose letters differ in
  width, and then no measurement holds. GitHub's macOS and Windows machines did.
- Escape leaves the page and comes back to it. No part of Écrit uses an F key.

## Impact

`ecrit/ui/page/`, `ecrit/app/typing_test.py` and their tests. The core does not change. Page breaks, paper
size and the choice of other fonts come with their own steps (5 to 7).
