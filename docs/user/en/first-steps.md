# First start, demo drawing and guided example

## The first start

The first time you start DimoMark it asks three things:

| Field | What it is for |
|---|---|
| **Language** | Language of the app: same as the system, English or German |
| **User name** | Recorded with every change of a project and printed as inspector. Empty means the user name of the operating system |
| **Company name** | Printed on reports. New projects start with it |

**Continue** stores the answers. **Skip** (or Escape) closes the dialog and stores nothing but
the fact that it was shown. Either way the dialog does not come back, and all three settings can
be changed at any time in **File** > **Options**
([File page, options and About](settings.md)). The dialog is shown once per user of the
computer. DimoMark does not ask about updates and does not connect to the internet here.

## Demo drawing

DimoMark comes with a demo drawing, so you can try it without a drawing of your own. On the
start screen, under **Try it first**, choose **Open demo drawing**. The same command is in
**File** > **Open**.

DimoMark creates a new project from a copy of the drawing, as **New project from drawing** does
with your own PDF. The project has no file until you save it, and the drawing inside the app is
never changed. The guided example opens next to it.

## Sample project

**Open sample project** (start screen and **File** > **Open**) opens the demo drawing as a
finished project:

- every dimension has a balloon, with limits and the rule they come from,
- two parts are measured (the values are invented; one of them is out of tolerance, so you see a
  failed result),
- one inspection report is issued, so the numbering is locked.

It opens as a copy without a file. Change what you like; **Save** asks for a name, and the next
**Open sample project** starts from the same content again. The limits of the fits come from the
tolerance tables of your installation.

## Guided example

The guided example is a pane on the right with six steps on the demo drawing. It does not block
anything: you work in the app as usual, and a step gets a check mark and the word "Done" as soon
as the project shows it.

| Step | What you do |
|---|---|
| Open the demo drawing | **Open demo drawing** in the pane or on the start screen |
| Place a balloon | Press **B**, click a dimension, type what is printed there, press **Enter** |
| Read a dimension with a box | With **Place balloon** on, drag a box around a dimension text and accept the proposal |
| See where the limits come from | Done as soon as a characteristic has limits and a rule. Click its balloon to read the explanation in the properties pane |
| Enter a measured value | **Measure** tab, **Add parts**, click a cell, type a value, press **Enter** |
| Export a report | **Report** tab, **Save copy** |

The steps can be done in any order. They count only on the demo drawing; with another project
open the pane says so and offers the demo drawing.

**Skip** closes the pane, **Close** does the same once all steps are done. Open it again with
**Guided example** on the File page or in the help sheet (**?**). DimoMark remembers whether the
pane is open.
