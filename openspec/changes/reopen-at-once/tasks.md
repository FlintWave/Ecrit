# Tasks

- [x] 1.1 Closing begins nothing more when its time is over (D1), from a failing test: the disk stops answering, and the history can be opened all the same.
- [x] 1.2 Opening waits for a keeper that is only closing, in the same process and in another one, and is refused at once if somebody may still write (D2, D3), from failing tests with a real second process.
- [x] 1.3 `still_closing` in the binding and in the words of the window, and one second for whoever only looks for changes (D3).
- [x] 1.4 Close Anyway leaves the history (D4).
- [x] 1.5 The whole program, closed and started again while the first is still ending: every kept change is there and goes on being kept. The same after Close Anyway. Both fail without the repair.
- [x] 1.6 `open` in `FORMAT.md`, and `long_ago` says what it needs (D5).
- [x] 1.7 The real program on a really slow disk again, as in "What was found".
- [ ] 1.8 CI is green on three systems, and this change is archived.
