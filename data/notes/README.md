# Note words

`note-words.toml` holds the words the note detection looks for (FR-CHR-05, FR-CHR-07,
FR-REC-12). It is read by `dimo_detect::NoteWords`, shipped and embedded in the program. A user
file in the same format adds entries; for the same phrase the user entry wins.

## Format

TOML. Unknown keys are errors.

```toml
format_version = 1

headings = ["NOTES", "HINWEISE"]

[[statement]]
kind = "note"
phrases = ["BREAK ALL SHARP EDGES", "ALLE KANTEN GEBROCHEN"]
```

| Key | Meaning |
|---|---|
| `format_version` | Always `1`. Another number is refused. |
| `headings` | Headings of note blocks. A text that is one of these alone starts a block: the lines below it are its notes. `NOTE: TEXT` on one line is a block of one note. |
| `[[statement]]` | Phrases of single requirements of one kind. May be repeated. |
| `statement.kind` | `note`, `material_process` or `surface_texture`: the kind of the proposed characteristic. |
| `statement.phrases` | A text outside a note block that holds one of these as whole words is proposed as a characteristic. |

Matching ignores case, repeated spaces and a colon or full stop at the end.

## Rules

- Keep the phrase list short and exact. A phrase that is too general turns ordinary text into
  proposals; when in doubt the detection should find nothing.
- Write phrases in your own words from what drawings say. Do not copy lists from products or
  standards documents.
