# Review proposals and coverage

The **Review** tab is where you check what DimoMark read from the drawing before the report goes
out. It lists the proposals that are not decided yet and the characteristics that nobody has
verified, the least sure first. With the coverage view it also shows drawing text that no
characteristic covers, so nothing on the drawing is forgotten.

Every decision on this tab is a normal edit of the project: ⌘Z takes it back, and a decision on
several entries at once (for example **Accept above threshold**) is one undo step.

## Detect: let DimoMark propose characteristics

**Detect** reads the drawing and puts what it finds into the review queue as proposals. Nothing
becomes a characteristic until you accept it.

1. Choose **Detect** on the **Review** tab, or on the **Home** tab next to the balloon tools.
2. Choose **This sheet** or **All sheets**, then **Detect**.
3. A bar shows the progress. **Cancel** stops the run; nothing is added then.
4. When the run ends, the dialog shows how many proposals were added, per sheet, and
   **Open review queue** takes you to them.

All proposals of one run are one undo step: ⌘Z removes them all. Running Detect again proposes
only what is new. Callouts the project already has as a characteristic, as an open proposal or
as a rejected proposal are skipped, and the dialog counts them as "already in the project". New
balloons are placed clear of the balloons on the sheet.

If you change the project while Detect runs, the run adds nothing and says so. Run it again.

What Detect reads from the PDF text of the drawing:

- dimensions with their tolerances and fits, including angles, radii, diameters and threads,
- geometric tolerance frames and basic dimensions (the frame is linked to its dimension),
- notes and flag notes (a flag mark is linked to its note),
- the title block: part number, title, general tolerance and further fields.

What it does not read in this version:

- **Scans, photos and text drawn as curves.** These have no PDF text, and the dialog says
  "Detection needs PDF text in this version" for each such sheet. Place their balloons by hand,
  or try the experimental text recognition below.
- **Drawn symbols**, such as surface texture symbols or weld symbols. The number written next
  to a surface texture symbol can be proposed alone, as a dimension without a tolerance. Reject
  it, or edit it on the review card.

Detect can misread. Check every proposal against the drawing before you accept it: the queue
shows the least sure proposals first.

### Text recognition (OCR, experimental)

A build of DimoMark with text recognition can read sheets without PDF text: scans, photos and
PDF pages whose text is drawn as curves. The standard build has no text recognition. Where a
build has it, it is off until you turn on **Read sheets without PDF text with OCR** in
[Options](settings.md#text-recognition-ocr-experimental). Everything runs on your computer.

With the switch on, Detect reads each sheet without PDF text by OCR and proposes what it finds,
the same way as on a sheet with PDF text. Scans are straightened and cleaned first. The dialog
says for each such sheet that it was read by OCR. What to expect:

- OCR misreads characters, for example 0 and O, 1 and l, or a tolerance sign. A proposal from OCR
  is never surer than the character recognition was, so these proposals come early in the queue.
  Check every one against the drawing.
- Frames, flag marks and table lines are not found on scans. A number that stands alone gets a
  low confidence.
- Upside down text is read correctly only in vertical lines. Upside down horizontal text comes
  out garbled.
- A line of text longer than about 40 mm can be missed where the sheet is read in parts (large
  sheets are read in overlapping squares of about 17 cm).
- Coverage does not show OCR text.
- A PDF page with text as curves is read by OCR as a whole. The little PDF text such a page may
  have is not used.
- A sheet OCR cannot read keeps the "needs PDF text" line. The reason is in the log file.

### The title block

When Detect read a title block that the project does not store yet, the dialog lists its fields
under **Title block**. A part number, a title or a general tolerance that differs from the
project gets a check box, with the value the project has now. Nothing changes until you choose
**Use for the project**. Then:

- the ticked settings go into the part data and the tolerance settings of the project,
- the title block fields of each sheet are stored with the sheet (material, revision, scale,
  projection, units and surface texture have no place of their own in the project),
- open proposals are read again with the new general tolerance,

all as one undo step. If characteristics would get other limits from the new general tolerance,
DimoMark offers to update them, as when you change it on the **Drawing** tab.

A general tolerance that DimoMark does not understand, or whose table this version does not
have, is shown but cannot be ticked. The unit of a sheet is never taken from the title block; set
it on the **Drawing** tab.

The command line runs the same detection: see `dimo detect` in [the command line](cli.md).

## States

| State | Meaning |
|---|---|
| Proposed | DimoMark read this from the drawing. It is not a characteristic yet and has no balloon number. |
| Accepted | A characteristic with a balloon. Its values have not had a second look. |
| Verified | Someone checked the characteristic against the drawing. |
| Rejected | Not a characteristic. A rejected proposal stays in the project until you discard it, so you can still accept it later. |

Proposed and accepted entries are **open**. The queue shows the open entries unless you choose
another state in **Show**.

## The review queue

Choose the **Review** tab (⌘2, on Windows and Linux Ctrl+2). The queue sits below the drawing,
where the characteristic table is on the other tabs, and the review card on the right.

- Each row shows the state mark, the balloon number of a characteristic, the type, the text and
  the confidence: how sure DimoMark is of what it read, in percent. A ⚠ and the line
  "Unsure: ..." name the values DimoMark is not sure of (below 80 %).
- The queue is sorted by confidence, lowest first. Entries with the same confidence follow the
  sheet and the position on the sheet, top to bottom and left to right. Characteristics you
  placed by hand have no confidence and come first.
- **Sheet** limits the queue to one sheet, **Show** to one state. The counts above the list
  count every state on the chosen sheet, or on all sheets.
- Selecting a row shows its source on the drawing: the view moves to it and zooms in if the
  source is small, and the source is outlined.

## The review card

The card shows the active entry:

- **Source**: the part of the drawing the entry was read from, cut out at a readable size, with
  its state and confidence.
- **Read values**: requirement text, type, nominal value, deviations, fit and quantity. Fields
  DimoMark is unsure of are marked "unsure". Change a field and press Enter or leave it to store
  the change. The limits below the fields come from the tolerance rules, as in the
  characteristic table.
- **Tolerance**: where the limits come from, the same explanation as in the properties pane.
- **Decide**: Accept, Reject, Verify and Ignore.

## Keys

The keys work while the queue or the card has the focus, and on the drawing of the Review tab.
Click a row of the queue to start.

| Key | Action |
|---|---|
| Enter or A | Accept and go to the next entry |
| E | Edit: go to the first unsure field of the card. Esc goes back to the queue. |
| R or Delete | Reject and go to the next entry |
| V | Mark the characteristic as verified and go to the next entry. On a verified characteristic V takes the mark back. |
| I | Ignore the text of a proposal |
| J or ↓ | Next entry |
| K or ↑ | Previous entry |

A typical pass: read the card, press E to fix a value if needed, then Enter to accept. On the
second pass choose **Show: Accepted** and press V on each characteristic you checked.

What the keys do in each case:

- **Accept** turns a proposal into a characteristic with the next free balloon number. On an
  accepted or verified characteristic it only moves on.
- **Reject** marks a proposal or characteristic as rejected. Nothing is deleted.
- **Verify** works on characteristics only. Accept a proposal first, then verify it.
- **Ignore** works on proposals only: it discards the proposal and records its text as text that
  needs no characteristic, so the coverage view no longer counts it.

## Several at once

The group **Several at once** of the ribbon:

- **Accept above threshold** accepts every open proposal whose confidence reaches the threshold
  in the field next to it, in reading order. The threshold starts at 90 %. The button shows how
  many proposals it would accept. With a sheet chosen in **Sheet**, only that sheet counts.
- **Reject sheet** rejects every open proposal on the sheet chosen in **Sheet**, or on the shown
  sheet.
- **Discard rejected** removes the rejected proposals from the project.

## Coverage: text without a characteristic

Choose **Coverage** in the ribbon. On the shown sheet, every piece of drawing text that is not
covered is highlighted in the warning color, and the card lists it under **Uncovered text**. Text counts as
covered when at least half of it lies inside the source of a characteristic, of an open
proposal or of an ignored text. The text of a rejected proposal shows again: rejecting says it is
not this characteristic, ignoring says it needs none. The letters and numbers of the zone grid never
count.

For each uncovered text:

- **Show on the drawing** moves the view to it.
- **Make characteristic** places a balloon and reads the text, as a box select does.
- **Ignore** records the text as text that needs no characteristic, for example a note, the
  title block or a table. **Ignored text** lists it again; **Take back** counts it again.

While coverage is on, the sheet tabs in the status bar show the number of uncovered texts of
each sheet, or ✓ when every text is covered.

Coverage needs the text of a PDF. On a scan or a photo there is no text to compare, and the card
says so. The title block and tables count as uncovered until you ignore them.

## Before the report goes out

When characteristics are not verified or proposals are still open:

- the pane **Before you issue the report** of the **Report** tab lists "Not reviewed yet" with
  the counts and a link to the queue,
- exporting an issued report asks once more before it goes out,
- **File > Export** shows the counts with **Open the review queue**.

None of these stops you: you decide whether the report can go out.
