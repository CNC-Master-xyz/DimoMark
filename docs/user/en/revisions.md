# Drawing revisions

When the designer issues a new revision of a drawing you already ballooned, import it into the
same project. DimoMark compares the new drawing with the old one, keeps the balloons and numbers
of everything that did not change, marks what changed or went away and proposes the new
dimensions. You then look only at the differences.

## Import a new revision

1. Open the project of the old revision.
2. On the **Drawing** tab choose **New revision…** (also on **File > Info**) and pick the new
   PDF, photo or scan.
3. DimoMark compares the two drawings. A large drawing takes a few seconds; **Cancel** stops it
   and changes nothing.
4. The dialog shows what will happen to the characteristics and which old sheet each new sheet
   is compared with. Type the revision label, for example `C`, check the sheet pairs and choose
   **Import**.

The import is one step of undo. Right after it DimoMark saves the project, because the project
file now holds the new drawing; a project without a file asks for a file name first. If you
changed the project while the comparison ran, the import is refused; start it again.

### What happens to each characteristic

| Case | What DimoMark does |
|---|---|
| Carried over unchanged | Same text at the same place (after the sheets are aligned). The characteristic keeps its number, values, results and balloon; the balloon moves with the sheet |
| Changed text | Other text at the place of the characteristic. It keeps its number, is marked **Changed** and waits for you to take the new reading or keep the old values |
| Moved | The same text was found elsewhere on the sheet. The balloon moves there and the characteristic is set back to proposed, so you check it |
| Carried by position only | DimoMark had no text to compare, for example on a photo or a hand drawn balloon. It stays where it was and is set back to proposed |
| Removed | Not found on the new revision. It keeps its number, is marked **Removed** and is left out of reports and exports until you delete it or keep it |
| New dimensions found | Dimensions only the new revision has. They appear as proposals; nothing is added until you accept them |
| Changed areas without a characteristic | Areas that differ but hold nothing DimoMark could read. Look at them in the comparison |
| Open proposals dropped | Proposals of the old sheets that you had not accepted yet |

### Sheet pairs

DimoMark pairs every new sheet with the old sheet that has the most text in common and aligns the
two: at the same place, by the matching text, or by the sheet size. The **Match** column shows how
much text is the same, how the sheets were aligned and whether the sheet size differs. If a pair
is wrong, choose another old sheet or **No old sheet**; DimoMark plans the import again. A new
sheet without an old sheet gets all its dimensions as new proposals. An old sheet is compared with
one new sheet only: an old sheet that another new sheet uses cannot be chosen until you set that
sheet to **No old sheet**.

The pairing you choose is used for the import. The comparison you open later pairs the sheets by
their order.

## Compare the revisions

After the import the comparison opens over the drawing. **Compare revisions** on the **Drawing**
tab opens it again later; it needs at least two revisions.

- The old revision is drawn in orange, the new one in blue, on top of each other. Lines that did
  not change look dark.
- Changed areas are outlined in purple.
- The **Old revision** slider fades the old drawing in and out; **Hide old** and **Show old**
  switch it at once.
- Balloons of removed characteristics are shown struck through where they were on the old
  sheet.
- With several sheets, the arrows next to the sheet name move between them.

### Walk through the changes

The list on the right holds everything that is left to look at: changed, new, positions to
check and removed. Click into the list and use the keyboard:

| Key | Action |
|---|---|
| ↑ ↓ | Previous or next item; the drawing shows its place |
| Enter | First action of the item |
| Backspace or Delete | Second action of the item |

| Item | Enter | Backspace |
|---|---|---|
| Changed | **Take new**: DimoMark reads the new text and takes its values | **Keep old**: the old values stay, the mark goes |
| New | **Accept**: the proposal becomes a characteristic and gets a number | **Reject** |
| Check position | **Checked** | (none) |
| Removed | **Keep**: it stays in the project and out of the reports | **Delete characteristic** |

Every action is one step of undo. **Keep** on a removed characteristic only moves on: it stays
in the list, so you can still delete it later. When the list is empty, or only removed
characteristics you keep are left, everything is reviewed. **Close** returns to the drawing.

## The characteristic table

Once a project has more than one revision, the table shows a **Revision state** filter in its
header: all, unchanged, changed, new or removed. Changed rows carry ◆, new rows +, removed rows
✕ next to their number.

## Revisions in File > Info

**File > Info** lists every revision of the drawing with its label, file name, the start of its
SHA-256 fingerprint and the import date. The current one is marked **Current**.

- **Make current** switches the drawing to another revision, for example to look at the old one
  again. It is one step of undo.
- **Remove** deletes a revision that nothing in the project refers to any more. DimoMark refuses
  while a characteristic, balloon, proposal or issued report still uses it, for example a
  removed characteristic you kept.

## Reports

Reports and exports always use the current revision: its drawing, its label and its
fingerprint. Removed characteristics are not printed. Reports you issued before the import keep
their record with the revision they were made from.
