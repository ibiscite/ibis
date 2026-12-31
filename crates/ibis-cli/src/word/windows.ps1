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
    if ($tracked) {
      $doc.TrackRevisions = $false
      if ($doc.TrackRevisions -ne $false) { throw 'Cannot pause Track Changes.' }
    }
    & $work
  } finally {
    try {
      Restore-Setting $doc TrackRevisions $tracked
    } catch { $script:trackingOff = $true; throw }
  }
}

# Never leave Word waiting for another request with painting turned off.
function Write-Batch($word, $doc, [scriptblock]$work) {
  if ($timer) { $beforeBatch = $timer.ElapsedMilliseconds }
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
    if ($timer) { $times.batch = $timer.ElapsedMilliseconds - $beforeBatch }
  }
}

# Tracked changes by what they do to the text: moved text is deleted in one
# place and inserted in another.
$deletion = 2, 14
$insertion = 1, 15
# Use the same complete positions for a story scan and a final live check.
function Read-RevisionPositions($items, $count) {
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
  if ($list.Count -ne $count) { throw 'Incomplete revision list.' }
  return ,$list
}

# A null list means ask Word at each range. An empty list needs no more
# questions. Positions belong to one story, and only until the next write.
$changes = $null
# On 124 fields, 14 revisions cost 2.8 s to list vs 26.8 s by range.
# Budget about 0.2 s per revision and 0.2 s per field until measured higher.
$revisionsPerField = 1
function Read-Revisions($doc, $story, $queries = $null, $survey = $null) {
  if ($timer) { $beforeRevisions = $timer.ElapsedMilliseconds }
  if ($null -ne $survey) { $survey[$story] = @{ count = $null } }
  try {
    $body = $doc.StoryRanges.Item($story)
    $items = $body.Revisions
    $count = $items.Count
    if ($null -eq $items -or $count -isnot [int] -or $count -lt 0) { return $null }
    # A move checks several ranges per field. Share even a long list across
    # the scan and measurement, keeping the count if a position is unreadable.
    if ($null -ne $survey) { $survey[$story].count = $count }
    if (!$count) {
      if ($null -ne $survey) { $survey[$story].items = @() }
      return ,@()
    }
    if ($null -eq $survey) {
      if ($null -eq $queries) { $queries = $body.Fields.Count }
      if ($count -gt $queries * $revisionsPerField) { return $null }
    }
    $list = Read-RevisionPositions $items $count
    if ($null -ne $survey) { $survey[$story].items = $list }
    return ,$list
  } catch { return $null } finally {
    if ($timer) { $times.revisions += $timer.ElapsedMilliseconds - $beforeRevisions }
  }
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
function Test-Held($range, $items = $changes) {
  if ($null -ne $items -and !$items.Count) { return $false }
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

# The comment text never leaves Word. Its scope is local to this story.
function Read-Comments($doc, $story) {
  foreach ($comment in $doc.StoryRanges.Item($story).Comments) {
    $anchor = $comment.Scope
    $start = $anchor.Start
    $end = $anchor.End
    if ($start -isnot [int] -or $end -isnot [int] -or $start -lt 0 -or $end -lt $start) {
      throw 'Missing comment position.'
    }
    @{ start = $start; end = $end }
  }
}

function Test-Commented($range) {
  if (!$comments.Count) { return $false }
  $lo = $range.Start
  $hi = $range.End
  foreach ($span in $comments) {
    if ($span.end -gt $lo -and $span.start -lt $hi) { return $true }
  }
  $false
}

function Read-Fields($fields, $prefix, $note, $at, $entries, $owner) {
  $revised = $null -eq $changes -or $changes.Count
  $count = $fields.Count
  $last = $null
  for ($i = 1; $i -le $count; $i++) {
    $field = $fields.Item($i)
    $range = $field.Code
    $code = [string]$range.Text
    # Word lists a field inside a citation right after it. A link is such a
    # field. Ibis writes none, so it is the person's and new text would lose it.
    $cites = $code -cmatch '^\s*(?:ADDIN )?ZOTERO_(?:ITEM|BIBL) '
    if ($cites) { $last = $null }
    elseif ($last) {
      if ($null -eq $last.end) { $last.end = $last.result.End }
      if ($range.Start -lt $last.end) {
        if (!$last.item.held -and $code -match '^\s*HYPERLINK\b') { $last.item.cause = 'link' }
        $last.item.held = $true
      } else { $last = $null }
    }
    # A citation the person deleted is gone, though Word still counts it.
    if ($null -ne $entries -and $code -match '^\s*(?:NOTEREF|REF|PAGEREF)\s+"?([\w]+)') {
      $entries.links += @($Matches[1])
    }
    if ($code.Contains('ZOTERO_')) {
      $result = $field.Result
      if ($revised -and (Test-Tracked (Field-Range $range $result) $deletion)) { continue }
      $position = if ($note) { $at } else { $range.Start }
      $id = "$prefix$i"
      $text = [string]$result.Text
      $cause = if (Test-Commented $result) { 'comment' }
        # Word shows a picture as either mark. The slash can also be a person's.
        elseif ($text.Contains([char]1) -or ($text.Contains('/') -and $result.InlineShapes.Count)) { 'picture' }
        elseif ($text.Contains([char]2)) { 'note' }
        elseif (Test-Held $result) { 'revision' }
      $item = @{ id = $id; at = $position; note = $note; code = $code; text = $text; held = [bool]$cause; cause = $cause }
      if ($null -ne $entries) {
        $entries[$id] = @{ field = $field; owner = $owner; count = $count; item = $item; code = $range; result = $result }
      }
      if ($cites) { $last = @{ item = $item; result = $result; end = $null } }
      $item
    }
  }
}

function Read-Document($doc, $pref, $entries, $survey = $null) {
  if ($timer) { $beforeScan = $timer.ElapsedMilliseconds }
  $fields = @(
    $changes = Read-Revisions $doc 1 -survey $survey
    $comments = @(Read-Comments $doc 1)
    Read-Fields $doc.Fields 'b' 0 $null $entries
    foreach ($kind in 'n', 'e') {
      if ($kind -eq 'n') { $notes = $doc.Footnotes } else { $notes = $doc.Endnotes }
      $count = $notes.Count
      $story = if ($kind -eq 'n') { 2 } else { 3 }
      if (!$count) {
        # Word has no footnote story until we add the first note.
        if ($null -ne $survey -and $story -eq 2) { $survey[2] = @{ count = 0; items = @() } }
        continue
      }
      $comments = @(Read-Comments $doc $story)
      $changes = Read-Revisions $doc $story -survey $survey
      for ($j = 1; $j -le $count; $j++) {
        $note = $notes.Item($j)
        $owner = @{ note = $note; reference = $note.Reference; range = $note.Range; story = $story }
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
  if ($timer) { $times.scan = $timer.ElapsedMilliseconds - $beforeScan }
}

function Test-EditsCurrent($index, $edits) {
  foreach ($edit in $edits) {
    if ($edit.id -ceq "pending") { continue }
    $item = $index[$edit.id].item
    if (!$item -or !$item.code.Equals($edit.expect) -or !$item.text.Equals($edit.oldText)) { return $false }
    # A move can expose a new partial revision without changing the text.
    if ($item.held -and !$edit.codeOnly) { return $false }
  }
  $true
}

# Word takes reading a paragraph's own OutlineLevel for a change of it: Undo
# then selects the paragraph, and the next letter replaces it.
function Outline-Level($paragraph) {
  [int]$paragraph.Range.ParagraphFormat.OutlineLevel
}

function Paragraph-Snapshot($paragraph) {
  if ($null -eq $paragraph) { return $null }
  @{ text = [string]$paragraph.Range.Text; style = [string]$paragraph.Style.NameLocal; outline_level = (Outline-Level $paragraph) }
}

# The text before a place, for the space a citation needs there. After a raised
# citation it ends in a note's mark, so the next number stays apart from it:
# 1 and 2 would read as 12.
function Read-Before($doc, $start, $end) {
  $text = Read-Kept $doc $start $end
  $fields = $doc.Range($start, $end).Fields
  if ($fields.Count) {
    $last = $fields.Item($fields.Count)
    if ((Field-Range $last.Code $last.Result).End -eq $end -and $last.Result.End -gt $last.Result.Start -and
        ([string]$last.Code.Text).Contains('ZOTERO_ITEM') -and $last.Result.Characters.Last.Font.Superscript) {
      $text += [string][char]2
    }
  }
  $text
}

function Read-Prefix($doc, $range, $begin, $limit) {
  if ($range.StoryType -eq 1) { return Read-Before $doc $begin $limit }
  $prefix = $range.Duplicate
  $prefix.SetRange($begin, $limit)
  [string]$prefix.Text
}

# Use the saved story, even if typing moved the live selection elsewhere.
function At-Point($doc, $story, $at) {
  if ($story -eq 1) { return $doc.Range($at, $at) }
  $place = $doc.StoryRanges.Item($story).Duplicate
  $place.SetRange($at, $at)
  return $place
}

function Selection-Snapshot($doc, $range, $outline) {
  if ($range.StoryType -notin 1,2,3 -or ($outline -and $range.StoryType -ne 1)) { throw 'Place the selection in the main text.' }
  $kind = if ($range.Start -eq $range.End) { 'caret' } else { 'range' }
  $points = @{ start = $range.Start; end = $range.End; enclosing = 0; field = $null; story = ""; fieldsBefore = 0 }
  $range.Collapse(0)
  $prefixEnd = $range.Start
  $paragraph = $range.Paragraphs.Item(1)
  $bucket = $doc
  if ($range.StoryType -ne 1) {
    $foot = $range.StoryType -eq 2
    $notes = if ($foot) { ,$doc.Footnotes } else { ,$doc.Endnotes }
    for ($n = 1; $n -le $notes.Count; $n++) {
      $note = $notes.Item($n)
      $bucket = $note.Range
      if ($bucket.Start -le $points.start -and $points.end -le $bucket.End) {
        $points.story = if ($foot) { "n$n" } else { "e$n" }
        $points.anchor = $note.Reference.Start
        break
      }
    }
    if (!$points.story) { throw 'No note at this place.' }
  }
  $headings = @()
  if ($outline) {
    $headings = @(foreach ($item in $doc.Paragraphs) {
      if ((Outline-Level $item) -lt 10) { Paragraph-Snapshot $item }
    })
  }
  foreach ($field in $bucket.Fields) {
    if ($field.Code.Start -gt $points.end) { break }
    if ($field.Result.End -lt $points.end) { $points.fieldsBefore++ }
    if ($points.end -le $field.Result.End) {
      $points.enclosing++
      if (!$points.story -and !$outline -and $field.Code.Start -gt $paragraph.Range.Start -and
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
  if ($points.start -lt $points.end -and $points.start -ge $paragraph.Range.Start -and !$points.enclosing) {
    $points.left = Read-Prefix $doc $range $paragraph.Range.Start $points.start
  }
  $points.notesBefore = if ($points.story) { $points.anchor } else { $doc.Range(0, $points.end).Footnotes.Count }
  @($points, @{
    selection = $kind
    paragraph = Paragraph-Snapshot $paragraph
    previous = Paragraph-Snapshot ($paragraph.Previous(1))
    next = Paragraph-Snapshot ($paragraph.Next(1))
    outline = $headings
    preceding = Read-Prefix $doc $range $paragraph.Range.Start $prefixEnd
  })
}

# Whether the cursor still waits where the citation goes. Someone who typed
# on has carried it along, and someone who went elsewhere keeps their place.
function Test-CursorWaits($doc, $range, $at) {
  $live = $doc.ActiveWindow.Selection
  $live.StoryType -eq $range.StoryType -and $live.End -eq $at
}

# Word takes the cursor along into a new note, and the next letter would land
# there. Give it back to where the person was writing, behind the new mark if
# they waited right there.
function Add-Note($doc, $at) {
  $point = $at.Start
  $place = $doc.ActiveWindow.Selection.Range
  $here = $place.StoryType -eq 1 -and $place.Start -eq $point -and $place.End -eq $point
  $note = $doc.Footnotes.Add($at)
  $live = $doc.ActiveWindow.Selection
  $taken = $live.StoryType -eq 2 -and $live.InRange($note.Range)
  if ($here -and ($taken -or ($live.StoryType -eq 1 -and $live.End -eq $point))) { Move-Past $note }
  elseif ($taken) { $place.Select() }
  return $note
}

function Move-Past($note, $field) {
  $after = if ($note) { $note.Reference.Duplicate } else { $field.Result.Duplicate }
  if ($note) { $after.Collapse(0) } else { $after.SetRange($after.End + 1, $after.End + 1) }
  $after.Select()
}

function Add-Citation($doc, $range, $request, $edit, $pinned) {
  $inNote = $false
  $range.Collapse(0)
  if ($range.Start -ne $request.point) { $range.SetRange($request.point, $request.point) }
  foreach ($step in $request.steps) {
    switch ($step.step) {
      'paragraph-after' {
        $paragraph = $range.Paragraphs.Item(1).Range
        $paragraph.InsertParagraphAfter()
        $range = $paragraph.Paragraphs.Last.Range
        $range.Collapse(1)
      }
      'paragraph-before' {
        $start = $range.Start
        $text = [string]$step.text + "`r"
        $doc.Range($start, $start).InsertBefore($text)
        $inserted = $doc.Range($start, $start + $text.Length)
        $inserted.Paragraphs.Item(1).Style = [int]$step.style
        $range = $doc.Range($inserted.End, $inserted.End)
      }
      'set-style' { $range.Paragraphs.Item(1).Style = [int]$step.id }
      'insert-text' {
        $range.InsertAfter([string]$step.text)
        $range.Collapse(0)
      }
      'insert-field' { $inNote = $step.footnote }
    }
  }
  $note = $field = $null
  $point = $range.Start
  try {
    if ($inNote) {
      $note = Add-Note $doc $range
      $range = $note.Range
      $range.Collapse(0)
    }
    # A new ADDIN lacks a writable result range on Windows. Start with a
    # QUOTE, then set the ADDIN code, as Zotero does. An empty quotation has
    # no result at all, and the text would land beside the field. The result
    # is literal document text, never part of an instruction.
    $quoted = '"x"'
    $waits = $pinned -and (Test-CursorWaits $doc $(if ($note) { $note.Reference } else { $range }) $request.point)
    $field = $range.Fields.Add($range, [ref]35, [ref]$quoted, [ref]$true)
    # Word leaves the cursor before what is put in there. Step past the field
    # at once, so that the next letter follows the citation.
    if ($waits) { Move-Past $note $field }
    if ($field.Result.Text -cne 'x') { throw 'The new result changed.' }
    $field.Code.Text = $edit.code
    if (!$edit.code.Equals([string]$field.Code.Text) -or $field.Result.Text -cne 'x') { throw 'The new field changed.' }
    $field.Result.Text = $edit.text
    if (!$edit.code.Equals([string]$field.Code.Text) -or !$edit.text.Equals([string]$field.Result.Text)) {
      throw 'Word did not keep the new field.'
    }
  } catch {
    if ($field) {
      $instruction = ([string]$field.Code.Text).Trim()
      if (($instruction -cne $edit.code.Trim() -and $instruction -notmatch '^QUOTE\s+"x"(\s+\\\*\s+MERGEFORMAT)?$') -or
          ([string]$field.Result.Text -cnotin @('', 'x', $edit.text))) { throw }
    }
    if ($note -and $note.Reference.Start -eq $point -and (Test-FreeMark $note.Reference @())) {
      $body = $note.Range
      if (!(Test-Plain $body)) { throw }
      if (!$field -and !$body.Fields.Count -and (Test-NotePrefix $body.Text)) {
        $note.Delete()
      } elseif ($field -and $body.Fields.Count -eq 1 -and $body.End -eq $field.Result.End + 1) {
        $outside = Read-Outside $body.Duplicate @('new') @{ new = @{code=$field.Code; result=$field.Result} }
        if ($null -ne $outside -and (Test-NotePrefix $outside)) { $note.Delete() }
      }
    } elseif (!$inNote -and $field -and $field.Code.Start -eq $point + 1 -and
              (Test-Plain (Field-Range $field.Code $field.Result))) { $field.Delete() }
    throw
  }
  if (!$pinned) { Move-Past $note $field }
  return $field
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

# The scan's revision positions expire with the first write. Even with the
# same words, a result can now be partly revised or its field deleted.
function Assert-EditableResult($code, $result, $expected) {
  if (!$expected.Equals([string]$result.Text)) { throw 'A citation changed during the write.' }
  $items = $result.Revisions
  $count = $items.Count
  if ($null -eq $items -or $count -isnot [int] -or $count -lt 0) { throw 'Cannot read revisions.' }
  if (!$count) { return }
  $list = Read-RevisionPositions $items $count
  # Test the positions we validated, without asking Word to read them twice.
  $begin = $code.Start
  $lo = $result.Start
  $hi = $result.End
  if ($begin -isnot [int] -or $lo -isnot [int] -or $hi -isnot [int] -or
      $begin -lt 1 -or $lo -lt $begin -or $hi -lt $lo) { throw 'Missing field position.' }
  $whole = @{ Start = $begin - 1; End = $hi + 1 }
  if ((Test-Held @{ Start = $lo; End = $hi } $list) -or (Test-Tracked $whole $deletion $list)) {
    throw 'A citation was revised during the write.'
  }
}

function Test-NotePrefix([string]$text) {
  $mark = [string][char]2
  !$text.Length -or $text.Equals(' ') -or $text.Equals($mark) -or $text.Equals($mark + ' ')
}

# The heading Ibis wrote right above a list, while it still says so.
function Write-Heading($doc, $field, $heading) {
  $start = $doc.Range($field.Code.Start, $field.Code.Start).Paragraphs.Item(1).Range.Start
  if ($start -eq 0) { return }
  $range = $doc.Range($start - 1, $start - 1).Paragraphs.Item(1).Range
  if (!([string]$range.Text).Equals($heading.was + "`r") -or !(Test-Plain $range) -or $range.Fields.Count) { return }
  if ($heading.now) {
    $range.SetRange($range.Start, $range.End - 1)
    $range.Text = $heading.now
  } else { [void]$range.Delete() }
}

function Write-Edits($doc, $index, $edits) {
  foreach ($edit in $edits) {
    $field = $index[$edit.id].field
    # Earlier writes may have taken time or moved this field since the scan.
    $code = $field.Code
    if (!$edit.expect.Equals([string]$code.Text)) { throw 'A citation changed during the write.' }
    if (!$edit.codeOnly) {
      $result = $field.Result
      Assert-EditableResult $code $result $edit.oldText
    }
    if ($edit.heading) { Write-Heading $doc $field $edit.heading }
    if ($edit.code -ceq '') {
      $owner = $index[$edit.id].owner
      if ($edit.removeNote -and $owner) {
        $links = @(foreach ($name in $index.links) {
          if ($doc.Bookmarks.Exists($name)) { $doc.Bookmarks.Item($name).Range }
        })
        $body = $owner.note.Range
        if ($body.Fields.Count -eq 1 -and (Test-Plain $body) -and (Test-FreeMark $owner.reference $links)) {
          $outside = Read-Outside $body.Duplicate @($edit.id) $index
          if ($null -ne $outside -and $body.End -eq $result.End + 1 -and (Test-NotePrefix $outside) -and
              $edit.expect.Equals([string]$field.Code.Text) -and $edit.oldText.Equals([string]$field.Result.Text)) {
            $owner.note.Delete()
            continue
          }
        }
        Assert-EditableResult $field.Code $field.Result $edit.oldText
        if (!$edit.expect.Equals([string]$field.Code.Text)) { throw 'A citation changed during the write.' }
      }
      $field.Delete()
      continue
    }
    if (!$edit.code.Equals($edit.expect)) {
      $code.Text = $edit.code
      if (!$edit.codeOnly) {
        $result = $field.Result
        Assert-EditableResult $code $result $edit.oldText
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
function Field-Range($code, $result) {
  $range = $code.Duplicate
  $range.SetRange($code.Start - 1, $result.End + 1)
  $range
}

# Read between the fields. Word can display field codes, and prose can
# repeat a citation's exact text. An unreadable gap must keep the note.
function Read-Outside($rest, $group, $index) {
  $start = $rest.Start
  $end = $rest.End
  if ($start -isnot [int] -or $end -isnot [int]) { return $null }
  $outside = ''
  foreach ($id in $group) {
    $entry = $index[$id]
    $left = $entry.code.Start
    $right = $entry.result.End
    if ($left -isnot [int] -or $right -isnot [int] -or $left -le $start -or
        $right -lt $left -or $right -ge $end) { return $null }
    if ($start -lt $left - 1) {
      $rest.SetRange($start, $left - 1)
      $part = $rest.Text
      if (!$part) { return $null }
      $outside += [string]$part
    }
    $start = $right + 1
  }
  if ($start -eq $end) { return $outside }
  $rest.SetRange($start, $end)
  $part = $rest.Text
  if (!$part) { return $null }
  $outside + [string]$part
}

# Word decides whether a revision touching a boundary belongs to the range.
# Include collapsed revisions and formatting changes of every kind.
function Test-Revised($range, $items) {
  if ($null -ne $items) {
    if (!$items.Count) { return $false }
    $lo = $range.Start
    $hi = $range.End
    if ($lo -is [int] -and $hi -is [int] -and $lo -ge 0 -and $lo -le $hi) {
      $near = $false
      foreach ($item in $items) {
        if ($item.Range.Start -gt $hi -or $item.Range.End -lt $lo) { continue }
        if ($item.Range.Start -lt $hi -and $item.Range.End -gt $lo -and
            $item.Range.Start -lt $item.Range.End -and $lo -lt $hi) { return $true }
        $near = $true
      }
      if (!$near) { return $false }
    }
  }
  $revisions = $range.Revisions
  $null -eq $revisions -or $revisions.Count -ne 0
}

# A pending insertion stays with its author, even in a note containing
# accepted citations too. Ask about the entire note, not just its first field.
function Test-Plain($range, $items) {
  !(Test-Revised $range $items) -and $range.Bookmarks.Count -eq 0 -and
    $range.Comments.Count -eq 0 -and $range.InlineShapes.Count -eq 0 -and $range.Tables.Count -eq 0
}

function Test-FreeMark($reference, $links, $items) {
  if ((Test-Revised $reference $items) -or $reference.Bookmarks.Count -ne 0 -or
      $reference.Comments.Count -ne 0) { return $false }
  # Range.Bookmarks can omit Word's hidden cross-reference targets.
  foreach ($link in $links) {
    if ($link.Start -le $reference.End -and $link.End -ge $reference.Start) { return $false }
  }
  $true
}

function Read-Places($doc, $notes, $ids, $index, $survey = @{}) {
  if ($timer) { $beforePlaces = $timer.ElapsedMilliseconds }
  if (!$survey.ContainsKey(1)) { $null = Read-Revisions $doc 1 -survey $survey }
  $changes = $survey[1].items
  # The engine sends places in document order. Bounds expire with this scan.
  $paragraphStart = $paragraphEnd = $null
  $footnotes = $notes -and $doc.Footnotes.Count
  $groups = [ordered]@{}
  foreach ($id in $ids) {
    $key = if ($notes) { $id } else { $id.Split('.')[0] }
    $groups[$key] += @($id)
  }
  $links = @(foreach ($name in $index.links) {
    if ($doc.Bookmarks.Exists($name)) { $doc.Bookmarks.Item($name).Range }
  })
  foreach ($group in $groups.Values) {
    $first = $index[$group[0]]
    $owner = $first.owner
    $outside = $null
    if ($owner) {
      $at = $owner.reference
      $owner.links = $links
      $owner.mark = $at.Text
      if (!$survey.ContainsKey($owner.story)) { $null = Read-Revisions $doc $owner.story -survey $survey }
      if ($first.count -ne $group.Count -or !(Test-FreeMark $at $links $changes) -or
          !(Test-Plain $owner.range $survey[$owner.story].items)) { continue }
      $owner.text = $owner.range.Text
      if ($null -eq $owner.text) { continue }
      # Hidden deletions can change the extent without changing visible text.
      $owner.length = $owner.range.End - $owner.range.Start
      $outside = Read-Outside $owner.range.Duplicate $group $index
    } else {
      $at = Field-Range $first.code $first.result
      if ($at.StoryType -ne 1 -or !(Test-Plain $at $changes)) { continue }
    }
    # Keep the adjacent character as a live range. A deletion must not make
    # an earlier space eligible to go in its place.
    $gap = $at.Duplicate
    $gap.Collapse(1)
    $null = $gap.MoveStart(1, -1)
    $first.adjacent = $gap
    $first.links = $links
    if ($gap.Text -ceq ' ') {
      if (!(Test-FreeMark $gap $links $changes)) { continue }
      $first.gap = $gap
    } elseif (Test-Revised $gap $changes) { continue }
    $position = $at.Start
    if (!$owner) { $first.length = $at.End - $position }
    if ($position -lt $paragraphStart -or $position -ge $paragraphEnd) {
      $paragraph = $at.Paragraphs.Item(1).Range
      $paragraphStart = $paragraph.Start
      $paragraphEnd = $paragraph.End
    }
    @{
      ids = @($group)
      before = Read-Kept $doc $paragraphStart $position
      notes_before = if ($footnotes) { $doc.Range(0, $position).Footnotes.Count } else { 0 }
      outside = $outside
    }
  }
  if ($timer) { $times.measure = $timer.ElapsedMilliseconds - $beforePlaces }
}

# Removing the fields to measure the gaps loses which side of a citation
# each character was on. Keep the complete note locally for the recheck.
function Place-State($places, $index) {
  $sources = @(foreach ($place in $places) {
    $entry = $index[$place.ids[0]]
    $owner = $entry.owner
    if ($owner) { @($owner.mark, $owner.text, $owner.length) }
    else { $entry.length }
  })
  ConvertTo-Json -InputObject @($places, $sources) -Depth 5 -Compress
}

# Include field positions so that a change in the order of notes and body
# fields cannot pass unnoticed. This string never leaves the process.
# Typing before later fields shifts offsets. Still require the same
# document order, contents, notes, preferences and held ranges.
function Insertion-State($snapshot) {
  $fields = @(foreach ($field in ($snapshot.fields | Sort-Object at,id)) {
    @($field.id, $field.note, $field.code, $field.text, $field.held, $field.cause)
  })
  ConvertTo-Json -InputObject @($snapshot.pieces, $fields, $snapshot.notes) -Depth 5 -Compress
}

function Document-State($snapshot) {
  ConvertTo-Json -InputObject @($snapshot.pieces, $snapshot.fields, $snapshot.notes) -Depth 5 -Compress
}

# A copy can take long enough for the person to edit the original. Never
# delete a source whose code or displayed words changed in the meantime.
function Assert-Source($entry) {
  if (!$entry.item.code.Equals([string]$entry.code.Text) -or
      !$entry.item.text.Equals([string]$entry.result.Text)) { throw 'The source changed during the move.' }
}

# Read the entire destination after the last insertion. While Word copies
# a second citation, the first can disappear or acquire a revision.
function Assert-Copies($target, $citations, $index, $doc) {
  $fields = $target.Fields
  if ($fields.Count -ne $citations.Count) { throw 'Word did not copy every field.' }
  if ($doc) { $at = $target.Start }
  for ($i = 0; $i -lt $citations.Count; $i++) {
    $citation = $citations[$i]
    $entry = $index[$citation.id]
    $copy = $fields.Item($i + 1)
    $code = $copy.Code
    $result = $copy.Result
    if (!$entry.item.code.Trim().Equals(([string]$code.Text).Trim()) -or
        !$entry.item.text.Equals([string]$result.Text)) { throw 'Word changed the copy.' }
    # In the main text only our spaces may separate the fields.
    if ($doc) {
      $start = $code.Start - 1
      if ($start -ne $at + $citation.before.Length -or
          ($citation.before -and $doc.Range($at, $start).Text -cne $citation.before)) { throw 'The copy moved.' }
      $at = $result.End + 1
    }
  }
  if ($doc -and $at -ne $target.End) { throw 'The copy moved.' }
  if (Test-Revised $target) { throw 'The copy has revisions.' }
}

# With tracking paused we never create or remove a revision. The last
# footnote or endnote can take its entire story away.
function Assert-RevisionCounts($doc, $survey) {
  foreach ($story in $survey.Keys) {
    if (($story -eq 2 -and $doc.Footnotes.Count -eq 0) -or
        ($story -eq 3 -and $doc.Endnotes.Count -eq 0)) {
      $count = 0
    } else {
      $revisions = $doc.StoryRanges.Item($story).Revisions
      if ($null -eq $revisions) { throw 'Cannot count revisions.' }
      $count = $revisions.Count
    }
    if ($count -isnot [int] -or $count -ne $survey[$story].count) {
      throw 'Revisions changed during the move.'
    }
  }
}

# Copy at a live boundary. Only remove the original after Word gives back
# the right field, still at that boundary, and the original is still plain.
function Move-Citations($doc, $steps, $index, $survey) {
  $noteTimer = if ($timer) { [Diagnostics.Stopwatch]::new() }
  $copyTimer = if ($timer) { [Diagnostics.Stopwatch]::new() }
  # After a write even a previously empty story can have new revisions.
  foreach ($part in $survey.Values) {
    if ($null -eq $part.count) { throw 'Cannot count revisions.' }
  }
  $first = $true
  foreach ($step in $steps) {
    if ($step.step -ceq 'to-note') {
      $entry = $index[$step.id]
      $target = (Field-Range $entry.code $entry.result).Duplicate
      $target.Collapse(0)
      if ($timer) { $noteTimer.Start() }
      $note = Add-Note $doc $target
      if ($timer) { $noteTimer.Stop(); $copyTimer.Start() }
      try {
        # Adding a mark can extend a range ending there. Read both ends anew.
        $whole = Field-Range $entry.code $entry.result
        $copy = $whole.FormattedText
        if ($null -eq $copy) { throw 'Cannot read the source.' }
        $note.Range.FormattedText = $copy
        if ($timer) { $copyTimer.Stop() }
        $gap = $entry.gap
        if ($step.remove) {
          if ($gap.End -ne $whole.Start -or !(Test-FreeMark $gap $entry.links)) { throw 'The space changed.' }
          $whole.Start = $gap.Start
        } elseif ($entry.adjacent -and (Test-Revised $entry.adjacent)) { throw 'The space changed.' }
        # Count before the final comparisons. A revision added and removed
        # between counts could otherwise take someone's words with it.
        if ($first) { Assert-RevisionCounts $doc $survey; $first = $false }
        # A formatting revision can arrive and disappear with the source
        # between story counts. Always ask Word about the range we delete.
        if (!(Test-Plain $whole)) { throw 'The source changed.' }
        Assert-Copies $note.Range @($step) $index
        if (Test-Revised $note.Reference) { throw 'The new note mark changed.' }
        Assert-Source $entry
        $start = $whole.Start + $step.remove.Length
        $end = $whole.End
        if ($end -ne $note.Reference.Start -or $start -ne $entry.code.Start - 1 -or
            $end -ne $entry.result.End + 1 -or $end - $start -ne $entry.length) { throw 'The source moved.' }
        if ($step.remove) {
          if ($gap.End -ne $start -or $gap.Start -ne $start - 1 -or $gap.Text -cne $step.remove) {
            throw 'The space changed.'
          }
        }
      } catch {
        # The source has not been deleted. Remove only our plain copy.
        $body = $note.Range
        Assert-Source $entry
        if ($note.Reference.Start -eq $entry.result.End + 1 -and
            (Test-Plain $body) -and (Test-FreeMark $note.Reference $entry.links)) {
          if (!$body.Fields.Count -and (Test-NotePrefix $body.Text)) {
            $note.Delete()
          } elseif ($body.Fields.Count -eq 1) {
            Assert-Copies $body @($step) $index
            $field = $body.Fields.Item(1)
            $outside = Read-Outside $body.Duplicate @('copy') @{ copy = @{code=$field.Code; result=$field.Result} }
            if ($null -ne $outside -and $body.End -eq $field.Result.End + 1 -and
                (Test-NotePrefix $outside)) { $note.Delete() }
          }
        }
        throw
      }
      if (!$whole.Delete()) { throw 'Word did not remove the source.' }
      continue
    }
    $citations = @($step.citations)
    $owner = $index[$citations[0].id].owner
    $note = $owner.note
    $adjacent = $index[$citations[0].id].adjacent
    $copies = $null
    try {
      foreach ($citation in $citations) {
        $entry = $index[$citation.id]
        $target = $note.Reference.Duplicate
        $target.Collapse(1)
        if ($timer) { $copyTimer.Start() }
        $copy = (Field-Range $entry.code $entry.result).FormattedText
        if ($null -eq $copy) { throw 'Cannot read the source.' }
        $target.FormattedText = $copy
        if ($timer) { $copyTimer.Stop() }
        if ($citation.before) { $target.InsertBefore($citation.before) }
        if ($null -eq $copies) { $copies = $target } else { $copies.End = $target.End }
      }
      if ($first) { Assert-RevisionCounts $doc $survey; $first = $false }
      foreach ($citation in $citations) { Assert-Source $index[$citation.id] }
      Assert-Copies $copies $citations $index $doc
      $body = $note.Range
      if (($adjacent -and (Test-Revised $adjacent)) -or $body.Fields.Count -ne $citations.Count -or
          !(Test-Plain $body) -or $body.End - $body.Start -ne $owner.length -or !$owner.text.Equals($body.Text)) {
        throw 'The note changed during the move.'
      }
      $reference = $note.Reference
      if ($copies.End -ne $reference.Start -or $owner.mark -cne $reference.Text -or
          !(Test-FreeMark $reference $owner.links)) { throw 'The note mark changed.' }
    } catch {
      if ($copies -and $copies.End -eq $note.Reference.Start -and (Test-Plain $copies)) {
        $made = @($citations | Select-Object -First $copies.Fields.Count)
        Assert-Copies $copies $made $index $doc
        foreach ($citation in $made) { Assert-Source $index[$citation.id] }
        if ($made.Count -and $copies.End -eq $note.Reference.Start) { $null = $copies.Delete() }
      }
      throw
    }
    if ($timer) { $noteTimer.Start() }
    $note.Delete()
    if ($timer) { $noteTimer.Stop() }
  }
  Assert-RevisionCounts $doc $survey
  if ($timer) {
    $times.notes = $noteTimer.ElapsedMilliseconds
    $times.copy = $copyTimer.ElapsedMilliseconds
  }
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

# Word can reuse an HWND before the helper starts or while it scans fields.
# Compare the exact UTF-8 FullName that WordHistory hashed in the picker.
# Neither a path nor a document title crosses the helper pipe.
function Test-InsertTarget($word, $doc, $request, $range = $null) {
  if ($null -eq $request.documentDigest) { return $true }
  $name = $doc.FullName
  if ($name -isnot [string] -or !$name -or $request.documentDigest -isnot [string]) { return $false }
  $sha = [Security.Cryptography.SHA256]::Create()
  try {
    $hash = $sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($name))
    $digest = [BitConverter]::ToString($hash).Replace('-', '').ToLowerInvariant()
  } finally { $sha.Dispose() }
  if (!$digest.Equals($request.documentDigest)) { return $false }
  if ($null -ne $range -and !$name.Equals($range.Document.FullName)) { return $false }
  $front = $word.ActiveWindow
  return $front.Hwnd -eq $request.window -and $name.Equals($front.Document.FullName)
}

# The engine chose a point from the baseline and live selection. Someone
# who types on after Return moves it, and the citation must not follow.
function Selection-Mark($data) {
  $points = $data[0]
  ConvertTo-Json -InputObject @($points.story, $points.fieldsBefore, $points.start, $points.end, $points.enclosing, $points.notesBefore, $data[1].preceding) -Compress
}

# One request per line on standard input, one JSON answer per line on
# standard output, so a citation costs one PowerShell start.
$identity = $null
$placement = $null
$pinned = $false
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
    if ($null -ne $request.window) {
      if (!('Ibis.WordFocus' -as [type])) {
        Add-Type -Namespace Ibis -Name WordFocus -MemberDefinition '
          [System.Runtime.InteropServices.DllImport("user32.dll")]
          public static extern System.IntPtr GetForegroundWindow();'
      }
      # Once its place is taken, the person may go to another app, or open
      # the picker again for the next citation.
      $switched = $switched -or $window.Hwnd -ne $request.window -or
        !(Test-InsertTarget $word $doc $request) -or
        (($request.action -ceq 'placement' -and $null -eq $request.point -or $request.insert -and !$pinned) -and
          [Ibis.WordFocus]::GetForegroundWindow().ToInt32() -ne $request.window)
    }
    if ($switched) {
      [Console]::Out.WriteLine('{"switched":true}')
      [Console]::Out.Flush()
      continue
    }
    if ($request.action -in 'begin', 'placement', 'places', 'convert', 'write' -and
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
        $read = $data
        if (!$identity) { $identity = $doc.FullName }
        $keepIndex = $true
      }
      'placement' {
        $changes = Read-Revisions $doc 1 1
        $pinned = $null -ne $request.point
        if ($pinned -and ($request.point -lt 0 -or ($cursorStory -eq 1 -and $request.point -ge $doc.Content.End))) {
          [Console]::Out.WriteLine('{"changed":true}')
          [Console]::Out.Flush()
          continue requests
        }
        $range = if ($pinned) { At-Point $doc $cursorStory $request.point } else { $window.Selection.Range }
        if (!(Test-InsertTarget $word $doc $request $range)) {
          [Console]::Out.WriteLine('{"switched":true}')
          [Console]::Out.Flush()
          continue requests
        }
        $placement = @($window.Hwnd, $range.StoryType, $range.Start, $range.End)
        $data = Selection-Snapshot $doc $range $request.outline
        $proof = Selection-Mark $data
      }
      'cursor' {
        $changes = Read-Revisions $doc 1 1
        $identity = $doc.FullName
        for ($attempt = 0; $attempt -lt 5; $attempt++) {
          $cursor = $window.Selection.Range
          $cursorStory = $cursor.StoryType
          $size = $cursor.StoryLength
          $start = $cursor.Start
          $end = $cursor.End
          if ($size -eq $cursor.StoryLength) { break }
        }
        if ($attempt -eq 5) { throw 'Unstable selection.' }
        $data = Selection-Snapshot $doc $cursor $false
        if ($data[0].start -ne $start -or $data[0].end -ne $end) { throw 'Unstable selection.' }
        $data[0]['length'] = $size
      }
      'places' {
        # Use the engine's original read. Convert checks it and these places
        # again before moving anything.
        $data = @(Read-Places $doc $request.notes $request.ids $index)
        $measured = $request
        $seen = Place-State $data $index
      }
      { $_ -in 'convert', 'write' } {
        # Check every field and preference before touching any, and use only
        # the live fields from this scan. A move invalidates the whole index.
        $index = @{}
        $survey = if ($request.action -ceq 'convert') { @{} }
        $current = Read-Document $doc $request.pref $index $survey
        $same = if ($request.insert -and $pinned) {
          (Insertion-State $read).Equals((Insertion-State $current))
        } else { $state.Equals((Document-State $current)) }
        if (!$same -or !(Test-EditsCurrent $index $request.edits)) {
          [Console]::Out.WriteLine('{"changed":true}')
          [Console]::Out.Flush()
          continue requests
        }
      }
      'convert' {
        $now = @(Read-Places $doc $measured.notes $measured.ids $index $survey)
        if (!$seen.Equals((Place-State $now $index))) {
          [Console]::Out.WriteLine('{"changed":true}')
          [Console]::Out.Flush()
          continue requests
        }
        if ($timer) { $times.check = $timer.ElapsedMilliseconds; $timer.Restart() }
        Assert-Undo $undo
        $writing = $true
        $null = Write-Batch $word $doc { Move-Citations $doc $request.steps $index $survey }
        if ($timer) { $times.move = $timer.ElapsedMilliseconds }
      }
      'write' {
        # The preferences go last, because Undo does not bring them back.
        if ($timer) { $times.check = $timer.ElapsedMilliseconds; $timer.Restart() }
        Assert-Undo $undo
        if (!(Test-InsertTarget $word $doc $request)) {
          [Console]::Out.WriteLine('{"switched":true}')
          [Console]::Out.Flush()
          continue requests
        }
        if ($request.insert) {
          $range = if ($pinned) { At-Point $doc $placement[1] $placement[2] } else { $window.Selection.Range }
          $new = @($request.edits | Where-Object { $_.id -ceq 'pending' })
          if (!$placement -or $new.Count -ne 1 -or !$new[0].text -or
              ($placement -join ',') -cne (@($window.Hwnd, $range.StoryType, $range.Start, $range.End) -join ',') -or
              ($pinned -and ($request.insert.point -ne $placement[2] -or
                $proof -cne (Selection-Mark (Selection-Snapshot $doc $range.Duplicate $false)))) -or
              !(Test-InsertTarget $word $doc $request $range)) {
            [Console]::Out.WriteLine('{"changed":true}')
            [Console]::Out.Flush()
            continue requests
          }
          $writing = $true
          $field = Add-Citation $doc $range $request.insert $new[0] $pinned
          $index['pending'] = @{ field = $field }
          $new[0].expect = $new[0].code
          $new[0].oldText = $new[0].text
        }
        $writing = $true
        $null = Write-Batch $word $doc { Write-Edits $doc $index $request.edits }
        if ($timer) { $times.format = $timer.ElapsedMilliseconds; $timer.Restart() }
        if ($null -ne $request.pieces) {
          # Complete the update on the document whose fields were just written,
          # even if another window has since come to the front.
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
    } elseif ($writing -and $measured) {
      # This helper has stopped, so a verified move may be finished.
      [Console]::Out.WriteLine('{"halfway":true}')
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
