# Backbone: do the parts talk to each other?

Features wait until every part below is connected in the running program. CI reads this file (`tools/backbone_gate.py`): while the
gate is closed it refuses every branch that is not on the list, and every later step that claims to be done. A part is
connected only with the tests that prove it. How this was found out: `openspec/research/2026-12-24-backbone-gaps.md`. How they are connected: `openspec/changes/archive/2026-12-26-project-backbone/design.md`.

GATE: closed

| Part | State | Proof |
|---|---|---|
| Every edit is a named command to the core, and the page draws the core's answer | connected | `tests/page/test_random.py::test_the_page_and_the_core_never_disagree` |
| Every part hears every change, in the same order, without holding up typing | connected | `tests/program/test_program.py::test_the_list_follows_the_page_and_the_page_follows_the_list`, `tests/test_live.py::test_every_page_and_listener_hears_of_its_own_part`, `tests/test_live.py::test_listeners_wait_until_the_page_is_painted` |
| Slow work runs in the background and is dropped when the script has moved on | connected | `tests/program/test_program.py::test_slow_counting_delays_no_key_and_shows_nothing_old` |
| One command table feeds menus, shortcuts and screen reader names | connected | `tests/program/test_commands.py::test_every_command_does_something`, `tests/test_commands.py::test_nothing_else_makes_menus_buttons_or_keys` |
| The whole project is one live document: title page, plan, scene colors, drafts, one undo | connected | `tests/program/test_documents.py::test_undo_goes_across_script_plan_and_title_also_after_a_restart` |
| The program starts, remembers its settings, tells of every failure and closes in one known order | connected | `tests/program/test_settings.py::test_the_window_comes_back_as_it_was`, `tests/program/test_settings.py::test_a_mistake_is_told_and_noted`, `tests/test_start.py::test_the_order_in_which_things_end` |
| The running program keeps the history and saves every part of the project | missing | |
| One test starts the program, types, saves, closes, opens again, and finds the words | missing | |

## Branches that may be merged while the gate is closed

ALLOW backbone/*
ALLOW chore/*
ALLOW docs/*
ALLOW plan/*
ALLOW fix/*
ALLOW dependabot/*
