# Proposal: version history that writers can see

Status: idea, parked until the core systems work. Needs research before any design or spec.

## Why

Écrit keeps every project under git, so drafts are never lost and a project can live on another
machine or a remote. Git's own words and tools (commit, branch, merge, rebase, conflict) put off
most people who write for a living. If versioning looks like a programmer's tool, writers will
avoid it and lose the safety it gives them.

## What Changes

- **History as a picture.** Drafts appear as nodes on a tree, drawn with the same canvas and habits
  as the story outline, so a writer who can read their outline can read their history.
- **Writers' words.** Working names to test: draft, "try a different version", "bring this
  back", "combine", "send" and "get". Git's terms stay out of the main interface.
- **Remotes, kept simple.** Full push and pull with any git remote (GitHub, GitLab, Codeberg,
  self-hosted), shown as one state in plain words: up to date, changes to send, changes to get.
- **Differences in script terms.** "Scene 12 was cut, Marcus gained 4 lines" before any
  line-by-line comparison.
- **Two versions of the same scene.** A conflict is shown as two readable versions side by side with
  a choice. Conflict markers never reach the script.

## Early findings (2026-12-23, more research still needed)

Full notes and checks: `openspec/research/2026-12-23-local-first-backbone.md`.

- **A map of drafts looks promising.** A 2026 thesis worked with 13 playwrights and built a prototype
  that lays script versions out on a canvas with arrows, labels, colours and tags. Nine of them
  already kept versions by hand as "draft n+1" files. It is an early prototype.
  https://escholarship.org/uc/item/0bk7t3tx
- **A technical branch graph does not.** Ink & Switch call the "railroad track" diagram hard to
  understand, and found that drafts depending on other drafts confused people.
  https://www.inkandswitch.com/upwelling/
- **Writers want privacy while drafting** and dislike being watched. Live co-writing has to be a choice.
  https://www.inkandswitch.com/upwelling/ and https://www.inkandswitch.com/peritext/
- **History should always record and stay out of sight until asked for.** Strikethrough-style markup
  was hard to read.
- **Sending full history can expose deleted text.** Decide what leaves the machine before the first
  "send" feature ships.
- **Git can silently duplicate a scene** when two people move the same one. The app has to combine
  versions itself.

## Research needed first

1. Which writing, design and media tools show version history visually, and what their users say.
2. Studies of non-programmers using version control: what confuses them and what helps.
3. Whether a tree suits writers better than a timeline, a stack of drafts or a calendar.
4. Which words writers already use for drafts, alternates and revisions.
5. Accessibility of tree views: keyboard use, screen readers, and a list equivalent.

## Open Questions

- Should drafts be saved automatically, by hand, or both, and how do the two look different?
- Does a history node cover the whole project, one episode, or one scene?
- How does this sit beside industry revision colours, which are also a kind of version?

## Depends On

The core project format and the outline canvas. Live collaboration is a separate change.
