# SPDX-License-Identifier: MIT
# Ibis drives the active Word document through COM with this script
# (`ibis word insert`, `refresh`, `bibliography` and `read`, and the picker's
# live citations). See crates/ibis-cli/src/word/desktop.rs.
$ErrorActionPreference = 'Stop'
# The loader in desktop.rs set UTF-8 on standard input and output before it
# read this script. Setting it again would drop requests already read ahead.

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

# Built-in style ids: Normal, then Heading 1 to 9.
$NormalStyle = -1
function Heading-Style($level) { -1 - $level }

# Where the document's own sections start: the highest heading level it uses, as in the pane.
function Top-Heading($doc) {
  foreach ($level in 1..9) {
    $find = $doc.Content.Find
    $find.ClearFormatting()
    $find.Style = Heading-Style $level
    $find.Text = ''
    $find.Format = $true
    if ($find.Execute()) { return $level }
  }
  1
}

# The bibliography's heading above its empty paragraph at $range, after a blank line when text
# comes before it, unless the person wrote one with its name just above. Returns the range the heading
# took, or $null, and leaves $range at the bibliography's paragraph.
function Add-Heading($doc, [ref]$range, $heading) {
  $paragraph = $range.Value.Paragraphs.Item(1)
  if ($paragraph.OutlineLevel -lt 10) { return $null } # wdOutlineLevelBodyText
  $before = $paragraph.Previous(1)
  # Only a heading with the bibliography's own name counts; a last section's heading does not.
  if ($null -ne $before -and $before.OutlineLevel -lt 10 -and [string]$before.Range.Text.Trim() -ieq $heading) { return $null }
  $level = Top-Heading $doc
  $start = $range.Value.Start
  $blank = $null -ne $before -and [string]$before.Range.Text.Trim()
  $text = if ($blank) { "`r$heading`r" } else { "$heading`r" }
  $doc.Range($start, $start).InsertBefore($text)
  $body = $start + $text.Length
  if ($blank) { $doc.Range($start, $start).Paragraphs.Item(1).Style = $NormalStyle }
  $doc.Range($body - 1, $body - 1).Paragraphs.Item(1).Style = Heading-Style $level
  # The list itself keeps the body's look, not the heading's.
  $doc.Range($body, $body).Paragraphs.Item(1).Style = $NormalStyle
  $range.Value = $doc.Range($body, $body)
  $doc.Range($start, $body)
}

function Add-Placeholder($doc, $request) {
  $range = $doc.ActiveWindow.Selection.Range
  if ($range.StoryType -ne 1) { throw 'Place the selection in the main text.' }
  $range.Collapse(0) # wdCollapseEnd
  $titled = $null
  try {
    if ($request.footnote) {
      $note = $doc.Footnotes.Add($range)
      $range = $note.Range
      $range.Collapse(0)
    } elseif ($request.code.Contains('ZOTERO_BIBL')) {
      # The bibliography's hanging indent formats its whole paragraph, so it
      # gets a paragraph of its own after the one holding the cursor, as in
      # the pane: the prose around the cursor is never split.
      $paragraph = $range.Paragraphs.Item(1).Range
      if ($paragraph.Text.Trim()) {
        $paragraph.InsertParagraphAfter()
        $range = $paragraph.Paragraphs.Last.Range
        $range.Collapse(1) # wdCollapseStart
      }
      # A new bibliography goes under a heading of its own, as the style names its list.
      if ($request.heading) { $titled = Add-Heading $doc ([ref]$range) $request.heading }
    } elseif ($range.Start -gt 0) {
      # A citation typed against a word or a closing mark gets a space, as in the pane.
      $before = $doc.Range($range.Start - 1, $range.Start).Text
      if ($before -match '^[^\s\x02-\x0e(\[{\u201C\u2018"''/\u2013\u2014-]$') {
        $range.InsertAfter(' ')
        $range.Collapse(0) # wdCollapseEnd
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
    if ($titled) { $null = $titled.Delete() }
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

# The whole field, from its begin mark to its end mark, in its own story.
function Field-Range($field) {
  $range = $field.Code.Duplicate
  $range.SetRange($field.Code.Start - 1, $field.Result.End + 1)
  $range
}

# A restyle between note and in-text styles moves every citation, as Zotero
# does: into a new footnote at its place, or out of its note to the note's
# reference, deleting a note left with nothing else in it. Last first, so the
# places still to visit do not move.
function Convert-Notes($doc, $notes) {
  if ($notes) {
    for ($i = $doc.Fields.Count; $i -ge 1; $i--) {
      $field = $doc.Fields.Item($i)
      if (!([string]$field.Code.Text).Contains('ZOTERO_ITEM')) { continue }
      $end = $field.Result.End + 1
      $note = $doc.Footnotes.Add($doc.Range($end, $end))
      $whole = Field-Range $field
      $note.Range.FormattedText = $whole.FormattedText
      # "text (Vale, 2024)." becomes "text.1", not "text 1."
      if ($whole.Start -gt 0 -and $doc.Range($whole.Start - 1, $whole.Start).Text -ceq ' ') {
        $whole.SetRange($whole.Start - 1, $whole.End)
      }
      $null = $whole.Delete()
    }
    return
  }
  foreach ($kind in 'n', 'e') {
    if ($kind -eq 'n') { $list = $doc.Footnotes } else { $list = $doc.Endnotes }
    for ($j = $list.Count; $j -ge 1; $j--) {
      $note = $list.Item($j)
      $cites = @(for ($i = 1; $i -le $note.Range.Fields.Count; $i++) {
        $field = $note.Range.Fields.Item($i)
        if (([string]$field.Code.Text).Contains('ZOTERO_ITEM')) { $field }
      })
      if (!$cites.Count) { continue }
      $rest = [string]$note.Range.Text
      foreach ($field in $cites) { $rest = $rest.Replace([string]$field.Result.Text, '') }
      $start = $note.Reference.Start
      # "text.1" becomes "text (Vale, 2024)."; a note at the start of a paragraph,
      # or after a space, gets no space of its own before its citation.
      $before = if ($start -gt 0) { [string]$doc.Range($start - 1, $start).Text } else { '' }
      $spaced = $before -and $before -notmatch '^[\s\x02-\x0e]$'
      for ($k = $cites.Count - 1; $k -ge 0; $k--) {
        $target = $doc.Range($start, $start)
        $target.FormattedText = (Field-Range $cites[$k]).FormattedText
        if ($k -gt 0 -or $spaced) { $doc.Range($start, $start).InsertBefore(' ') }
      }
      if (!($rest -replace '[\s\x02.,;]')) {
        $note.Delete()
      } else {
        for ($k = $cites.Count - 1; $k -ge 0; $k--) { $null = (Field-Range $cites[$k]).Delete() }
      }
    }
  }
}

# One request per line on standard input, one JSON answer per line on
# standard output, so a citation costs one PowerShell start.
$identity = $null
while ($null -ne ($line = [Console]::In.ReadLine())) {
  try {
    $request = ConvertFrom-Json -InputObject $line
    $word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
    if ($word.Documents.Count -lt 1) { [Console]::Out.WriteLine('{"nodocument":true}'); [Console]::Out.Flush(); continue }
    $doc = $word.ActiveDocument
    if ($identity -and $doc.FullName -cne $identity) {
      [Console]::Out.WriteLine('{"switched":true}')
      [Console]::Out.Flush()
      continue
    }
    $data = $null
    switch ($request.action) {
      # One Undo takes away everything a command wrote: the heading, the
      # field, its text and its formatting.
      'begin' { if (!$word.UndoRecord.IsRecordingCustomRecord) { $word.UndoRecord.StartCustomRecord('Ibis') } }
      'end' { if ($word.UndoRecord.IsRecordingCustomRecord) { $word.UndoRecord.EndCustomRecord() } }
      'read' {
        $data = Read-Document $doc $request.pref
        if (!$identity) { $identity = $doc.FullName }
      }
      'placeholder' { $data = Add-Placeholder $doc $request }
      # Only the answer below may reach standard output: a stray value, such as the count
      # Range.Delete returns, would be read as the answer to this request.
      'remove' { $null = Remove-Placeholder $doc $request }
      'convert' { $null = Convert-Notes $doc $request.notes }
      'write' {
        if ($null -ne $request.pieces) {
          Write-Preferences $doc $request.pref $request.pieces
        }
        $data = @(Write-Edits $doc $request.edits)
      }
    }
    $json = ConvertTo-Json -InputObject @{ data = $data } -Depth 8 -Compress
    [Console]::Out.WriteLine($json)
  } catch {
    # COM messages may contain document data. Return only the HRESULT, and
    # whether the selection was outside the main text.
    if ([string]$_.Exception.Message -ceq 'Place the selection in the main text.') {
      [Console]::Out.WriteLine('{"selection":true}')
    } else {
      $failure = $_.Exception
      while ($failure -and $failure -isnot [Runtime.InteropServices.COMException]) {
        $failure = $failure.InnerException
      }
      $code = if ($failure) { [string]$failure.ErrorCode } else { 'null' }
      [Console]::Out.WriteLine('{"error":' + $code + '}')
    }
  }
  [Console]::Out.Flush()
}
