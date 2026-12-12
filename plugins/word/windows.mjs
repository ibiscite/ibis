#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Drive the active Word document through COM. See README.md for commands.
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { desktop, desktopSnapshot, PREF, WordActionError } from "./client.mjs";

const SCRIPT = String.raw`
$ErrorActionPreference = 'Stop'
$utf8 = [Text.UTF8Encoding]::new($false)
[Console]::InputEncoding = $utf8
[Console]::OutputEncoding = $utf8

# Office exposes custom properties as late-bound IDispatch objects.
function Property-Member($target, $name, [Reflection.BindingFlags]$flags, [object[]]$arguments = $null) {
  $type = [object].GetMethod('GetType').Invoke($target, $null)
  ,$type.InvokeMember($name, $flags, $null, $target, $arguments)
}

function Read-Fields($fields, $prefix, $note, $at) {
  for ($i = 1; $i -le $fields.Count; $i++) {
    $field = $fields.Item($i)
    $code = [string]$field.Code.Text
    if ($code.Contains('ZOTERO_')) {
      $position = if ($note) { $at } else { $field.Code.Start }
      @{ id = "$prefix$i"; at = $position; note = $note; code = $code; text = [string]$field.Result.Text }
    }
  }
}

function Read-Document($doc, $pref) {
  $fields = @(
    Read-Fields $doc.Fields 'b' 0
    foreach ($kind in 'n', 'e') {
      if ($kind -eq 'n') { $notes = $doc.Footnotes } else { $notes = $doc.Endnotes }
      for ($j = 1; $j -le $notes.Count; $j++) {
        $note = $notes.Item($j)
        Read-Fields $note.Range.Fields "$kind$j." $j $note.Reference.Start
      }
    }
  )
  $properties = Property-Member $doc CustomDocumentProperties GetProperty
  $count = Property-Member $properties Count GetProperty
  $pieces = @(for ($i = 1; $i -le $count; $i++) {
    $property = Property-Member $properties Item GetProperty @($i)
    $name = Property-Member $property Name GetProperty
    if ($name.StartsWith($pref, [StringComparison]::Ordinal)) {
      @{ name = $name; value = [string](Property-Member $property Value GetProperty) }
    }
  })
  @{ name = $doc.Name; identity = $doc.FullName; pieces = $pieces; fields = $fields }
}

function Find-Field($doc, $id) {
  if ($id -cmatch '^b([0-9]+)$') {
    $fields = $doc.Fields
    $i = [int]$Matches[1]
  } elseif ($id -cmatch '^([ne])([0-9]+)\.([0-9]+)$') {
    if ($Matches[1] -eq 'n') { $notes = $doc.Footnotes } else { $notes = $doc.Endnotes }
    $j = [int]$Matches[2]
    $i = [int]$Matches[3]
    if ($j -lt 1 -or $j -gt $notes.Count) { return }
    $note = $notes.Item($j)
    $fields = $note.Range.Fields
  } else {
    return
  }
  if ($i -ge 1 -and $i -le $fields.Count) {
    @{ field = $fields.Item($i); note = $note }
  }
}

function Add-Placeholder($doc, $request) {
  $range = $doc.ActiveWindow.Selection.Range
  if ($range.StoryType -ne 1) { throw 'Place the selection in the main text.' }
  $range.Collapse(0) # wdCollapseEnd
  try {
    if ($request.footnote) {
      $note = $doc.Footnotes.Add($range)
      $range = $note.Range
      $range.Collapse(0)
    } elseif ($request.code.Contains('ZOTERO_BIBL')) {
      # The bibliography's hanging indent formats its whole paragraph, so it
      # gets a paragraph of its own.
      if ($range.Start -gt $range.Paragraphs.Item(1).Range.Start) {
        $range.InsertAfter([string][char]13)
        $range.Collapse(0)
      }
      if ($range.Paragraphs.Item(1).Range.End - 1 -gt $range.Start) {
        $range.InsertBefore([string][char]13)
        $range.Collapse(1) # wdCollapseStart
      }
    }
    # A new ADDIN lacks a writable result range on Windows. Start with a
    # QUOTE result, then set the ADDIN code, as Zotero does.
    $quoted = '"' + $request.placeholderText + '"'
    $field = $range.Fields.Add($range, [ref]35, [ref]$quoted, [ref]$true)
    $field.Code.Text = $request.code
    if ($note) {
      $after = $note.Reference.Duplicate
      $after.Collapse(0)
      $after.Select()
      return "n$($note.Index).1"
    }
    $start = $field.Code.Start
    $after = $field.Result.Duplicate
    $after.SetRange($after.End + 1, $after.End + 1)
    $after.Select()
    for ($i = 1; $i -le $doc.Fields.Count; $i++) {
      if ($doc.Fields.Item($i).Code.Start -eq $start) { return "b$i" }
    }
    throw 'Word did not keep the new field.'
  } catch {
    if ($note) { $note.Delete() } elseif ($field) { $field.Delete() }
    throw
  }
}

function Find-Placeholder($doc, $request) {
  # Edits since the insert can renumber fields and notes, so match the
  # placeholder's unique text rather than its position.
  $stories = @(@{ fields = $doc.Fields })
  foreach ($notes in $doc.Footnotes, $doc.Endnotes) {
    for ($j = 1; $j -le $notes.Count; $j++) {
      $note = $notes.Item($j)
      $stories += @{ fields = $note.Range.Fields; note = $note }
    }
  }
  foreach ($story in $stories) {
    for ($i = 1; $i -le $story.fields.Count; $i++) {
      $field = $story.fields.Item($i)
      if ($field.Code.Text -ceq $request.code -and $field.Result.Text -ceq $request.placeholderText) {
        return @{ field = $field; note = $story.note }
      }
    }
  }
}

function Remove-Placeholder($doc, $request) {
  $entry = Find-Placeholder $doc $request
  if (!$entry) { return }
  $note = $entry.note
  if ($note -and $note.Range.Fields.Count -eq 1 -and
      ($note.Range.Text -replace '^[\s\x02]+|[\s\x02]+$') -ceq $request.placeholderText) {
    $note.Delete()
  } else {
    $entry.field.Delete()
  }
}

function Write-Preferences($doc, $pref, $pieces) {
  $properties = Property-Member $doc CustomDocumentProperties GetProperty
  $wanted = @{}
  foreach ($piece in $pieces) { $wanted[$piece[0]] = $piece[1] }
  for ($i = (Property-Member $properties Count GetProperty); $i -ge 1; $i--) {
    $property = Property-Member $properties Item GetProperty @($i)
    $name = Property-Member $property Name GetProperty
    if (!$name.StartsWith($pref, [StringComparison]::Ordinal)) { continue }
    if ($wanted.ContainsKey($name)) {
      $null = Property-Member $property Value SetProperty @($wanted[$name])
      $wanted.Remove($name)
    } else {
      $null = Property-Member $property Delete InvokeMethod
    }
  }
  foreach ($name in $wanted.Keys) {
    $null = Property-Member $properties Add InvokeMethod @($name, $false, 4, $wanted[$name]) # msoPropertyTypeString
  }
}

function Write-Edits($doc, $edits) {
  foreach ($edit in $edits) {
    $entry = Find-Field $doc $edit.id
    if (!$entry -or [string]$entry.field.Code.Text -cne $edit.expect -or
        [string]$entry.field.Result.Text -cne $edit.oldText) {
      $edit.id
      continue
    }
    $field = $entry.field
    $field.Code.Text = $edit.code
    if ($edit.codeOnly) { continue }
    $field.Result.Text = $edit.text
    $result = $field.Result
    $result.Font.Italic = 0
    $result.Font.Bold = 0
    if ($edit.hanging) {
      $result.ParagraphFormat.LeftIndent = 36
      $result.ParagraphFormat.FirstLineIndent = -36
    }
    $base = $result.Start
    $spanRange = $result.Duplicate
    foreach ($span in $edit.spans) {
      $spanRange.SetRange($base + $span[0], $base + $span[1])
      $flags = $span[2]
      $font = $spanRange.Font
      if ($flags.Contains('i')) { $font.Italic = -1 }
      if ($flags.Contains('b')) { $font.Bold = -1 }
      if ($flags.Contains('c')) { $font.SmallCaps = -1 }
      if ($flags.Contains('u')) { $font.Underline = 1 }
      if ($flags.Contains('p')) { $font.Superscript = -1 }
      if ($flags.Contains('s')) { $font.Subscript = -1 }
    }
  }
}

try {
  $request = ConvertFrom-Json -InputObject ([Console]::In.ReadToEnd())
  $word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
  $doc = $word.ActiveDocument
  if ($request.identity -and $doc.FullName -cne $request.identity) {
    [Console]::Write('{"switched":true}')
    exit
  }
  $data = $null
  switch ($request.action) {
    'read' { $data = Read-Document $doc $request.pref }
    'placeholder' { $data = Add-Placeholder $doc $request }
    'remove' { Remove-Placeholder $doc $request }
    'write' {
      if ($null -ne $request.pieces) {
        Write-Preferences $doc $request.pref $request.pieces
      }
      $data = @(Write-Edits $doc $request.edits)
    }
  }
  $json = ConvertTo-Json -InputObject @{ data = $data } -Depth 8 -Compress
  [Console]::Write($json)
} catch {
  # COM messages may contain document data. Return only the HRESULT.
  $failure = $_.Exception
  while ($failure -and $failure -isnot [Runtime.InteropServices.COMException]) {
    $failure = $failure.InnerException
  }
  $code = if ($failure) { [string]$failure.ErrorCode } else { 'null' }
  [Console]::Write('{"error":' + $code + '}')
}
`;

const encoded = Buffer.from(SCRIPT, "utf16le").toString("base64");
let identity = null;
const placeholderText = randomUUID();

function word(action, data = {}) {
  let reply;
  try {
    const output = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-EncodedCommand", encoded], {
      input: JSON.stringify({ action, identity, pref: PREF, ...data }),
      encoding: "utf8",
      maxBuffer: 64 << 20,
      stdio: ["pipe", "pipe", "pipe"],
      windowsHide: true,
    });
    reply = JSON.parse(output);
  } catch {
    throw new WordActionError("actionAutomationFailed");
  }
  if (reply.switched) throw new WordActionError("actionDocumentSwitched");
  if ("error" in reply) {
    throw Number.isInteger(reply.error)
      ? new WordActionError("actionAutomationCode", { code: reply.error })
      : new WordActionError("actionAutomationFailed");
  }
  return reply.data;
}

await desktop({
  read() {
    const snapshot = word("read");
    identity ??= snapshot.identity;
    return desktopSnapshot(snapshot.name, snapshot.pieces.map(({ name, value }) => [name, value]), snapshot.fields);
  },
  placeholder: (_name, code, footnote) => word("placeholder", { code, footnote, placeholderText }),
  remove: (_name, _id, code) => word("remove", { code, placeholderText }),
  write: (_name, pieces, edits) => word("write", { pieces, edits }),
});
