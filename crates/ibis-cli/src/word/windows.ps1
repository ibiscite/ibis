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

# Word can briefly reject a call during cleanup. Retry only the setting,
# never the document edit, and check that the change stuck.
function Restore-Setting($target, $name, $value) {
  for ($attempt = 0; $attempt -lt 2; $attempt++) {
    try {
      $target.$name = $value
      if ($target.$name -eq $value) { return }
    } catch { if ($attempt) { throw } }
  }
  throw 'Word did not restore a setting.'
}

# While Track Changes is on, Word keeps a field's old code and text beside the
# new ones, and a citation that moved beside itself. So what Ibis rewrites is
# not tracked, as in Zotero, and tracking goes on again whatever happens. Text
# written inside a person's tracked insertion stays a part of that insertion.
function Without-Tracking($doc, [scriptblock]$work) {
  $tracked = $doc.TrackRevisions
  if ($null -eq $tracked) { throw 'Cannot read Track Changes.' }
  try {
    if ($tracked) { $doc.TrackRevisions = $false }
    & $work
  } finally {
    try {
      if ($doc.TrackRevisions -ne $tracked) { Restore-Setting $doc TrackRevisions $tracked }
    } catch { $script:trackingOff = $true; throw }
  }
}

# Never leave Word waiting for another request with painting turned off.
function Write-Batch($word, $doc, [scriptblock]$work) {
  $updating = $word.ScreenUpdating
  try {
    if ($updating) { $word.ScreenUpdating = $false }
    Without-Tracking $doc $work
  } finally {
    if ($updating) {
      if ($timer) { $beforePaint = $timer.ElapsedMilliseconds }
      Restore-Setting $word ScreenUpdating $true
      if ($timer) { $times.repaint = $timer.ElapsedMilliseconds - $beforePaint }
    }
  }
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

function Read-Fields($fields, $prefix, $note, $at, $entries, $owner) {
  $revised = $null -eq $changes -or $changes.Count
  $count = $fields.Count
  for ($i = 1; $i -le $count; $i++) {
    $field = $fields.Item($i)
    $range = $field.Code
    $code = [string]$range.Text
    # A citation the person deleted is gone, though Word still counts it.
    if ($code.Contains('ZOTERO_') -and !($revised -and (Test-Tracked (Field-Range $field) $deletion))) {
      $position = if ($note) { $at } else { $range.Start }
      $result = $field.Result
      $id = "$prefix$i"
      $item = @{ id = $id; at = $position; note = $note; code = $code; text = [string]$result.Text; held = Test-Held $result }
      if ($null -ne $entries) {
        $entries[$id] = @{ field = $field; owner = $owner; count = $count; item = $item; code = $range; result = $result }
      }
      $item
    }
  }
}

function Read-Document($doc, $pref, $entries) {
  $fields = @(
    $changes = Read-Revisions $doc 1
    Read-Fields $doc.Fields 'b' 0 $null $entries
    foreach ($kind in 'n', 'e') {
      if ($kind -eq 'n') { $notes = $doc.Footnotes } else { $notes = $doc.Endnotes }
      $count = $notes.Count
      if (!$count) { continue }
      $story = if ($kind -eq 'n') { 2 } else { 3 }
      $changes = Read-Revisions $doc $story
      for ($j = 1; $j -le $count; $j++) {
        $note = $notes.Item($j)
        $owner = @{ note = $note; reference = $note.Reference; range = $note.Range }
        Read-Fields $owner.range.Fields "$kind$j." $j $owner.reference.Start $entries $owner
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

function Test-EditsCurrent($index, $edits) {
  foreach ($edit in $edits) {
    $item = $index[$edit.id].item
    if (!$item -or !$item.code.Equals($edit.expect) -or !$item.text.Equals($edit.oldText)) { return $false }
    # A move can expose a new partial revision without changing the text.
    if ($item.held -and !$edit.codeOnly) { return $false }
  }
  $true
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
  $range.Collapse(0)
  $paragraph = $range.Paragraphs.Item(1)
  $headings = @()
  if ($outline) {
    $headings = @(foreach ($item in $doc.Paragraphs) {
      if ($item.OutlineLevel -lt 10) { Paragraph-Snapshot $item }
    })
  }
  @{
    selection = $kind
    paragraph = Paragraph-Snapshot $paragraph
    previous = Paragraph-Snapshot ($paragraph.Previous(1))
    next = Paragraph-Snapshot ($paragraph.Next(1))
    outline = $headings
    preceding = Read-Before $doc $paragraph.Range.Start $range.Start
  }
}

function Add-Placeholder($doc, $range, $request) {
  $range.Collapse(0)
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

# A mixed property (wdUndefined) needs setting too. Keep everything else,
# including the person's typeface and size.
$styles = @{ i = 'Italic'; b = 'Bold'; c = 'SmallCaps'; u = 'Underline'; p = 'Superscript'; s = 'Subscript' }
function Set-Look($range, $flags) {
  $font = $range.Font
  foreach ($flag in $styles.Keys) {
    $property = $styles[$flag]
    $wanted = if (!$flags.Contains($flag)) { 0 } elseif ($flag -eq 'u') { 1 } else { -1 }
    if ($font.$property -ne $wanted) { $font.$property = $wanted }
  }
}

function Write-Edits($index, $edits) {
  foreach ($edit in $edits) {
    $field = $index[$edit.id].field
    # Earlier writes may have taken time or moved this field since the scan.
    $code = $field.Code
    if (!$edit.expect.Equals([string]$code.Text)) { throw 'A citation changed during the write.' }
    if (!$edit.codeOnly) {
      $result = $field.Result
      if (!$edit.oldText.Equals([string]$result.Text)) { throw 'A citation changed during the write.' }
    }
    if (!$edit.code.Equals($edit.expect)) {
      $code.Text = $edit.code
      if (!$edit.codeOnly) {
        $result = $field.Result
        if (!$edit.oldText.Equals([string]$result.Text)) { throw 'The field result changed with its code.' }
      }
    }
    if ($edit.codeOnly) { continue }
    if (!$edit.text.Equals($edit.oldText)) {
      $result.Text = $edit.text
      $result = $field.Result
      if (!$edit.text.Equals([string]$result.Text)) { throw 'Word did not keep the new result.' }
    }
    if (!$edit.text.Length) { continue }
    if ($null -ne $edit.indent) {
      $paragraph = $result.ParagraphFormat
      if ($paragraph.LeftIndent -ne $edit.indent.left_points) { $paragraph.LeftIndent = $edit.indent.left_points }
      if ($paragraph.FirstLineIndent -ne $edit.indent.first_line_points) { $paragraph.FirstLineIndent = $edit.indent.first_line_points }
    }
    # A plain or uniformly styled citation needs no subranges.
    if (!$edit.spans.Count) { Set-Look $result ''; continue }
    $first = $edit.spans[0]
    if ($edit.spans.Count -eq 1 -and !$first[0] -and $first[1] -eq $edit.text.Length) {
      Set-Look $result $first[2]
      continue
    }
    Set-Look $result ''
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

# Read between the fields. Word can display field codes, and prose can
# repeat a citation's exact text. An unreadable gap must keep the note.
function Read-Outside($rest, $group, $index) {
  $end = $rest.End
  $outside = ''
  foreach ($id in $group) {
    $entry = $index[$id]
    $rest.End = $entry.code.Start - 1
    $part = $rest.Text
    if (!$part -and $rest.Start -lt $rest.End) { return $null }
    $outside += [string]$part
    $rest.SetRange($entry.result.End + 1, $end)
  }
  $part = $rest.Text
  if (!$part -and $rest.Start -lt $rest.End) { return $null }
  $outside + [string]$part
}

# What stands around the citations a restyle would move, in document order:
# each in the text, or those of one note together.
function Read-Places($doc, $notes, $ids, $index) {
  $footnotes = $doc.Footnotes.Count
  $groups = [ordered]@{}
  foreach ($id in $ids) {
    $key = if ($notes) { $id } else { $id.Split('.')[0] }
    $groups[$key] += @($id)
  }
  foreach ($group in $groups.Values) {
    $first = $index[$group[0]]
    $owner = $first.owner
    $at = if ($owner) { $owner.reference } else { $first.code }
    $start = if ($owner) { $first.item.at } else { $first.item.at - 1 }
    $outside = $null
    # A note with another field, such as a cross-reference, stays.
    if ($owner -and $first.count -eq $group.Count) {
      $owner.text = $owner.range.Text
      if ($null -ne $owner.text) { $outside = Read-Outside $owner.range.Duplicate $group $index }
    }
    @{
      ids = @($group)
      before = Read-Kept $doc $at.Paragraphs.Item(1).Range.Start $start
      notes_before = if ($footnotes) { $doc.Range(0, $start).Footnotes.Count } else { 0 }
      outside = $outside
    }
  }
}

# Include field positions so that a change in the order of notes and body
# fields cannot pass unnoticed. This string never leaves the process.
function Document-State($snapshot) {
  ConvertTo-Json -InputObject @($snapshot.pieces, $snapshot.fields, $snapshot.notes) -Depth 5 -Compress
}

# A copy can take long enough for the person to edit the original. Never
# delete a source whose code or displayed words changed in the meantime.
function Assert-Source($entry) {
  if (!$entry.item.code.Equals([string]$entry.code.Text) -or
      !$entry.item.text.Equals([string]$entry.result.Text)) { throw 'The source changed during the move.' }
}

# Carries out the engine's steps. A moved field keeps its code, text and
# formatting, and stays a tracked insertion if it was one: with its new mark or
# space untracked, rejecting the insertion would leave those behind.
function Move-Citations($doc, $steps, $index) {
  # Tracking is off except when carrying an existing insertion. Empty
  # stories stay empty. Only stored positions expire on a write.
  $noteChanges = @{}
  $footnotes = $doc.Footnotes
  $noteTimer = if ($timer) { [Diagnostics.Stopwatch]::new() }
  foreach ($step in $steps) {
    if ($step.step -ceq 'to-note') {
      $entry = $index[$step.id]
      $whole = $entry.code.Duplicate
      $start = $entry.code.Start - 1
      $last = $entry.result.End + 1
      $whole.SetRange($start, $last)
      $inserted = Test-Tracked $whole $insertion
      $end = Skip-Deleted $doc $start
      if ($changes.Count) { $changes = $null }
      if ($inserted) { $doc.TrackRevisions = $true }
      $target = $doc.Range($last, $last)
      if ($noteTimer) { $noteTimer.Start() }
      $note = $footnotes.Add($target)
      if ($noteTimer) { $noteTimer.Stop() }
      if ($inserted) { $doc.TrackRevisions = $false }
      # Adding a reference at the right boundary can extend the live range.
      $whole.SetRange($start, $last)
      $copy = $whole.FormattedText
      if ($null -eq $copy) { throw 'Cannot read the source.' }
      $note.Range.FormattedText = $copy
      Assert-Source $entry
      if ($whole.Start -ne $entry.code.Start - 1 -or $whole.End -ne $entry.result.End + 1) {
        throw 'The source moved during the copy.'
      }
      if (!$whole.Delete()) { throw 'Word did not remove the source.' }
      if ($step.remove -and $end -ge $step.remove.Length) {
        $gap = $doc.Range($end - $step.remove.Length, $end)
        if ($gap.Text -ceq $step.remove) { $null = $gap.Delete() }
      }
      continue
    }
    $citations = @($step.citations)
    $owner = $index[$citations[0].id].owner
    $note = $owner.note
    $reference = $owner.reference
    $start = $reference.Start
    $inserted = Test-Tracked $reference $insertion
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
      $entry = $index[$citations[$i].id]
      $target = $doc.Range($start, $start)
      $whole = $entry.code.Duplicate
      $whole.SetRange($entry.code.Start - 1, $entry.result.End + 1)
      $track = $inserted -and !(Test-Tracked $whole $insertion $noteChanges[$story])
      if ($track) { $doc.TrackRevisions = $true }
      $copy = $whole.FormattedText
      if ($null -eq $copy) { throw 'Cannot read the source.' }
      $target.FormattedText = $copy
      if ($track) { $doc.TrackRevisions = $false }
      if ($citations[$i].before) {
        if ($inserted) { $doc.TrackRevisions = $true }
        $doc.Range($start, $start).InsertBefore($citations[$i].before)
        if ($inserted) { $doc.TrackRevisions = $false }
      }
    }
    if ($inserted -and $noteChanges[$story].Count) { $noteChanges[$story] = $null }
    foreach ($citation in $citations) { Assert-Source $index[$citation.id] }
    if (!$owner.text.Equals($note.Range.Text)) { throw 'The note changed during the move.' }
    if ($noteTimer) { $noteTimer.Start() }
    $note.Delete()
    if ($noteTimer) { $noteTimer.Stop() }
  }
  if ($noteTimer) { $times.notes = $noteTimer.ElapsedMilliseconds }
}

# UndoRecord belongs to the application. Another add-in can start or nest
# its own record between requests on the very same object.
function Assert-Undo($record) {
  if (!$record.IsRecordingCustomRecord -or $record.CustomRecordLevel -ne 1 -or
      $record.CustomRecordName -cne 'Ibis') { throw 'Word stopped recording the edit.' }
}

function Close-Undo($record) {
  Assert-Undo $record
  $record.EndCustomRecord()
  if ($record.IsRecordingCustomRecord -ne $false) { throw 'Word did not finish the edit.' }
}

# One request per line on standard input, one JSON answer per line on
# standard output, so a citation costs one PowerShell start.
$identity = $null
$placement = $null
$undo = $null
:requests while ($null -ne ($line = [Console]::In.ReadLine())) {
  $trackingOff = $writing = $keepIndex = $false
  $times = @{}
  $timer = if ($env:IBIS_OPERATION_TIMINGS -ceq '1') { [Diagnostics.Stopwatch]::StartNew() }
  try {
    $request = ConvertFrom-Json -InputObject $line
    # End the record we opened even if the active document has since changed.
    if ($request.action -ceq 'end') {
      if ($undo) {
        Close-Undo $undo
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
    if ($request.action -in 'begin', 'placement', 'placeholder', 'places', 'convert', 'write' -and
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
        if ($record.IsRecordingCustomRecord -ne $false) { throw 'Word is already recording an edit.' }
        $record.StartCustomRecord('Ibis')
        $undo = $record
      }
      'read' {
        $index = @{}
        $data = Read-Document $doc $request.pref $index
        $state = Document-State $data
        if (!$identity) { $identity = $doc.FullName }
        $keepIndex = $true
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
        Assert-Undo $undo
        $data = Add-Placeholder $doc $range $request
      }
      # Only the answer below may reach standard output: a stray value, such as the count
      # Range.Delete returns, would be read as the answer to this request.
      'remove' {
        Assert-Undo $undo
        $null = Without-Tracking $doc { Remove-Placeholder $doc $request }
      }
      'places' {
        # Use the engine's original read. Convert checks it and these places
        # again before moving anything.
        $changes = Read-Revisions $doc 1 $request.ids.Count
        $data = @(Read-Places $doc $request.notes $request.ids $index)
        $measured = $request
        $seen = ConvertTo-Json -InputObject $data -Depth 5 -Compress
      }
      { $_ -in 'convert', 'write' } {
        # Check every field and preference before touching any, and use only
        # the live fields from this scan. A move invalidates the whole index.
        $index = @{}
        $current = Read-Document $doc $request.pref $index
        if (!$state.Equals((Document-State $current)) -or !(Test-EditsCurrent $index $request.edits)) {
          [Console]::Out.WriteLine('{"changed":true}')
          [Console]::Out.Flush()
          continue requests
        }
      }
      'convert' {
        $changes = Read-Revisions $doc 1 $measured.ids.Count
        $now = @(Read-Places $doc $measured.notes $measured.ids $index)
        if (!$seen.Equals((ConvertTo-Json -InputObject $now -Depth 5 -Compress))) {
          [Console]::Out.WriteLine('{"changed":true}')
          [Console]::Out.Flush()
          continue requests
        }
        if ($timer) { $times.check = $timer.ElapsedMilliseconds; $timer.Restart() }
        Assert-Undo $undo
        $writing = $true
        $null = Write-Batch $word $doc { Move-Citations $doc $request.steps $index }
        if ($timer) { $times.move = $timer.ElapsedMilliseconds }
      }
      'write' {
        # The preferences go last, because Undo does not bring them back.
        if ($timer) { $times.check = $timer.ElapsedMilliseconds; $timer.Restart() }
        Assert-Undo $undo
        $writing = $true
        $null = Write-Batch $word $doc { Write-Edits $index $request.edits }
        if ($timer) { $times.format = $timer.ElapsedMilliseconds; $timer.Restart() }
        if ($null -ne $request.pieces) {
          Write-Preferences $doc $request.pref $request.pieces
          if ($timer) { $times.preferences = $timer.ElapsedMilliseconds }
        }
      }
    }
    $json = ConvertTo-Json -InputObject @{ data = $data; times = $times } -Depth 8 -Compress
    [Console]::Out.WriteLine($json)
  } catch {
    # COM messages may contain document data. Return only the HRESULT, and
    # whether the selection was outside the main text.
    if ($trackingOff) {
      [Console]::Out.WriteLine('{"trackingOff":true}')
    } elseif ($writing) {
      [Console]::Out.WriteLine('{"unconfirmed":true}')
    } elseif ([string]$_.Exception.Message -ceq 'Place the selection in the main text.') {
      [Console]::Out.WriteLine('{"selection":true}')
    } else {
      $failure = $_.Exception
      while ($failure -and $failure -isnot [Runtime.InteropServices.COMException]) {
        $failure = $failure.InnerException
      }
      $code = if ($failure) { [string]$failure.ErrorCode } else { 'null' }
      [Console]::Out.WriteLine('{"error":' + $code + '}')
    }
  } finally {
    # Only places can reuse a read. Even a failed move invalidates live ranges.
    if (!$keepIndex) { $index = $null }
  }
  [Console]::Out.Flush()
}
