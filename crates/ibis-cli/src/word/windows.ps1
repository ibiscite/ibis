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

# While Track Changes is on, Word keeps a field's old code and text beside the
# new ones, and a citation that moved beside itself. So what Ibis rewrites is
# not tracked, as in Zotero, and tracking goes on again whatever happens. Text
# written inside a person's tracked insertion stays a part of that insertion.
function Without-Tracking($doc, [scriptblock]$work) {
  $tracked = $doc.TrackRevisions
  if ($tracked) { $doc.TrackRevisions = $false }
  try { & $work } finally { if ($doc.TrackRevisions -ne $tracked) { $doc.TrackRevisions = $tracked } }
}

# Tracked changes by what they do to the text: moved text is deleted in one
# place and inserted in another.
$deletion = 2, 14
$insertion = 1, 15
# A null list means ask Word at each range. An empty list needs no more
# questions. Positions belong to one story, and only until the next write.
$changes = $null
# On 124 fields, 14 revisions cost 2.8 s to list vs 26.8 s by range.
# Budget about 0.2 s per revision and 0.2 s per field until measured higher.
$revisionsPerField = 1
function Read-Revisions($doc, $story, $queries = $null) {
  try {
    $body = $doc.StoryRanges.Item($story)
    $items = $body.Revisions
    $count = $items.Count
    if ($null -eq $items -or $count -isnot [int]) { return $null }
    if (!$count) { return ,@() }
    if ($null -eq $queries) { $queries = $body.Fields.Count }
    if ($count -gt $queries * $revisionsPerField) { return $null }
    $list = @(foreach ($item in $items) {
      $kind = $item.Type
      $span = $item.Range
      $lo = $span.Start
      $hi = $span.End
      if ($null -eq $kind -or $lo -isnot [int] -or $hi -isnot [int] -or $lo -lt 0 -or $hi -lt $lo) {
        throw 'Missing revision position.'
      }
      @{ Type = $kind; Range = @{ Start = $lo; End = $hi } }
    })
    if ($list.Count -eq $count) { return ,$list }
  } catch { return $null }
}

# Whether one tracked change of these kinds holds the whole range.
function Test-Tracked($range, $kinds, $items = $changes) {
  if ($null -ne $items -and !$items.Count) { return $false }
  if ($null -eq $items) { $items = $range.Revisions }
  $lo = $range.Start
  $hi = $range.End
  foreach ($change in $items) {
    if ($change.Type -in $kinds -and $change.Range.Start -le $lo -and $change.Range.End -ge $hi) { return $true }
  }
  $false
}

# Whether a part of a citation's text waits to be accepted or rejected. Ibis
# would write over that part. One only inserted whole is not held.
function Test-Held($range) {
  if ($null -ne $changes -and !$changes.Count) { return $false }
  $items = $changes
  if ($null -eq $items) { $items = $range.Revisions }
  $lo = $range.Start
  $hi = $range.End
  $takenOut = $putIn = 0
  foreach ($change in $items) {
    $length = [Math]::Min($change.Range.End, $hi) - [Math]::Max($change.Range.Start, $lo)
    if ($length -le 0) { continue }
    if ($change.Type -in $deletion) { $takenOut += $length }
    if ($change.Type -in $insertion) { $putIn += $length }
  }
  $whole = $hi - $lo
  ($takenOut -gt 0 -and $takenOut -lt $whole) -or ($putIn -gt 0 -and $putIn -lt $whole)
}

# A range's text without what the person deleted while Word tracked it.
function Read-Kept($doc, $start, $end) {
  $range = $doc.Range($start, $end)
  $items = $changes
  if ($null -eq $items) { $items = $range.Revisions }
  if (!$items.Count) { return [string]$range.Text }
  $text = ''
  foreach ($change in $items) {
    if ($change.Type -notin $deletion) { continue }
    $cut = $change.Range
    if ($cut.End -le $start -or $cut.Start -ge $end -or $cut.End -le $cut.Start) { continue }
    if ($cut.Start -gt $start) { $text += [string]$doc.Range($start, $cut.Start).Text }
    $start = [Math]::Max($start, $cut.End)
  }
  if ($start -lt $end) { $text += [string]$doc.Range($start, $end).Text }
  $text
}

# Where the kept text before a place ends.
function Skip-Deleted($doc, $end) {
  while ($end -gt 0 -and ($null -eq $changes -or $changes.Count)) {
    $cut = $null
    $items = $changes
    if ($null -eq $items) { $items = $doc.Range($end - 1, $end).Revisions }
    foreach ($change in $items) {
      if ($change.Type -in $deletion -and $change.Range.Start -lt $end -and $change.Range.End -ge $end) { $cut = $change.Range }
    }
    if (!$cut) { break }
    $end = $cut.Start
  }
  $end
}

function Read-Fields($fields, $prefix, $note, $at) {
  $revised = $null -eq $changes -or $changes.Count
  for ($i = 1; $i -le $fields.Count; $i++) {
    $field = $fields.Item($i)
    $code = [string]$field.Code.Text
    # A citation the person deleted is gone, though Word still counts it.
    if ($code.Contains('ZOTERO_') -and !($revised -and (Test-Tracked (Field-Range $field) $deletion))) {
      $position = if ($note) { $at } else { $field.Code.Start }
      @{ id = "$prefix$i"; at = $position; note = $note; code = $code; text = [string]$field.Result.Text; held = Test-Held $field.Result }
    }
  }
}

function Read-Document($doc, $pref) {
  $fields = @(
    $changes = Read-Revisions $doc 1
    Read-Fields $doc.Fields 'b' 0
    foreach ($kind in 'n', 'e') {
      if ($kind -eq 'n') { $notes = $doc.Footnotes } else { $notes = $doc.Endnotes }
      if (!$notes.Count) { continue }
      $story = if ($kind -eq 'n') { 2 } else { 3 }
      $changes = Read-Revisions $doc $story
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
  $notes = $doc.Footnotes.Count + $doc.Endnotes.Count
  @{ name = $doc.Name; identity = $doc.FullName; pieces = $pieces; fields = $fields; notes = $notes; tracked = [bool]$doc.TrackRevisions }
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

function Paragraph-Snapshot($paragraph) {
  if ($null -eq $paragraph) { return $null }
  @{ text = [string]$paragraph.Range.Text; style = [string]$paragraph.Style.NameLocal; outline_level = [int]$paragraph.OutlineLevel }
}

# The text before a place, for the space a citation needs there. After a raised
# citation it ends in a note's mark, so the next number stays apart from it:
# 1 and 2 would read as 12.
function Read-Before($doc, $start, $end) {
  $text = Read-Kept $doc $start $end
  $fields = $doc.Range($start, $end).Fields
  if ($fields.Count) {
    $last = $fields.Item($fields.Count)
    if ((Field-Range $last).End -eq $end -and $last.Result.End -gt $last.Result.Start -and
        ([string]$last.Code.Text).Contains('ZOTERO_ITEM') -and $last.Result.Characters.Last.Font.Superscript) {
      $text += [string][char]2
    }
  }
  $text
}

function Selection-Snapshot($doc, $range, $outline) {
  if ($range.StoryType -ne 1) { throw 'Place the selection in the main text.' }
  $kind = if ($range.Start -eq $range.End) { 'caret' } else { 'range' }
  $points = @{ start = $range.Start; end = $range.End; enclosing = 0; field = $null }
  $range.Collapse(0)
  $prefixEnd = $range.Start
  $paragraph = $range.Paragraphs.Item(1)
  $headings = @()
  if ($outline) {
    $headings = @(foreach ($item in $doc.Paragraphs) {
      if ($item.OutlineLevel -lt 10) { Paragraph-Snapshot $item }
    })
  }
  foreach ($field in $doc.Fields) {
    if ($field.Code.Start -gt $points.end) { break }
    if ($points.end -le $field.Result.End) {
      $points.enclosing++
      if (!$outline -and $field.Code.Start -gt $paragraph.Range.Start -and
          [string]$field.Code.Text -cmatch '^\s*(?:ADDIN )?ZOTERO_ITEM ') {
        $prefixEnd = $field.Code.Start - 1
        $after = $field.Result.End + 1
        $points.field = @{
          before = $prefixEnd
          first = $field.Result.Start
          after = $after
          through = Read-Before $doc $paragraph.Range.Start $after
        }
      }
    }
  }
  @($points, @{
    selection = $kind
    paragraph = Paragraph-Snapshot $paragraph
    previous = Paragraph-Snapshot ($paragraph.Previous(1))
    next = Paragraph-Snapshot ($paragraph.Next(1))
    outline = $headings
    preceding = Read-Before $doc $paragraph.Range.Start $prefixEnd
  })
}

function Add-Placeholder($doc, $range, $request) {
  $range.Collapse(0)
  if ($range.Start -ne $request.point) { $range.SetRange($request.point, $request.point) }
  $made = [Collections.Generic.List[object]]::new()
  try {
    foreach ($step in $request.steps) {
      switch ($step.step) {
        'paragraph-after' {
          $paragraph = $range.Paragraphs.Item(1).Range
          $paragraph.InsertParagraphAfter()
          $range = $paragraph.Paragraphs.Last.Range
          $made.Add($range.Duplicate)
          $range.Collapse(1)
        }
        'paragraph-before' {
          $start = $range.Start
          $text = [string]$step.text + "`r"
          $doc.Range($start, $start).InsertBefore($text)
          $inserted = $doc.Range($start, $start + $text.Length)
          $inserted.Paragraphs.Item(1).Style = [int]$step.style
          $made.Add($inserted)
          $range = $doc.Range($inserted.End, $inserted.End)
        }
        'set-style' { $range.Paragraphs.Item(1).Style = [int]$step.id }
        'insert-text' {
          $range.InsertAfter([string]$step.text)
          $made.Add($range.Duplicate)
          $range.Collapse(0)
        }
        'insert-field' {
          $code = $step.code
          if ($step.footnote) {
            $note = $doc.Footnotes.Add($range)
            $range = $note.Range
            $range.Collapse(0)
          }
        }
      }
    }
    # A new ADDIN lacks a writable result range on Windows. Start with a
    # QUOTE result, then set the ADDIN code, as Zotero does.
    $quoted = '"' + $request.placeholderText + '"'
    $field = $range.Fields.Add($range, [ref]35, [ref]$quoted, [ref]$true)
    $field.Code.Text = $code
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
    for ($i = $made.Count - 1; $i -ge 0; $i--) { $null = $made[$i].Delete() }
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
    $start = $entry.field.Code.Start - 1
    $entry.field.Delete()
    $space = [string]$request.space
    if (!$note -and $space -and $start -ge $space.Length) {
      $gap = $doc.Range($start - $space.Length, $start)
      if ($gap.Text -ceq $space) { $null = $gap.Delete() }
    }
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

function Write-Edits($fields, $edits) {
  foreach ($edit in $edits) {
    $field = $fields[$edit.id]
    $field.Code.Text = $edit.code
    if ($edit.codeOnly) { continue }
    $field.Result.Text = $edit.text
    $result = $field.Result
    $result.Font.Italic = 0
    $result.Font.Bold = 0
    # Word gives new text the look of the text it replaces.
    $result.Font.SmallCaps = 0
    $result.Font.Underline = 0
    $result.Font.Superscript = 0
    $result.Font.Subscript = 0
    if ($null -ne $edit.indent) {
      $result.ParagraphFormat.LeftIndent = $edit.indent.left_points
      $result.ParagraphFormat.FirstLineIndent = $edit.indent.first_line_points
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

# What stands around the citations a restyle would move, in document order:
# each in the text, or those of one note together.
function Read-Places($doc, $notes, $ids) {
  $groups = [ordered]@{}
  foreach ($id in $ids) {
    $key = if ($notes) { $id } else { $id.Split('.')[0] }
    $groups[$key] += @($id)
  }
  foreach ($group in $groups.Values) {
    $entries = @(foreach ($id in $group) { Find-Field $doc $id })
    if ($entries.Count -ne $group.Count) { throw 'A citation is gone.' }
    $note = $entries[0].note
    $at = if ($note) { $note.Reference } else { Field-Range $entries[0].field }
    $outside = $null
    # A note with another field, such as a cross-reference, stays.
    if ($note -and $note.Range.Fields.Count -eq $entries.Count) {
      $outside = ''
      # Read the ranges between the fields: Word can display field codes, and
      # the prose can repeat a citation's exact text.
      $rest = $note.Range.Duplicate
      $end = $rest.End
      foreach ($entry in $entries) {
        $rest.End = $entry.field.Code.Start - 1
        $outside += [string]$rest.Text
        $rest.SetRange($entry.field.Result.End + 1, $end)
      }
      $outside += [string]$rest.Text
    }
    @{
      ids = @($group)
      before = Read-Kept $doc $at.Paragraphs.Item(1).Range.Start $at.Start
      notes_before = $doc.Range(0, $at.Start).Footnotes.Count
      outside = $outside
    }
  }
}

# The places and the codes of their fields, to tell whether anything changed.
function Seen-Places($doc, $places, $ids) {
  $codes = @(foreach ($id in $ids) { [string](Find-Field $doc $id).field.Code.Text })
  ConvertTo-Json -InputObject @($places, $codes) -Depth 5 -Compress
}

# Carries out the engine's steps. A moved field keeps its code, text and
# formatting, and stays a tracked insertion if it was one: with its new mark or
# space untracked, rejecting the insertion would leave those behind.
function Move-Citations($doc, $steps) {
  # Tracking is off except when carrying an existing insertion. Empty
  # stories stay empty. Only stored positions expire on a write.
  $noteChanges = @{}
  foreach ($step in $steps) {
    if ($step.step -ceq 'to-note') {
      $whole = Field-Range (Find-Field $doc $step.id).field
      $doc.TrackRevisions = Test-Tracked $whole $insertion
      $end = Skip-Deleted $doc $whole.Start
      if ($changes.Count) { $changes = $null }
      $note = $doc.Footnotes.Add($doc.Range($whole.End, $whole.End))
      $doc.TrackRevisions = $false
      $note.Range.FormattedText = $whole.FormattedText
      $null = $whole.Delete()
      if ($step.remove -and $end -ge $step.remove.Length) {
        $gap = $doc.Range($end - $step.remove.Length, $end)
        if ($gap.Text -ceq $step.remove) { $null = $gap.Delete() }
      }
      continue
    }
    $citations = @($step.citations)
    $note = (Find-Field $doc $citations[0].id).note
    $start = $note.Reference.Start
    $inserted = Test-Tracked $note.Reference $insertion
    if ($changes.Count) { $changes = $null }
    # Only an inserted reference needs a check inside the note.
    if ($inserted) {
      $story = $note.Range.StoryType
      if (!$noteChanges.ContainsKey($story)) {
        $noteChanges[$story] = Read-Revisions $doc $story
      }
    }
    # Last first, each at the place the note's mark had.
    for ($i = $citations.Count - 1; $i -ge 0; $i--) {
      $field = (Find-Field $doc $citations[$i].id).field
      $target = $doc.Range($start, $start)
      $whole = Field-Range $field
      $doc.TrackRevisions = $inserted -and !(Test-Tracked $whole $insertion $noteChanges[$story])
      $target.FormattedText = $whole.FormattedText
      $doc.TrackRevisions = $false
      if ($citations[$i].before) {
        $doc.TrackRevisions = $inserted
        $doc.Range($start, $start).InsertBefore($citations[$i].before)
        $doc.TrackRevisions = $false
      }
    }
    if ($inserted -and $noteChanges[$story].Count) { $noteChanges[$story] = $null }
    $note.Delete()
  }
}

# One request per line on standard input, one JSON answer per line on
# standard output, so a citation costs one PowerShell start.
$identity = $null
$placement = $null
$undo = $null
:requests while ($null -ne ($line = [Console]::In.ReadLine())) {
  try {
    $request = ConvertFrom-Json -InputObject $line
    # End the record we opened even if the active document has since changed.
    if ($request.action -ceq 'end') {
      if ($undo) {
        $undo.EndCustomRecord()
        $undo = $null
      }
      [Console]::Out.WriteLine('{"data":null}')
      [Console]::Out.Flush()
      continue
    }
    $word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
    if ($word.Documents.Count -lt 1) { [Console]::Out.WriteLine('{"nodocument":true}'); [Console]::Out.Flush(); continue }
    $window = $word.ActiveWindow
    $doc = $window.Document
    $switched = $identity -and $doc.FullName -cne $identity
    if ($request.action -ceq 'remove') {
      # What Ibis began is taken back in its document, whatever is in front now.
      $doc = @($word.Documents) | Where-Object { $_.FullName -ceq $identity } | Select-Object -First 1
      $switched = !$doc
    } elseif ($null -ne $request.window) {
      if (!('Ibis.WordFocus' -as [type])) {
        Add-Type -Namespace Ibis -Name WordFocus -MemberDefinition '
          [System.Runtime.InteropServices.DllImport("user32.dll")]
          public static extern System.IntPtr GetForegroundWindow();'
      }
      # Once its place is taken, the person may go to another app.
      $switched = $switched -or $window.Hwnd -ne $request.window -or
        ($request.action -in 'placement', 'placeholder' -and
          [Ibis.WordFocus]::GetForegroundWindow().ToInt32() -ne $request.window)
    }
    if ($switched) {
      [Console]::Out.WriteLine('{"switched":true}')
      [Console]::Out.Flush()
      continue
    }
    if ($request.action -in 'placement', 'placeholder', 'places', 'convert' -and
        ($doc.ReadOnly -or $doc.ProtectionType -ne -1)) {
      [Console]::Out.WriteLine('{"protected":true}')
      [Console]::Out.Flush()
      continue
    }
    $data = $null
    $changes = $null
    switch ($request.action) {
      # One Undo takes away everything a command wrote: the heading, the
      # field, its text and its formatting.
      'begin' {
        $record = $word.UndoRecord
        if (!$record.IsRecordingCustomRecord) {
          $record.StartCustomRecord('Ibis')
          $undo = $record
        }
      }
      'read' {
        $data = Read-Document $doc $request.pref
        if (!$identity) { $identity = $doc.FullName }
      }
      'placement' {
        $changes = Read-Revisions $doc 1 1
        $range = $window.Selection.Range
        $placement = @($window.Hwnd, $range.StoryType, $range.Start, $range.End)
        $data = Selection-Snapshot $doc $range $request.outline
      }
      'placeholder' {
        $range = $window.Selection.Range
        if (!$placement -or ($placement -join ',') -cne (@($window.Hwnd, $range.StoryType, $range.Start, $range.End) -join ',')) {
          [Console]::Out.WriteLine('{"switched":true}')
          [Console]::Out.Flush()
          continue requests # A plain one would only leave the switch.
        }
        $data = Add-Placeholder $doc $range $request
      }
      # Only the answer below may reach standard output: a stray value, such as the count
      # Range.Delete returns, would be read as the answer to this request.
      'remove' { $null = Without-Tracking $doc { Remove-Placeholder $doc $request } }
      'places' {
        $changes = Read-Revisions $doc 1 $request.ids.Count
        $data = @(Read-Places $doc $request.notes $request.ids)
        $measured = $request
        $seen = Seen-Places $doc $data $request.ids
      }
      'convert' {
        $changes = Read-Revisions $doc 1 $measured.ids.Count
        $now = @(Read-Places $doc $measured.notes $measured.ids)
        if ((Seen-Places $doc $now $measured.ids) -cne $seen) {
          [Console]::Out.WriteLine('{"changed":true}')
          [Console]::Out.Flush()
          continue requests
        }
        $null = Without-Tracking $doc { Move-Citations $doc $request.steps }
      }
      'write' {
        # The preferences go last, because Undo does not bring them back.
        $checked = @{}
        foreach ($edit in $request.edits) {
          $entry = Find-Field $doc $edit.id
          if (!$entry -or [string]$entry.field.Code.Text -cne $edit.expect -or
              [string]$entry.field.Result.Text -cne $edit.oldText) {
            [Console]::Out.WriteLine('{"changed":true}')
            [Console]::Out.Flush()
            continue requests
          }
          $checked[$edit.id] = $entry.field
        }
        $null = Without-Tracking $doc { Write-Edits $checked $request.edits }
        if ($null -ne $request.pieces) {
          Write-Preferences $doc $request.pref $request.pieces
        }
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
