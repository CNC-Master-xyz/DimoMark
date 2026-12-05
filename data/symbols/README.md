# Symbol sets and token dictionaries

Files in this folder tell the frame reader how to read feature control frames whose symbols
are not written with the Unicode characters (FR-REC-12, FR-REC-06). They are read by
`dimo_detect::SymbolSets`. `gdt.toml` is shipped and embedded in the program. A user file in
the same format adds entries; for the same font character or token the user entry wins.

The frame grammar itself (`dimo_notation::frame`) already knows:

- the Unicode characters of the 14 geometric symbols (`⏤ ⏥ ○ ⌭ ⌒ ⌓ ∠ ⟂ ∥ ⌖ ◎ ⌯ ↗ ⌰`),
- the circled modifier letters (`Ⓜ Ⓛ Ⓟ Ⓕ Ⓣ Ⓤ Ⓢ ...`) and their ASCII forms `(M)`, `(L)`, ...,
- `Ø`, `DIA`, `SØ`,
- English names such as `POSITION`, `FLATNESS`, `TOTAL RUNOUT`.

A symbol file adds what the grammar does not know.

## Format

TOML. Unknown keys are errors, so a typing mistake is reported and not ignored.

```toml
format_version = 1

[[font]]
name_contains = ["GDT"]
map = [
  { char = "j", means = "⌖" },
  { char = "U+E000", means = "⏥" },
]

[[token]]
means = "⏥"
tokens = ["EBENHEIT", "FLAT"]
```

| Key | Meaning |
|---|---|
| `format_version` | Always `1`. Another number is refused. |
| `[[font]]` | One symbol font. May be repeated. |
| `font.name_contains` | Parts of the font name. A text run is in this font if its font name holds one of them. Case is ignored. |
| `font.map` | Characters of the font and what they mean. |
| `map.char` | One character, or a code point as `U+E000` (for private use code points that cannot be typed). |
| `map.means` | The text the character stands for: a symbol or modifier the frame grammar reads. |
| `[[token]]` | Other spellings of one symbol or modifier. May be repeated. |
| `token.means` | The text the tokens stand for. |
| `token.tokens` | The spellings. Matched as whole words, case ignored. Longer tokens are tried first. |

Characters of a symbol font that are not in the map keep their meaning (digits, datum
letters, punctuation).

## Rules

- `means` must be text the frame grammar reads. A test checks this for the shipped file.
- A font map that was written from general knowledge of how drawings code the symbols and not
  checked against a real drawing is marked `status: unverified` in a comment. Frames read through it should be
  checked in the review.
- Do not copy symbol tables from products or standards documents. Name the symbols by what
  they mean.
