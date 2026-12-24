# Research: story node graph

Gathered 2026-12-23, then checked by a second reviewer who tried to disprove it. Where a claim was corrected, the reviewer's note replaces it. Paths under `/tmp` were temporary.

## Answer

No, this is not new. Causality, sold since about 2017, already has a story whiteboard with setup and payoff lines, and moving things there moves the script. Scrite shows scenes as cards joined by automatic arrows, WriterDuet lets you link scene cards, and Final Draft has flow lines. Tascript added a scene map with plot-point lines to a Mac Fountain app in October 2026. Do not advertise it as a first.

There is still an opening. The deepest of these tools draws complaints that it is confusing, and I found none pairing a very simple map with an equal list view, plain Fountain files and comics pages.

The simplest version is a Story Map that is never blank. The writer's scenes are already there as cards, in script order, wrapping like lines of text, so it only scrolls up and down. Moving a card moves the scene. The writer adds one thing: "this scene sets up that one." Lines appear only for the card you click, because showing them all quickly becomes a tangle. A list view holds the same information.

Leave out free arranging, zooming, storyline lanes and line types at first. Try it with a few non-technical writers before adding more.

## Proposal

STORY MAP: FIRST VERSION

One sentence for the writer: "Your scenes, in order, and what each one sets up."

1. WHAT APPEARS THE FIRST TIME
- The writer clicks Map beside Script. Their scenes are already there as cards. Nothing is set up, imported or generated.
- One plain line sits above the cards until dismissed or until the first link is made: "Click a scene, then Connect, to show that it sets up a later one."
- A new script shows one card, "Scene 1", and an Add Scene button. Help has "Open an example map". There are no beat-sheet templates by default.

2. WHAT IS AUTOMATIC
- One card per scene heading: scene number, short heading, and an optional one-line summary.
- Cards run left to right and wrap, like text. Each act starts a new row with its name and scene count. Without acts, there is one run of cards.
- Order is shown by position and number, so no order lines are drawn.
- Typing, renaming, cutting or moving a scene in the script updates the map. Changes made in the map appear in the script.
- Two sizes: Compact (number and heading) and With Summaries. Text is never under 14 pixels, and card sizes follow the text-size setting.

3. WHAT A CONNECTION MEANS
- One kind only: "Scene 12 sets up Scene 41." Seen from the other end: "Scene 41 is set up by Scene 12."
- It covers a planted object, a promise, a cause or a question answered later. An optional short note says what: "the gun in the drawer".
- It follows page order, not story time, so flashbacks work: the audience sees the setup before the payoff.
- If the payoff ends up earlier than its setup, both cards say "Now comes before its setup". It is a quiet note the writer can dismiss.
- Scenes with no links are never marked as faulty.

4. WHAT THE WRITER CAN DO
- Click: select a card. Its links and linked cards show, and everything else stays quiet.
- Double-click or Return: go to that scene in the script.
- Drag a card: move the scene. Dragging never connects anything. Move Earlier and Move Later do the same from the menu.
- Connect: click Connect, then click the other card, or type part of its name in a list. Selecting two cards and choosing Connect also works, as in Apple's Freeform.
- Edit the summary on the card.
- Delete a scene: if it has links, the message says what is affected, for example "Scene 12 sets up Scenes 41 and 58." One undo restores the scene and its links.
- Show All Links: a temporary menu choice.
- Ideas shelf: a plain strip of loose cards not yet in the script. Dragging one in, or choosing Add to Script, creates a scene heading with the idea as its summary.

5. HOW IT DIFFERS FROM A CORKBOARD
A corkboard shows what comes next. The map also answers "what does this scene depend on?" and "what breaks if I cut it?" Without links it works as an ordinary corkboard, so nobody is punished for ignoring the new part.

6. LIST VIEW, SAME DATA
- A Map / List switch at the top, shown as a filled segmented control.
- Columns: Scene, Summary, Sets Up, Set Up By. Acts are collapsible headings.
- Every map action works here: reorder, connect, edit and delete. The app remembers which view the writer prefers.
- This is the main screen reader route. It must ship in the same release as the map.

7. KEYBOARD AND SCREEN READER
- Arrow keys move between cards, Return opens the scene, and Tab reaches the toolbar and the selected scene's links.
- A card reads as: "Scene 12, Rooftop, night. Act 1. Sets up Scenes 41 and 58. Set up by Scene 4."
- State is always given in words as well as colour. Movement animation respects Reduce Motion.
- Test with VoiceOver on a Mac and Orca on Linux before release.

8. COMICS
- Cards are pages, laid out in facing pairs as the reader will hold the book. A project setting says whether page 1 is on the right or the left.
- Panels are a numbered list inside the page card, shown in With Summaries size. They are not separate nodes.
- A link joins two pages, with the panel number in the note if it matters.
- Each right-hand page is labelled "page turn after this", so the writer can check a reveal lands after the turn. If setup and payoff share a spread, the card only says "same spread".
- This depends on how pages and panels are stored, which the backbone research left open. Ship screenplay first if that is not settled.

9. HOW IT SITS ON THE BACKBONE
- The map holds no copy of the story. It draws from the one project document and changes it only through named commands: move scene, add scene, edit summary, add link, remove link, edit link note, add idea, turn idea into scene.
- A link stores two permanent scene IDs, a note and its own ID. A scene's ID is the ID of its heading paragraph.
- If a heading is removed but its text stays, the links move to the scene that now holds the text.
- Acts are Fountain sections and summaries are Fountain synopses. Only links and ideas go in the side file. If that file is lost, the script and the map's cards remain and only the links are gone.
- The map never replaces the script. The old Generate Script button must not come back.
- Reserve links and ideas in the document format from the start. Build the screen after the editor, saving and undo are solid.
- Try ordinary Qt widgets for cards first. Use a drawing canvas only if that fails on speed or appearance. No general node-editor library is needed, because their sockets and wires are what beginners struggle with.

10. FIRST VERSION OR LATER
First version: automatic cards, wrap layout, two sizes, move by drag or menu, one kind of link, lines for the selected card, Show All Links, order note, deletion message, ideas shelf, List view, keyboard and screen reader support.
Later, only if writers ask: storyline colours or filters, folding acts, filter by character, map export, comics panel-level links.
Left out on purpose: free placement, free zoom, lanes, several line types, line colours, beat templates and plot-hole counts.

11. CHECKS BEFORE BUILDING MORE
- Show a clickable mock-up to 5 to 8 writers who do not use technical software, without explaining it. Ask them to find a scene, move one, say that one scene sets up another, and say what would be affected by cutting a scene.
- Continue if most finish all four without help and can say in their own words what a line means.
- If they can move cards but do not understand or want links, ship it as a card view and keep links as a plain list beside the scene.
- Automated checks: moving a card then typing in the script undoes in two steps; deleting a linked scene then undoing restores its links; every map action can be done from the List by keyboard alone; 300 scenes open and scroll with no visible wait on a laptop.

## Findings

### G1 (confirmed): The owner's belief is wrong. Causality is a real node graph of story beats, tied both ways to a formatted script, with setup/payoff lines and warnings when the order breaks.

Docs for version 4.0: 'Rearranging the Whiteboard literally rearranges the script, and rearranging the script rearranges the whiteboard.' Dependencies page: a connection means two beats 'must happen in a certain order', drawn as an arrow, with an error if reversed. The download page lists Mac, Windows and Linux builds, version 4.1.13. The vendor also names graphic novels as a use. It was discussed on DVXuser in October 2017.

Source: https://caudocs.hollywoodcamerawork.com/quick-start/basic-concepts.html ; https://caudocs.hollywoodcamerawork.com/whiteboard/dependencies.html ; https://www.hollywoodcamerawork.com/causality-download.html ; https://www.dvxuser.com/threads/causality-story-sequencer-from-hollywoodcamerawork.362288/latest

For the design: Drop any 'no one else does this' claim. Compete on simplicity, open files, comics and accessibility.

### G2 (corrected): Causality's independent reviews are mixed, and the complaints are about complexity.

Literature & Latte forum thread (Dec 2025 to Jan 2026). A self-described working screenwriter: 'counter-intuitive and arcane'. Another user: 'I got lost in the complexity... I found groups and lanes to be confusing'. A regular user since version 2 calls it 'quite good although you do need to learn how to use it'. A favourable 2019 blog review says 'You'll spend the first few hours lost'. Vendor testimonials are glowing but are marketing.

Source: https://forum.literatureandlatte.com/t/is-anyone-using-causality-story-sequencer-for-writing-a-novel/152540 ; https://www.invisiblethemepark.com/?p=4101

For the design: Keep to words writers already use: scene, act, page. No beats, snippets, groups, blocks or lanes in the first version.

Reviewer: The quotes are real, but important context is missing. The 'lost in the complexity' and 'groups and lanes' complaints come from one prose writer, who says the tool is built for screenwriters rather than novelists. Three weeks earlier the same person was 'super impressed' and called its cause-and-effect tracking 'bullet proof'. Only the 'arcane' comment is from a working screenwriter. This is three users in one thread, not reviews from this product's audience.

### G3 (corrected): Tascript is the closest match to this product's audience: a Fountain app for Mac and iPad with a story map.

App Store notes, version 1.2 (17 Oct 2026): 'lay out each episode as a map of scenes, with paths, cross-cuts and mood'. Version 2.0 (22 Oct 2026): 'plot points with lines in and out, a count of plot holes and loose ends'. Price $4.99, too few ratings to display. Whether map edits reorder the script, and whether it stores plain Fountain files, is unconfirmed.

Source: https://apps.apple.com/us/app/tascript/id6762213529

For the design: Someone should try this app hands-on before the map design is frozen. It is Apple-only, so Linux support remains a difference.

Reviewer: The App Store history dates differ. The scene-map note is under 1.2.1 (Oct 20), and version 1.2 (Oct 17) only mentions file loading. The plot-point lines are under 2.1 (Nov 3), and version 2.0 (Oct 22) says only 'bug fixes'. It also runs on iPhone and has a free-form idea canvas. The advice to try it hands-on stands.

### G4 (confirmed): Scrite already does the automatic part: scenes are cards on a canvas, joined by arrows that follow the script order.

Its guide says the arrows update as scenes are re-sequenced on the timeline and that the structure tab is the 'founding reason' for the project. Placing a card is free, but order is set on a separate timeline strip. An optional 'beat-board-layout' places cards automatically, one act per row, and stops hand-moving. The source is GPLv3 and mostly C++, and the repository was pushed to on 23 Dec 2026. I found almost no independent reviews. User-drawn meaning links between scenes were not found in the pages I read.

Source: https://www.scrite.io/using-the-structure-tab/ ; https://www.scrite.io/advanced-structuring-tools/ ; https://raw.githubusercontent.com/teriflix/scrite/master/LICENSE.txt

For the design: Automatic scene cards are proven in a Qt app. Use its locked layout as the only layout, and avoid needing a second strip to set the order. Do not copy its code without a licence decision.

### G5 (confirmed): WriterDuet has linkable scene cards, but its map does not control order and the link carries no meaning.

Help page (updated 7 July 2025): each scene becomes a card, cards can be linked to 'create relationships', and moving a card in Mind Map 'does not change the order of content in the script'. In its separate Cards view, reordering does change the script. Linking is done by holding a card over another until both fade. I found no user reviews of the Mind Map itself.

Source: https://www.writerduet.com/article/212-mind-map ; https://www.writerduet.com/article/211-cards-mode

For the design: One rule only: a card's place is its place in the script. Two similar card screens with opposite rules would confuse people.

### G6 (confirmed): Final Draft's Beat Board has flow lines, but beats are separate notes that get copied into the script.

The version 13 manual says Send to Script 'copies the contents' of beats, and after a drag to the page 'the Beat will remain on the Beat Board'. Flow lines have four arrow styles and colours but no defined meaning. Dropping one beat on another connects them, and a preference exists to turn that off. No independent criticism of flow lines was found.

Source: https://www.finaldraft.com/downloads/manuals/fd13-user-guide-mac-exported.pdf ; https://blog.finaldraft.com/connectivity-in-storytelling-and-flow-lines (5 Sept 2025)

For the design: Dragging must only ever mean 'move'. Connecting must be a separate, deliberate action.

### G7 (confirmed): The other tools fall into four groups: linked cards without lines, order rules on a timeline, loose boards with no script, and game tools.

Arc Studio: beats linked to script sections, no lines between beats found in its Plot Board guide. Plottr: no connecting lines found. Scrivener: freeform corkboard without lines, separate from binder order until you press Commit. Aeon Timeline: dependencies shown green or red, two-way sync with Scrivener. Scapple and Milanote: free boards, no script found. articy:draft: imports a Final Draft script 'directly as a sequence of nodes'. Arcweave: node boards for games. Twine: passages and links for interactive fiction. Celtx Gem: story map whose nodes open a script editor, aimed at games (seen in search results only; page blocked). The StoryLine plugin for Obsidian tracks setup/payoff scenes and warns about unresolved ones. Beat by Joao Lutz (June 2026): free offline Mac node canvas for story ideas. Highland, Prewrite and StudioBinder: no node graph found in searches; unconfirmed.

Source: https://help.arcstudiopro.com/guides/the-plot-board ; https://www.literatureandlatte.com/blog/how-to-use-scriveners-freeform-corkboard ; https://www.aeontimeline.com/guides/manage-dependencies-and-event-order ; https://www.articy.com/help/adx/Exports_ImportFinalDraft.html ; https://raw.githubusercontent.com/PixeroJan/obsidian-storyline/main/README.md ; https://www.newsshooter.com/?p=309750

For the design: Every separate idea already exists somewhere. The value here is the combination and how little there is to learn.

### G8 (unverified): What may be new is narrow: a combination I did not find in any one tool.

Not found together: (a) links tied to permanent scene identities in a folder of plain Fountain files, (b) an equal list view of the same links that works by keyboard and screen reader, (c) comics pages as cards with a page-turn cue, (d) free software running fully on both Mac and Linux. This is absence of evidence from about 25 searches, not proof. I did not install any competitor.

Source: Synthesis of G1 to G7

For the design: A safe public line would be 'a story map you can understand in a minute', without claiming to be first.

Reviewer: A claim that something does not exist cannot be confirmed by search, and two more searches of mine settled nothing. Part (d) taken alone is not new: Scrite is GPLv3 and already puts scenes on a canvas.

### G9 (corrected): In the closest study with amateur writers, a node graph helped some people think but was clearly harder to use, and one of eight could not use it at all.

University of Sydney, Sussex and Monash (July 2025, 8 participants, a graph for chaining AI steps, so an indirect match). P4: 'I was unable to use the graph system.' P7: 'Too much of cross intersection can make it very confusing.' P6: 'difficult to connect nodes on horizontal scale that were far away'. P8, on a laptop: hard to connect 'without zooming out a lot'. P2: connecting nodes 'helped me understand what I was thinking'.

Source: https://arxiv.org/pdf/2507.08260

For the design: Never require dragging a line across the screen, keep the whole story visible on a laptop, and always offer a list for the people a graph does not suit.

Reviewer: The quotes are exact, but the finding leaves out the paper's key result. Without P4, the authors say, the graph 'outperforms the conversational system on every metric except ease of use' (satisfaction 4.00 against 3.57, not statistically significant). The study compared a graph with an AI chat, not with a list or cards. It shows a learning cost, and also real benefit for the other seven.

### G10 (confirmed): Writers differ in whether visual maps match how they think.

UIST 2025 study (12 participants, then 8 creative writers). All twelve in the first study used the visuals to confirm intuitions, but P8 said 'for me, it's like really not' and P7 said learning the tool 'added this extra layer where I wasn't engaging with the text'. W4 wanted the connections shown within the timeline instead of in a separate view.

Source: https://arxiv.org/pdf/2410.07486 (v2, 31 July 2025)

For the design: The map stays optional and out of the way. Show links on top of the story in order, which is what W4 asked for, rather than as a separate relationship diagram.

### G11 (confirmed): An empty workspace overwhelms newcomers to node tools.

The InstructPipe paper says building 'within a completely empty workspace' can 'easily overwhelm users', citing earlier work. A separate physiotherapy-teaching study found that completing partly built concept maps beat studying finished ones, which is only loosely related. I found no direct test with writers.

Source: https://arxiv.org/pdf/2312.09672 ; https://pmc.ncbi.nlm.nih.gov/articles/PMC5709960

For the design: The map is built from the script and is never blank. The writer adds to something already there.

### G12 (corrected): Crossing lines are the main readability problem, and in my test they pile up fast.

Purchase (1997) found reducing crossings 'by far the most important aesthetic' for understanding a graph. My scratch test placed 60 scenes in script order with random links. Drawing every line gave a median of 9 crossings at 14 links, 29 at 25 links and 79 at 40 links. Drawing only the selected scene's three links gave none. The rendered picture with 15 links at once is hard to read; the selected-only picture is clear.

Source: https://link.springer.com/content/pdf/10.1007/3-540-63938-1_67.pdf ; /tmp/claude-1000/s/298517898425/scratchpad/graph/proto/map.py, all.png, sel.png

For the design: Draw lines only for the selected card. Offer 'Show All Links' as a temporary menu choice.

Reviewer: The Purchase quote and the 9, 29 and 79 crossing counts reproduce. The 'selected scene gives none' result is not a measurement: the script skips any two lines that share a card, so lines from one card always score zero (I confirmed this over 500 random trials). The two pictures are also not a fair pair, because 'all' draws lines over the text and 'selected' draws them behind the cards. In the wrapped layout each line runs behind about two unrelated cards. The links were random, not taken from a real script.

### G13 (corrected): A whole feature script fits on a 13-inch laptop with readable text if cards wrap like lines of text.

My layout test assumed a 1440 by 900 window with a 220-point sidebar and 14-pixel text. Sixty scenes as compact cards took 85% of one screen, 90 took 1.1 screens and 120 took 1.3. With summaries showing, 60 scenes took 1.8 screens. Full redraw took a median 1.8 ms for 60 cards and 3.8 ms for 300, measured off-screen on this desktop, not on a laptop or Retina display.

Source: /tmp/claude-1000/s/298517898425/scratchpad/graph/proto/map.py and full.png

For the design: No free zoom, no sideways panning and no mini-map are needed. The map scrolls one way, like the script.

Reviewer: The numbers reproduce, but only at 100% text, with 14-pixel headings, no right-hand panel, and no allowance for the Mac menu bar or Dock. For 60 compact cards at the same settings, 150% text takes 1.5 screens and 200% takes 2.4. With summaries, 200% takes 8.1. With the Mac proposal's side panel open and my allowance for the menu bar and Dock, 200% compact takes 4.0. 'A whole feature fits' fails for the people who need larger text.

### G14 (confirmed): Free arrangement costs writers time and creates a second, conflicting order.

Emily Short on Twine (2017): 'A really large portion of my time' goes to 'dragging boxes around'. Scrivener's own guide says that when freeform order is committed the program 'has to guess'. Causality added 'Go Left' and 'Go Right' commands because long connections 'can mean a lot of panning', and advises no more than 3 or 4 lanes.

Source: https://emshort.blog/2017/06/13/twine-gardening/ ; https://www.literatureandlatte.com/blog/how-to-use-scriveners-freeform-corkboard ; https://caudocs.hollywoodcamerawork.com/quick-start/best-practices.html

For the design: The app lays out the cards. Loose ideas live on a simple shelf until they become scenes.

### G15 (confirmed): Mac users already have a familiar way to connect two things without dragging.

Apple's Freeform guide: select two items, then Control-click and choose Add Connection Line, or choose Insert > Connection Line. Apple's design guidance says to offer alternatives to drag and drop and to let people undo it. WCAG 2.2 criterion 2.5.7 (level AA) requires a non-dragging way to do any dragging action.

Source: https://support.apple.com/guide/freeform/frfm1e6c3d3e/mac ; https://developer.apple.com/design/human-interface-guidelines/drag-and-drop ; https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html

For the design: Connect by a button or menu command, then a click or a pick from a list. Every drag has a menu equivalent.

### G16 (corrected): Qt's drawing canvas is invisible to screen readers unless we do extra work, while Qt's standard list is exposed.

My test on PySide6 6.12.1: a QGraphicsView holding 10 items reported one unnamed child and none of the items. A QTreeWidget with the same data reported every row and cell with its text. This was run off-screen on Linux. VoiceOver and Orca were not tested.

Source: /tmp/claude-1000/s/298517898425/scratchpad/graph/proto/acc.py

For the design: Ship the list view in the same release as the map. Because the layout needs no zoom or panning, first try building the cards from ordinary Qt widgets, which should be reachable by keyboard and screen reader; that is untested.

Reviewer: The test reproduces. The suggested fix does not hold as written: a plain QWidget card reports role Client and a QFrame card reports Border, and Qt's v6.12.0 Mac source ignores both. The card would not be read as one item. Cards need a button-like widget or custom accessibility code.

### G17 (confirmed): Writers already share a simple idea of what a connection means: one thing leads to another.

Trey Parker and Matt Stone's widely repeated advice is to join beats with 'therefore' or 'but' and avoid 'and then'. Causality, Aeon Timeline and StoryLine all tie links to setups, payoffs or required order.

Source: https://perell.com/note/but-therefore-rule/ (read in search results only) ; https://caudocs.hollywoodcamerawork.com/whiteboard/dependencies.html

For the design: One connection type with one plain meaning: 'sets up'. The other end reads 'set up by'.

### G18 (confirmed): Fountain can already hold act names and card summaries in the script file itself.

The Fountain syntax page defines sections (# ACT I) and synopses, lines starting with =, as 'optional blocks of text to describe a Section or scene'. Both are left out of the printed script. It defines no links between scenes.

Source: https://fountain.io/syntax/

For the design: Store acts and summaries in the Fountain file so other apps see them. Store only links and loose ideas in the project's side file.

### G19 (confirmed): Comics writers plan by facing pages and page turns, which screenplay maps ignore.

A graphic novelist and comics coach describes placing suspense at the bottom right of a spread and the reveal on the first panel after the turn, and advises writers to plan page turns in the script. My searches for comics planning tools returned mostly promotional roundups, so comics-specific competitors are poorly covered.

Source: https://woodmanmaynard.substack.com/p/page-turns-crafting-suspense-in-comics

For the design: For comics, the card is a page, shown in facing pairs. Panels are a numbered list inside the page, never separate nodes.

### G20 (corrected): This map should not double as the picture of draft history that the parked proposal suggests.

The parked proposal wants drafts 'drawn with the same canvas and habits as the story outline'. The earlier research records that Ink & Switch found branch diagrams hard to understand. In this map, position means script order and a line means 'sets up'. Neither meaning fits drafts.

Source: openspec/changes/visual-version-history/proposal.md ; https://www.inkandswitch.com/upwelling/

For the design: Design draft history separately. Reusing the same picture for a different meaning would undo what the writer just learned.

Reviewer: The Upwelling quote is right, and using one picture for two meanings is a fair worry. The finding leaves out contrary evidence in the same project files: the 2026 thesis on playwrights built a canvas of script versions with arrows and labels, and the parked proposal calls that promising. The evidence rules out copying the story map's meaning. It does not rule out a visual history.

## Questions for the owner

- The simplest version keeps scene cards in script order and shows lines only for the scene you click. You could not drag cards anywhere you like, as on a whiteboard. Is that still the node graph you want to introduce, or is free arranging essential to you? I recommend starting without it.
- Can you find 5 to 8 writers who are not technical, ideally Mac users and at least one who writes comics, to try a mock-up before this is built? Their reaction decides whether the links ship as a map or only as a list.

## Reviewer's case against (mac, graph)

GIT REALLY SHOULD BE EVERYTHING (best case)
- Writers already buy this idea. Arc Studio, a screenwriting app, sells 'Branch & Merge' as 'one of the most powerful and unique features': a Main Draft, a Branch Copy, a side-by-side view, and approval of each change before merging (https://help.arcstudiopro.com/guides/branch-and-merge/). That is almost exactly the owner's menu.
- Speed is no objection. I committed a 141 KB script 600 times: 2.3 ms median, 3.7 ms worst. The history was 24 MB loose and 1.1 MB in 29 files after git tidied it. This was a RAM disk on a desktop, so real disks will be slower.
- One well-known open store beats three home-made ones (undo log, recovery log, versions). Other tools can still read it if this app disappears. That fits local-first and the owner's rule to use existing open-source tools before writing code.
- The cloud-folder danger is about where the git store sits. It can live outside the project folder.

Where that case fails:
- Undo needs every keystroke and the cursor position. Git records whole saved files.
- The project's earlier tests showed git silently leaving a scene in the script twice when both sides move it.
- Git merges the script and its ID file separately, so they can disagree.
- Git's own FAQ says never to sync any part of a repository through a cloud service.
- The words matter. An Arc Studio user called 'alternates and branch copies' 'developer-speak' and said co-writers were 'so intimidated' they went back to Final Draft.

Fair reading: git is a good hidden store for saved versions and later exchange. It should not handle undo, crash recovery or combining scripts. The Mac track is too dismissive on versions and right about the rest.

AGAINST THE GRAPH VERDICT
- The owner asked for a node graph as the one new thing. The proposal hides the lines until a card is clicked and removes free placement, zoom and order lines. Until someone adds links it is a corkboard. Highland already ships Card View, which it describes as 'your actual script', to the same Mac audience. The one distinctive feature would be the least visible.
- The evidence for going this small is weaker than it looks. The 'zero crossings' result is built into the test. The main complaint about Causality came from a prose writer who said the tool suits screenwriters, and who had praised its cause-and-effect tracking. In the graph study, everyone except one person rated the graph above the AI chat on all measures but ease of use.
- Final Draft, WriterDuet, Scrite, Causality and Tascript all show lines or links. That is some sign writers want to see them.
- A fairer test would show writers two mock-ups: this one, and one where links stay faintly visible.

AGAINST THE MAC VERDICT
- 'Native outside, our own inside' can still feel wrong. Text fields, right-click menus, spelling and selection are where writers spend their time, and those stay Qt's.
- Staying on Xcode 16 to avoid glass goes against Qt's own advice and only delays the change.
- Requiring a real Mac test for every stage could stall a project whose owner has only Linux. A lighter rule would be a monthly check by one Mac-using writer.
- The five stages may themselves be the complexity. A simpler app has one writing window, one map and an Export command.

## Problems found in the proposals

- The two proposals describe different Outline screens. Mac has zoom buttons, Fit, pinch, two-finger panning and lines between scenes in order. Graph rules out zoom, sideways panning and order lines. One must be chosen before design starts.
- Clicking a card would make the cards jump. The Mac proposal opens the right panel when a card is selected, which takes about 300 points. In my layout check that cuts the map from 7 columns to 5, so the cards rearrange under the pointer, possibly in the middle of a double-click. The panel must slide over the map or stay closed.
- The scene list appears twice. The Mac layout always shows a scene list on the left, and the Graph proposal adds a Map / List switch in the middle. Choosing List puts two scene lists side by side.
- Too many switches for 'the simplest possible layout': a five-part stage control, a Map / List switch, Compact / With Summaries, a list button, a panel button, and a panel with three choices. Apple also advises a tab view, not a segmented control, for switching views in the main window area.
- Names and first-run messages conflict. Mac says 'Outline' and 'This is your script, seen from above. Drag a scene to move it.' Graph says 'Map' beside 'Script' and 'Click a scene, then Connect.' Writers need one name and one sentence.
- The Mac map offers act breaks, notes, transitions and a Thread field. The Graph proposal has only scenes, acts, summaries and an ideas shelf, and leaves storylines for later. It is unclear what happens to a note or a transition on the map.
- The Graph proposal may not be what the owner asked for. He wants to introduce a node graph, and this shows no connections at first glance. The proposal does ask him about free arrangement. It should also ask whether lines should be visible by default.
- The Mac sketches break their own finding M3 by placing '+ Add Scene' and '+ New Document' at the bottom of the left list, where Apple says not to put important actions.
- 'Solid purple' for the current stage only works in the dark theme. The light theme's accent is orange-brown, and the proposal follows the system theme, so Mac users in light mode would see orange. White text on the dark theme's purple is 3.23:1 and fails the owner's contrast rule. Both themes need a named fill colour with a checked text colour.
- Owner's rule missed: every interface must offer a font choice in settings, sans and serif, plus an optional dyslexia-friendly font. Neither proposal includes it. Mac keeps serif type and offers only Text Size, and all its measurements used one serif font.
- Owner's rule at risk: body text should be 16 to 18 px or more. The map's main text, the scene heading, is 14 px in Compact, and the claim that a whole script fits one screen depends on that size.
- Large text needs its own map plan. At 200%, 60 compact cards take 2.4 screens, or 8.1 with summaries, before allowing for a side panel. The promise of seeing the whole story at once does not hold there.
- The List is called the main screen reader route, but Qt's Mac code hides off-screen rows from VoiceOver (QTBUG-135845, unresolved). A long scene list could be partly unreachable. This needs an early test on a real Mac.
- Building cards from ordinary widgets is not automatically accessible. Plain QWidget and QFrame cards are skipped by Qt's Mac accessibility code. The design should require button-like cards or custom accessibility work.
- The Versions menu has near-duplicates: 'Save Version' in File, and 'Name This Version', 'Try a Different Version' and 'Make This the Main Version' in Versions. Drafts and saved moments are both called 'version'. Use two words, for example 'draft' and 'saved version'.
- The owner asked to merge a chosen version back. 'Make This the Main Version' only replaces the whole script. Nothing covers bringing back selected scenes, what happens to the old main version, or edits made in the main script meanwhile.
- The Mac proposal cites Apple's File > Revert To as its model, then leaves Revert To out of the File menu.
- The owner suggested a default of 50 or 100 undos with a slider. Unlimited undo without a slider is a sound answer, but the proposal does not say whether undo survives closing the app, how storage is limited, or how undo relates to versions. He should be told plainly why the slider was dropped.
- Keeping history 'as a few files' inside the project is not a safe fix if the store is git. Git's FAQ warns against cloud-syncing any part of a repository. The proposal must say whether live history sits outside the project folder and what travels when a writer copies the project to another computer.
- Showing the project as one file on the Mac hides the plain Fountain script that the approved backbone promises in an ordinary folder. It is also untested with iCloud Drive, Google Drive, email or USB sticks, and on a Mac without the app. Test these before fixing the .ecrit ending.
- Missing Linux case: a sandboxed Flatpak app may be given only the one file a writer picks, not its folder. Opening script.fountain might then fail to open the project. This is my reasoning and untested, but the owner's system relies on Flatpak.
- The custom launcher built with Xcode 16 rests on finding M17, which is wrong. PyInstaller lowers the stamp to match Python's, and the project's Python 3.12 build is stamped 12.1. Drop that work and keep only an automatic check of the finished app's stamp.
- The test plan assumes free Mac runners on every merge. The repository is private, so Mac minutes cost $0.062 each beyond the included usage. Decide whether to go public, or run Mac tests nightly or before releases.
- The release workflow probably ships a wrongly labelled file. The 'macos-x86_64' job runs on macos-15, an Apple silicon runner. The proposal fixes only the arm64 job.
- Links between scenes need rules that are missing: cutting and pasting a scene elsewhere, duplicating a scene, splitting one scene into two, editing the file in another program, and comparing or restoring versions that have different links.
- A single 'sets up' meaning with an order warning may annoy. Flashbacks work by page order, but a scene that echoes, contradicts or runs alongside another has no place. The cited 'therefore / but' advice covers more than setup. Test the wording with writers.
- Comics gaps: adding one page flips every later left and right page and changes the 'page turn after this' labels. Right-to-left books turn the other way, and scrolling webcomics have no page turns. Comics is a first-release format, yet its map may ship later than the screenplay map.
- Longer forms are missing: TV episodes and seasons, sequences inside acts, and scripts with more than two outline levels. The left list allows only acts and scenes, while Fountain sections can nest deeper.
- The gates depend on people and equipment the owner may not have: a real Mac for every stage, three to five Mac writers, and five to eight non-technical testers. The plan needs a fallback so Linux work is not blocked.
- The public story needs care. Causality, Scrite, WriterDuet, Tascript and now Highland each cover part of this. The Mac proposal's idea that 'your script seen from above' may be new is contradicted by the Graph track's own first finding.
