# Save a script so that nothing can damage it

## Why

The writer never has to save. For that, the app has to write the script file again and again, while cloud services read it, disks
fill up, batteries die and other programs change it, and the file has to be whole at every moment.

## What changes

- A script that is opened is saved by itself: after a short pause, when the window loses focus, on closing and on Ctrl+S.
- After a crash or a power cut the script opens with everything that was typed, and says what was recovered.
- A file that changed elsewhere is taken in with `combine-versions`, and nothing typed here is removed without a word.
- The program from `project-backbone` really saves the script that it opened. This is for our own tests. It is not for real writing: that
  waits for step 8.

## Not in this change

Project folders, drafts, moved and copied folders (`project-folder`). The look of the messages (steps 6 and 7).

## Impact

`crates/ecrit-store` gets the file side. The live project of `project-backbone` saves through it. The plain window gets a line that says
whether everything is saved.
