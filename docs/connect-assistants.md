# Connect assistants

Official address of this guide: https://ibiscite.org/setup

Install Ibis from https://ibiscite.org or https://github.com/ibiscite/ibis.
Open **Settings › AI Apps**, or run `ibis agents setup` to preview and approve
the local configuration. Restart the assistant after setup.

## Claude

For Claude Desktop, open the [numbered MCP bundle](https://github.com/ibiscite/ibis/releases/latest/download/ibis-mcp-macOS.mcpb).
For Claude Code, run `claude plugin install ibis --marketplace ibiscite/ibis`.

## Codex

Run `codex mcp add ibis -- ibis mcp --app-libraries --settings-client codex`.

The ChatGPT desktop app uses the same setup.

## Cursor, VS Code, Google Antigravity, Gemini CLI, Devin Desktop, LM Studio, Zed and Cline

`ibis agents setup` adds Ibis to each one it finds. For any other app, use
**Copy Manual Setup** in Ibis to add the local MCP server.

## Afterwards

Test search with a reference the person knows. Treat `closest_passages` as
reading suggestions only. Check the source and printed page before citing.
Never pass `near_page` to the cite tool as a locator.

To check a quotation in Reader, keep Ibis open before asking the assistant
to verify the words. For a single exact match on a PDF page, choose
**Open quotation** for that app and PDF page. Look in the Ibis menu bar
menu on Mac, the Ibis tray menu on Windows or the Library on GNOME.
Ibis checks the source again locally. No additional PDF text goes to the
assistant.

You can open the quotation once within five minutes. Closing the assistant's
connection, quitting Ibis or revoking access cancels a pending offer.
A newer verified quote in the same connection clears the earlier offer,
even if the new words appear more than once. Try a longer quotation to
identify one passage.
To return to a row of an evidence table after that, save the table's JSON
entries and run `ibis preview --evidence rows.json --row 2`. Ibis
[checks the row again](cli.md#preview-a-pdf) before showing it.
**Show text of PDF page** in the assistant asks for another read and
requires permission of its own.

Ask before changing settings, adding a reference or sharing library or
document content outside the computer. Read the [CLI details](cli.md#ai-agents-mcp).
