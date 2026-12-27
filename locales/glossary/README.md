# Languages

Ibis has reviewed English and four machine-translated drafts, which rest until after the
first release. The CLI and MCP use English. The
[language registry](../../crates/ibis-core/src/contract/language.rs) holds each tag, name,
direction and review status. Only a fluent human reviewer can change a language from
`Machine` to `Reviewed`.

A new message needs no draft: English says it. When English changes, run
`node scripts/translations.mjs stale`, then remove the old draft and its record, or redo it.
To redo one, check it against English, including variables, references, selectors, plural
forms and platform names. Record it with `node scripts/translations.mjs record TAG[,TAG...] [ID ...]`
and run `node scripts/gen.mjs`. Use comma-separated tags like `es,ja` to record the same
ids in several languages or to limit `stale` to those languages. Without ids, `record`
fills in only the missing entries in each record.

On Mac, check a built app's words with
`node scripts/macos-system-words.mjs PATH_TO_BUILT_IBIS_APP`.

Before a language comes back:

- Two independent models review meaning, variables, register, terms and button length.
  Record disagreements and outcomes in its glossary, then ask a fluent speaker.
- Check the picker, Settings, Welcome, the menu bar or tray, a message and Review Changes at
  200% text on all three systems, and the words in Word, Writer and Obsidian.
- Check mixed Arabic and Latin names and numbers, icon direction, key order, and clipping
  and line breaks in Chinese and Japanese.
