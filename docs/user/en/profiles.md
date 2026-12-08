# Customer profiles

A customer often asks for the same things on every drawing: a numbering order, a balloon style,
a general tolerance, certain markers for critical characteristics and a certain report. A
**profile** keeps these settings under a name, so you set them once and apply them to every
project of that customer.

A profile sets:

| Part | What it holds |
|---|---|
| Numbering | Strategy, how repeated features (4X) are numbered, whether issuing a report locks the numbering, and how characteristics added while locked are numbered |
| Balloon style | Shape, size, color and whether a leader line is drawn |
| Tolerance defaults | The general tolerance, for example `ISO 2768-mK`, and the decimal place rules |
| Classification | Markers that make a characteristic critical, for example `CC` |
| Report templates | The reports the Report tab starts with |

A profile does not hold the part, the customer's name, results or anything else of a single
project.

## The library

**File > Profiles** shows your library: the profiles you saved, imported or created. The library
is a folder of files in your user's DimoMark data folder (`profiles`), one file per profile. It
belongs to you, not to a project.

| Button | What it does |
|---|---|
| **New profile…** | Opens the editor with the defaults of a new project |
| **Import…** | Adds a profile file you received. A profile with the name of one in the library is refused |
| **Apply…** | Applies the profile to the open project, see below |
| **Edit…** | Opens the editor |
| **Rename** | Gives the profile another name. Names are unique, capital letters do not count |
| **Export…** | Writes the profile to a file you choose, to give it to a colleague |
| **Delete** | Removes the file after you confirm. Projects keep the copy they were given |

A file in the folder that cannot be used (it is not a profile file, it has a typing mistake, it
is too large) stays in the list with the reason and a **Details** line for the exact place. It
does not stop the other profiles from working. You can delete it from the list.

### Save current settings

Below the list, **Save current settings** stores the settings of the open project as a new
profile: numbering, balloon style, general tolerance and decimal rules. The report you chose on
the Report tab becomes the profile's report template. Give the profile a name and choose **Save
as profile**. Details a profile file cannot hold, for example a general tolerance that is not
written as a designation, are listed after saving as "Left out".

### The editor

**Edit…** and **New profile…** open a dialog with the same fields as the project dialogs:
numbering options, balloon style, the general tolerance and the decimal place rules, the
critical markers and the report templates. Nothing is stored until you choose **Save**. A name
that another profile has is refused with a message in the dialog.

The general tolerance list shows the designations this version of DimoMark has tables for. A
designation in a file that this version does not list is kept and shown as "not available in
this version".

## Apply a profile

There are three ways:

- **New project**: the setup pane has a **Customer profile (optional)** list before the general
  tolerance. Choosing a profile applies it at once; the answers below show what it set. **None**
  takes the profile off again.
- **Drawing tab > Profile…**: opens the dialog **Apply a profile** for the open project.
- **File > Info > Customer profile > Change…**: the same dialog.

The dialog lists what will change and what will be left out before you apply. Applying is one
step of undo. **Undo** restores the previous settings and removes the profile from
the project.

A project that already has characteristics keeps their limits. Numbers follow the new numbering
strategy, as after **Renumber**, unless the numbering is locked.

**Locked numbering.** While the numbering of a project is locked, the profile cannot change the
strategy or the way repeated features are numbered: both stay as they are, and the dialog lists
them as left out because the numbering is locked. Everything else applies, including how
characteristics added while locked are numbered.

**A general tolerance this version cannot resolve.** If the profile names a table that this
version of DimoMark does not have (for example a draft table in a release build), the profile
applies without that part and the dialog says which part was left out.

A project keeps a copy of the profile it was given and shows its name under **File > Info >
Customer profile**. Changing or deleting the profile in the library does not change the project.
**Remove** takes the copy off the project; the settings it set stay as they are.

## What a profile does after it is applied

- **Lock on issue.** The settings of the profile say whether exporting a report as issued locks
  the numbering ([Exports](exports.md)). Without a profile it does.
- **Critical markers.** When you select a dimension with the box tool, a callout that carries one
  of the markers, for example `<CC>` or `CC`, becomes a characteristic classified as critical.
  The marker is removed from the requirement text, so the tolerance is read as usual. The
  recognition of whole sheets (`dimo detect`) does the same: a marker in the text of a dimension
  or as a text of its own right next to it proposes the dimension as critical.
- **Report templates.** When a profile is applied, the Report tab starts with the first template
  the profile lists: **Check sheet** (`check-sheet`), **Inspection report**
  (`inspection-report`), **First article inspection** (`first-article`) or **Initial sample
  report** (`initial-sample`). You can still choose another one. An entry `<id>/<document>`
  names a document of a template of your own ([Your own report templates](own-templates.md)).

## The file format

A profile is a plain text file in TOML. You can write or edit it by hand with any text editor.
Keys you leave out take the default of a new project. A section or key DimoMark does not know is
an error, so a typing mistake does not go unnoticed. Only the name is required.

```toml
[profile]
name = "Customer A, aerospace"

[numbering]
strategy = "sheet_zone"         # sheet_zone, view, view_clockwise, kind or manual
multi_instance = "sub_number"   # quantity or sub_number
lock_on_issue = true
insert_when_locked = "next_free" # next_free, sub_number or letter_suffix

[balloon]
shape = "circle"                # circle, flag or rectangle
size_mm = 7.0
color = "#0057B8"
leader = true

[tolerance]
default_general = "ISO 2768-mK"
decimal_rules = [ { places = 1, tol = "0.1" }, { places = 2, tol = "0.05" } ]

[classification]
critical_markers = ["CC"]

[export]
templates = ["check-sheet"]
```

- `name` is at most 200 bytes and not empty.
- `size_mm` is a positive number. `color` is `#RRGGBB`.
- `default_general` is a designation as it stands on drawings: `ISO 2768-mK`, `ISO 2768-f`,
  `ISO 13920-BF`, `ISO 9013-2`. Empty means no general tolerance.
- Tolerances in `decimal_rules` are text in quotes, never numbers without quotes, so values are
  exact.
- `critical_markers` and `templates` are lists of text without duplicates. A template name this
  version does not have is kept and ignored.
- A file larger than 1 MB is not read.

The file name of a profile in the library is made from its name (`customer-a-aerospace.toml`).
You can copy files into the folder by hand; the list shows them the next time the page is
opened.
