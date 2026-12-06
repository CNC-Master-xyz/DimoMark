# Ballooning a drawing

A balloon is the numbered mark on the drawing that belongs to one characteristic. You place
balloons in the drawing view with the **Place balloon** tool. Every action below can be undone
with ⌘Z (Ctrl+Z on Windows and Linux) and redone with ⇧⌘Z (Ctrl+Shift+Z or Ctrl+Y).

## Tools

| Tool | Key | What the left mouse button does on the drawing |
|---|---|---|
| Select | V | Click selects a balloon, drag moves balloons, drag on empty drawing pans |
| Place balloon | B | Click places a new balloon, a dragged box reads its text (box select), drag on a balloon moves it |

In both tools you can move the drawing with the middle mouse button, or by holding Space while
you drag. Zooming and sheets are in [Looking at a drawing](drawing-view.md).

## Place balloons

1. Press **B** or choose **Place balloon** on the **Home** tab. It stays on until you press **Esc**,
   right click the drawing, choose **Stop (Esc)** in the bar on the drawing or choose **Select**.
2. Click the feature you want to inspect. The balloon appears up and to the right of it, with
   the next free number, and its leader points to where you clicked. Near the sheet edge it goes
   to the other side.
3. A small field opens next to the balloon. Type the value as it is printed on the drawing,
   for example `Ø8 f7` or `100 ±0.2`.
4. Press **Enter**. The value is stored and the tool stays active, so you click the next
   feature right away.

So the fastest way through a drawing by hand is: click, type, Enter, click, type, Enter.
You do not have to wait for the field: what you type right after the click goes into it.

- **Escape** in the field closes it without storing the text. The balloon stays; ⌘Z removes it.
- Clicking somewhere else also stores what you typed.
- **Enter** on a selected balloon, or a double click on it, opens the field again.

DimoMark reads the typed text like a dimension on the drawing: `Ø30 H7 +0.0203 -0` becomes kind
**Diameter**, nominal `30`, fit `H7`, the deviations and the limits `30.0203` and `30`, with the
rule **Explicit**. `Ø8 f7` alone gets its limits from the ISO 286 fit table, with the rule **Fit
table**. Values from a table that is still a draft are marked as such. A dimension without a
tolerance gets its limits from the general tolerance or the rules of the project; without them it
gets **No tolerance defined**, and you enter its limits in the table ([Tolerances](tolerances.md),
[Characteristic table](characteristics.md)). Text that is not a
dimension, such as a note, is stored as requirement text only.

Typing a new value into a balloon that already has one reads it again and replaces nominal,
deviations, limits, fit and rule, also limits you had entered by hand. Text that is not read as a
dimension changes only the requirement text; the other values stay as they are. Editing the
**Requirement** cell in the table also stores only the text; to read it again, select the
characteristic and use **Update limits** ([Tolerances](tolerances.md)).

## Box select

On a drawing with PDF text, DimoMark reads the text for you.

1. Press **B** and drag a box around the dimension text, including stacked tolerances.
   Rotated text, for example along a vertical dimension line, works the same way.
2. A card opens next to the box. It shows what DimoMark read: the requirement text, the kind, the
   nominal value, the upper and lower limit, the rule that produced them and an explanation of
   the rule. Printed deviations always win; when they differ from the fit table, the
   explanation says so. Notes point out what DimoMark could not decide, for example an angle whose
   shorter leg is not entered yet.
3. Check the values. You can correct the requirement text and the kind, and for an angle type
   the length of its shorter leg ([Tolerances](tolerances.md)). DimoMark reads edited text and the
   leg again when you leave the field or accept.
4. Press **Enter** or **Accept**. The balloon appears up and to the right of the box, like a
   placed balloon, with the values of the card. **Escape** or **Discard** closes the card
   without changing anything.

- Nothing is added before you accept. Accepting is one step for ⌘Z, also when the box held
  several dimensions.
- You do not have to wait for the card: keys typed right after the box go into the requirement
  text of the card, **Enter** accepts and **Escape** discards. The card also closes without a
  change when you click or drag a new box on the drawing.
- A box around several dimensions above each other gives one proposal for each. If the lines do
  not all read as dimensions on their own, the whole box is read as one text, for example a note
  over several lines.
- A callout with a quantity such as `4X` can become one characteristic per feature; see
  [Numbering strategies, zones and views](numbering.md).
- While numbering is locked, the new numbers follow the selected characteristic, as for a placed
  balloon.
- A number in a rectangular frame is read as a basic dimension, a value in parentheses as a
  reference dimension. Both are marked as not inspected.
- If DimoMark cannot read the text as a dimension, the card says so and accepting stores the text
  only. The kind is **Note** if the text has a word of three or more letters, else **Other**.
- If the box holds no PDF text (a scanned drawing), a balloon is placed and the value field
  opens, as with a click.
- The box is stored with the characteristic as its source region, so you can find later where
  the value came from. A plain click stores no region.

## Feature control frames

A geometric tolerance is written in a feature control frame: a symbol, a tolerance value and
datum letters in a row of cells. DimoMark reads such a frame as text, typed into the value field
or from a box around a frame of one row whose symbol is PDF text.

- Type the cells in order, divided by spaces or by `|`: `⌖ Ø0.1 Ⓜ A B` or `|⌖|Ø0.1 Ⓜ|A|B|`.
- Without the special characters: `POSITION DIA 0.1 (M) A B`. Names such as `POSITION`,
  `FLATNESS`, `PERPENDICULARITY`, `PARALLELISM`, `TOTAL RUNOUT` and short forms such as `POS`,
  `FLAT`, `PERP` stand for the symbol, also the German names (`EBENHEIT`, `RECHTWINKLIGKEIT`).
  `DIA` stands for `Ø`, and `(M)`, `(L)`, `(P)` for the circled letters.
- A frame of several rows: divide the rows with `;`. A later row with its own symbol makes a
  multi-segment frame (`⌖ 0.2 A ; ⟂ 0.05 A`), a later row without a symbol shares the symbol of
  the first row and makes a composite frame (`⌖ Ø0.5 A B ; Ø0.1 A`).
- Use `|` when a word in the tolerance cell looks like a datum letter.

The characteristic gets the kind **Geometric tolerance**, the frame with its symbol, zone,
modifiers and datums, the tolerance of the first row as upper limit and `0` as lower limit, with
the rule **Explicit**. Its unit is the unit of the sheet.

Limits of this version:

- A box around a frame of several rows is read as one text and not as a frame. Type it with `;`.
- A symbol that the drawing draws as lines, not as text, is not read. Type the frame.
- Text that is neither a dimension nor a complete frame stays a note, as before.

## Balloon numbers

While numbering is not locked, the balloons are numbered 1, 2, 3 and so on in the order of the
characteristic table, without gaps. A new balloon gets the next number. Deleting a balloon or
moving a row in the table numbers all of them again.

After an export as issued ([Exports](exports.md)) the numbering is locked. Numbers then never
change: a new balloon gets the highest number ever used plus one, a deleted number is not used
again, and rows cannot be moved.

To number by zone, by view or by type, or to use sub-numbers for repeated features, see
[Numbering strategies, zones and views](numbering.md).

## Select balloons

| Action | Mouse | Key |
|---|---|---|
| Select one balloon | Click it | |
| Add or remove a balloon | Shift+click or ⌘+click (Ctrl+click) | |
| Select several by area | Shift+drag on empty drawing, balloons whose center is inside are added | |
| Select all balloons of the sheet | | ⌘A (Ctrl+A) |
| Clear the selection | Click on empty drawing (Select tool) | Escape |

Selected balloons get a thick orange ring and a small square handle at the end of their leader.

## Move balloons and leaders

- Drag a selected balloon to move all selected balloons together. Drag an unselected balloon to
  select and move only that one. The leader ends stay on the drawing.
- Drag the square handle at the end of a leader to point the leader somewhere else.
- One drag is one undo step, however many balloons it moves.
- With the keyboard: Shift and an arrow key move the selected balloons 1 mm (on the printed
  sheet) in that direction on screen. Each press is one undo step. The arrow keys alone pan.

## Place balloons again

Select balloons and choose **Place balloons again** on the Home tab. DimoMark moves each selected
balloon to free space next to its callout, so that it covers no text, no line work and no other
balloon, and stays on the sheet. Among the free places it takes the one closest to the callout.
The leader of each balloon keeps its end on the drawing, only the balloon moves.

- All balloons of the selection move in one undo step. Balloons that already stand well stay where
  they are. Balloons you did not select count as obstacles and do not move.
- On a crowded sheet there may be no free place. Then the balloon takes the place that covers the
  least, so check the result and drag single balloons by hand where needed.
- The result is the same every time for the same drawing and the same selection.
- Only balloons on the sheets of the current drawing revision move. Curves are treated as
  polygons, so a balloon may still touch a small arc.

## Change the style

Select balloons and press **S** or choose **Balloon style** on the Home tab. Each choice applies at once to
all selected balloons:

- **Shape**: circle, flag or rectangle.
- **Leader line** on or off.
- **Size** in millimeters on the printed sheet. The default is 7 mm.
- **Outline color**, each color with its name.
- **Use project default** removes the changes, so the balloons follow the project style again.

Balloons are drawn on the drawing at the size they will have on the printed sheet, so they grow
and shrink with the zoom and always stay at their place on the drawing. On a rotated sheet the
numbers stay upright.

## Delete balloons

Select balloons and press **Delete** or **Backspace**, or choose **Delete** on the Home tab. The
characteristics of the balloons are deleted with them. While numbering is not locked the other
balloons are numbered again from 1 without gaps.

## How status is shown

Status is never shown by color alone:

| Status | Look |
|---|---|
| Accepted, verified | Solid outline in the balloon color |
| Proposed | Dashed outline |
| Rejected | Dashed grey outline, number in grey, struck through |

Balloons you place by hand are accepted. Proposed and rejected come with the automatic recognition
of a later version; the file formats and exports already handle them (rejected characteristics get
no balloon in the exported PDF and are left out of the lists).

All keys are in [Keyboard shortcuts](shortcuts.md) and in the cheat sheet, press **?**.
