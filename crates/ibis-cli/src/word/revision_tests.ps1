# Whether one tracked change of these kinds holds the whole range.
function Old-Tracked($range, $kinds) {
  if (!$revised) { return $false }
  foreach ($change in $range.Revisions) {
    if ($change.Type -in $kinds -and $change.Range.Start -le $range.Start -and $change.Range.End -ge $range.End) { return $true }
  }
  $false
}

# Whether a part of a citation's text waits to be accepted or rejected. Ibis
# would write over that part. One only inserted whole is not held.
function Old-Held($range) {
  if (!$revised) { return $false }
  $takenOut = $putIn = 0
  foreach ($change in $range.Revisions) {
    $length = [Math]::Min($change.Range.End, $range.End) - [Math]::Max($change.Range.Start, $range.Start)
    if ($length -le 0) { continue }
    if ($change.Type -in $deletion) { $takenOut += $length }
    if ($change.Type -in $insertion) { $putIn += $length }
  }
  $whole = $range.End - $range.Start
  ($takenOut -gt 0 -and $takenOut -lt $whole) -or ($putIn -gt 0 -and $putIn -lt $whole)
}

$revised = $true
$body = @{ Revisions = @() }
$foot = @{ Revisions = @(@{ Type = 2; Range = @{ Start = 17; End = 19 } }) }
$last = @{ Revisions = @(@{ Type = 14; Range = @{ Start = 0; End = 40 } }) }
$stories = [pscustomobject]@{ Parts = @($body, $foot, $last) }
$stories | Add-Member ScriptMethod Item { param($i) $this.Parts[$i - 1] }
$doc = @{ StoryRanges = $stories }
foreach ($case in (Get-Content -Raw "$PSScriptRoot/cases.json" | ConvertFrom-Json)) {
  # Word positions are 32-bit even when the JSON decoder gives us Int64.
  foreach ($item in $case.items) {
    $item.Range.Start = [int]$item.Range.Start
    $item.Range.End = [int]$item.Range.End
  }
  $body.Revisions = $case.items
  $changes = Read-Revisions $doc 1 10
  if ($null -eq $changes) { throw 'Unexpected fallback' }
  $field = @{ Start = 9; End = [int]$case.end + 1 }
  $result = @{ Start = 16; End = [int]$case.end }
  foreach ($r in $field, $result) {
    $r.Revisions = @($case.items | Where-Object { $_.Range.End -gt $r.Start -and $_.Range.Start -lt $r.End })
  }
  if ((Old-Tracked $field $deletion) -ne (Test-Tracked $field $deletion) -or
      (Old-Held $result) -ne (Test-Held $result)) { throw ($case | ConvertTo-Json -Depth 5) }
}

# Identical coordinates, three different answers. No range queries needed.
$body.Revisions = @()
$field = @{ Start = 9; End = 23 }
$result = @{ Start = 16; End = 22 }
foreach ($story in 1, 2, 3) {
  $changes = Read-Revisions $doc $story 1
  if ($null -eq $changes -or (Test-Tracked $field $deletion) -ne ($story -eq 3) -or
      (Test-Held $result) -ne ($story -eq 2)) { throw "Wrong story $story" }
}
$result.Revisions = $foot.Revisions
foreach ($bad in @(@{ Type = 2; Range = @{ Start = 1 } }, @{ Type = 1; Range = $null })) {
  $body.Revisions = @($last.Revisions[0], $bad)
  $changes = Read-Revisions $doc 1 2
  if ($null -ne $changes -or !(Test-Held $result)) { throw 'Missing position' }
}
$changes = Read-Revisions $doc 2 0
if ($null -ne $changes -or !(Test-Held $result)) { throw 'Cost limit' }

$changes = @(@{ Type = 2; Range = @{ Start = 0; End = 2 } },
             @{ Type = 14; Range = @{ Start = 2; End = 4 } },
             @{ Type = 2; Range = @{ Start = 6; End = 9 } })
$textDoc = [pscustomobject]@{}
$textDoc | Add-Member ScriptMethod Range { param($a, $b) @{ Text = 'abcdefghi'.Substring($a, $b - $a) } }
if ((Read-Kept $textDoc 1 8) -cne 'ef' -or (Skip-Deleted $textDoc 4) -ne 0) { throw 'Kept text' }

# A failed COM call falls back, including when no count was available.
$changes = Read-Revisions @{} 1
if ($null -ne $changes -or !(Test-Held $result)) { throw 'Missing story' }

# Word moves a live mark as someone types. A number captured before the
# insertion would put Vale in the middle of "Fast Wind".
function Test-LiveMark {
  $changes = @()
  $doc = [pscustomobject]@{ TrackRevisions = $false; Body = 'Wind rose' }
  $mark = [pscustomobject]@{ Start = 4; End = 5; Revisions = @(); Comments = @(); Bookmarks = @() }
  $body = @{ Start = 3; End = 10; Text = 'Vale'; Fields = @(1); Comments = @(); Bookmarks = @(); Revisions = @(); InlineShapes = @(); Tables = @() }
  $note = [pscustomobject]@{ Reference = $mark; Range = $body; Deleted = $false }
  $note | Add-Member ScriptMethod Delete {
    $this.Deleted = $true
    if ($risk -eq 'late') { $mark.Revisions = @(1) }
  }
  $source = [pscustomobject]@{ Start = 3; End = 10; FormattedText = '[Vale]'; Revisions = @(); Comments = @(); Bookmarks = @() }
  $source | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
  $owner = @{ note = $note; reference = $mark; text = 'Vale'; range = $body; story = 2; length = 7 }
  $entry = @{ owner = $owner; count = 1; item = @{ code = 'A'; text = 'Vale' }
    code = @{ Text = 'A'; Start = 4; Duplicate = $source }; result = @{ Text = 'Vale'; End = 9 } }
  $index = @{ 'n1.1' = $entry }
  $step = @{ citations = @(@{ id = 'n1.1'; before = '' }) }
  function New-Target($at) {
    $doc.Body = 'Fast ' + $doc.Body
    $mark.Start += 5
    $mark.End += 5
    if ($null -eq $at) { $at = $mark.Start }
    $fields = [pscustomobject]@{ Count = 1 }
    $fields | Add-Member ScriptMethod Item { @{ Code = @{ Text = 'A'; Start = 10 }; Result = @{ Text = $shown; End = 14 } } }
    $target = [pscustomobject]@{ Start = $at; End = $at; Fields = $fields; Revisions = @() }
    $target | Add-Member ScriptMethod Collapse { param($where) if ($where -ne 1) { throw 'Wrong end' } }
    $target | Add-Member ScriptProperty FormattedText { '' } {
      $doc.Body = $doc.Body.Insert($this.Start, $args[0])
      $this.End += $args[0].Length
      $mark.Start += $args[0].Length
      $mark.End += $args[0].Length
      if ($risk -eq 'prose') { $body.Text += ' See map 4.' }
      if ($risk -eq 'hidden') { $body.End++ }
      if ($risk -eq 'picture') { $body.InlineShapes = @(1) }
      if ($risk -eq 'revision') { $mark.Revisions = @(1) }
    } -PassThru
  }
  $mark | Add-Member ScriptProperty Duplicate { New-Target }
  $doc | Add-Member ScriptMethod Range { param($a, $b) New-Target $a }
  $doc | Add-Member NoteProperty StoryRanges $mark
  $mark | Add-Member ScriptMethod Item { $this }
  foreach ($risk in 'none', 'prose', 'hidden', 'picture', 'revision', 'late', 'bad copy') {
    $shown = if ($risk -eq 'bad copy') { 'Fen' } else { 'Vale' }
    $doc.Body = 'Wind rose'
    $mark.Start = 4
    $mark.End = 5
    $note.Deleted = $false
    $body.Text = 'Vale'
    $body.End = 10
    $body.InlineShapes = $mark.Revisions = @()
    $failed = $false
    $survey = @{ 1 = @{ count = 0; items = @() } }
    try { Move-Citations $doc @($step) $index $survey } catch { if ($risk -eq 'none') { throw }; $failed = $true }
    if ($risk -eq 'none') {
      if (!$note.Deleted -or $doc.Body -cne 'Fast Wind[Vale] rose') { throw "Stale position: $($doc.Body)" }
    } elseif ($risk -eq 'late') {
      if (!$failed -or !$note.Deleted) { throw 'Missed the change after the last deletion' }
    } elseif (!$failed -or $note.Deleted) { throw "Lost source: $risk" }
  }
}
Test-LiveMark

# A second insertion can change the first copy without changing the source.
function Test-SeveralCopies {
  $story = [pscustomobject]@{}
  $story | Add-Member ScriptProperty Revisions {
    # A revision arrives just after Word counts the story.
    if ($risk -eq 'mark') { $mark.Revisions = @(1) }
    ,@()
  }
  $story | Add-Member ScriptMethod Item { $this }
  $doc = [pscustomobject]@{ StoryRanges = $story }
  $doc | Add-Member ScriptMethod Range { @{ Text = if ($risk -eq 'gap') { 'x' } else { ' ' } } }
  $mark = [pscustomobject]@{ Start = 0; Revisions = @(); Comments = @(); Bookmarks = @(); Text = 'x' }
  $body = @{ Start = 0; End = 11; Text = 'Vale, Fen'; Fields = @(1, 2); Revisions = @()
    Comments = @(); Bookmarks = @(); InlineShapes = @(); Tables = @() }
  $note = [pscustomobject]@{ Reference = $mark; Range = $body; Deleted = $false }
  $note | Add-Member ScriptMethod Delete { $this.Deleted = $true }
  $owner = @{ note = $note; text = $body.Text; length = 11; mark = 'x' }
  $index = @{}
  foreach ($name in 'Vale', 'Fen') {
    $span = [pscustomobject]@{ FormattedText = $name }
    $span | Add-Member ScriptMethod SetRange {}
    $index[$name] = @{ owner = $owner; item = @{ code = $name; text = $name }
      code = @{ Start = 1; Text = $name; Duplicate = $span }; result = @{ End = 5; Text = $name } }
  }
  $step = @{ citations = @(@{ id = 'Vale'; before = '' }, @{ id = 'Fen'; before = ' ' }) }
  $mark | Add-Member ScriptProperty Duplicate {
    $span = [pscustomobject]@{ Start = $this.Start; End = $this.Start }
    $span | Add-Member ScriptMethod Collapse {}
    $span | Add-Member ScriptMethod InsertBefore { $this.End++; $mark.Start++; $secondField.Code.Start++; $secondField.Result.End++ }
    $span | Add-Member ScriptProperty FormattedText { '' } {
      $this.End += 6
      $mark.Start += 6
      if ($args[0] -ceq 'Fen') {
        if ($risk -eq 'text') { $firstField.Result.Text = 'Edited' }
        if ($risk -eq 'code') { $firstField.Code.Text = 'Other' }
      }
    }
    $span | Add-Member ScriptProperty Revisions {
      if ($risk -eq 'unreadable') { return $null }
      if ($risk -eq 'revision' -and !$this.Start -and $mark.Start -gt 6) { ,@(1) } else { ,@() }
    }
    $span | Add-Member ScriptProperty Fields {
      $list = [pscustomobject]@{ Items = @() }
      if (!$this.Start -and !($risk -eq 'deleted' -and $mark.Start -gt 6)) { $list.Items += $firstField }
      if ($this.End -gt 6) { $list.Items += $secondField }
      $list | Add-Member NoteProperty Count $list.Items.Count
      $list | Add-Member ScriptMethod Item { $this.Items[$args[0] - 1] } -PassThru
    } -PassThru
  }
  foreach ($risk in 'none', 'deleted', 'text', 'code', 'revision', 'mark', 'gap', 'unreadable') {
    $firstField = @{ Code = @{ Start = 1; Text = 'Vale' }; Result = @{ End = 5; Text = 'Vale' } }
    $secondField = @{ Code = @{ Start = 7; Text = 'Fen' }; Result = @{ End = 11; Text = 'Fen' } }
    $mark.Start = 0
    $mark.Revisions = @()
    $note.Deleted = $false
    $failed = $false
    try { Move-Citations $doc @($step) $index @{ 1 = @{ count = 0; items = @() } } }
    catch { if ($risk -eq 'none') { throw }; $failed = $true }
    if ($risk -eq 'none') {
      if (!$note.Deleted) { throw 'Kept an unchanged note' }
    } elseif (!$failed -or $note.Deleted) { throw "Lost the note after a later insertion: $risk" }
  }
}
Test-SeveralCopies

function Test-Note {
  $changes = @()
  $fields = [pscustomobject]@{ Count = 1 }
  $fields | Add-Member ScriptMethod Item { @{ Code = @{ Text = 'A' }; Result = @{ Text = $shown } } }
  $notes = [pscustomobject]@{ Added = $false; Result = @{ Fields = $fields; Revisions = @() } }
  $notes | Add-Member ScriptMethod Add {
    param($target)
    if ($doc.TrackRevisions -or $target.Start -ne 11) { throw 'Wrong note reference' }
    $this.Added = $true
    $whole.End++
    @{ Range = $this.Result; Reference = @{ Start = 11; Revisions = @() } }
  }
  $doc = [pscustomobject]@{ TrackRevisions = $false; Footnotes = $notes }
  $whole = [pscustomobject]@{ Start = 0; End = 0; Deleted = $false; FormattedText = 'source A, p. 8'
    Revisions = @(); Comments = @(); Bookmarks = @(); InlineShapes = @(); Tables = @() }
  $whole | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
  $whole | Add-Member ScriptProperty Duplicate { $this.psobject.Copy() }
  $whole | Add-Member ScriptMethod Collapse { param($where) if ($where -ne 0) { throw 'Wrong end' }; $this.Start = $this.End }
  $whole | Add-Member ScriptMethod Delete { $this.Deleted = $true; 1 }
  $index = @{ b1 = @{ length = 8; code = @{ Start = 4; Duplicate = $whole; Text = 'A' }; result = @{ End = 10; Text = 'p. 8' }
    item = @{ code = 'A'; text = 'p. 8' } } }
  $step = @{ step = 'to-note'; id = 'b1'; remove = '' }
  $word = @{ ScreenUpdating = $true }
  $shown = 'p. 8'
  $doc | Add-Member NoteProperty StoryRanges $whole
  $whole | Add-Member ScriptMethod Item { $this }
  $survey = @{ 1 = @{ count = 0; items = @() } }
  Write-Batch $word $doc { Move-Citations $doc @($step) $index $survey }
  if ($whole.End -ne 11) { throw 'Deleted the new note reference with the source' }
  if (!$whole.Deleted -or $notes.Result.FormattedText -cne $whole.FormattedText -or
      $doc.TrackRevisions -or !$word.ScreenUpdating) { throw 'Note transfer' }
  $whole.Deleted = $notes.Added = $false
  $shown = 'p. 9'
  $failed = $false
  try { Write-Batch $word $doc { Move-Citations $doc @($step) $index $survey } } catch { $failed = $true }
  if (!$failed -or !$notes.Added -or $whole.Deleted -or $doc.TrackRevisions -or
      !$word.ScreenUpdating) { throw 'Interrupted note transfer' }
  $shown = 'p. 8'
  $notes.Result.Revisions = @(1)
  $failed = $false
  try { Write-Batch $word $doc { Move-Citations $doc @($step) $index $survey } } catch { $failed = $true }
  if (!$failed -or $whole.Deleted) { throw 'Deleted a source with a revised destination' }
  $notes.Result.Revisions = @()
  $whole | Add-Member -Force ScriptMethod Delete { 0 }
  $failed = $false
  try { Write-Batch $word $doc { Move-Citations $doc @($step) $index $survey } } catch { $failed = $true }
  if (!$failed) { throw 'Ignored failed source deletion' }
  $whole | Add-Member -Force ScriptMethod Delete { $this.Deleted = $true; 1 }
  $notes.Result = [pscustomobject]@{ Fields = $fields; Revisions = @() }
  $notes.Result | Add-Member ScriptProperty FormattedText { '' } { $index.b1.result.Text = 'p. 9' }
  $failed = $false
  try { Write-Batch $word $doc { Move-Citations $doc @($step) $index $survey } } catch { $failed = $true }
  if (!$failed -or $whole.Deleted) { throw 'Deleted a changed page after copying the original' }
}
Test-Note

function Test-ConvertScan {
  function Property-Member($target, $name) { $target.$name }
  $body = @{ Revisions = @(@{ Type = 1; Range = @{ Start = 3; End = 11 } }) }
  $doc = @{
    StoryRanges = [pscustomobject]@{ Main = $body; Reads = 0 }
    Fields = @{ Count = 0 }; Footnotes = @{ Count = 0 }; Endnotes = @{ Count = 0 }
    CustomDocumentProperties = @{ Count = 0 }
  }
  $doc.StoryRanges | Add-Member ScriptMethod Item { $this.Reads++; $this.Main }
  $survey = @{}
  $scan = Read-Document $doc 'IBIS' @{} $survey
  # One read for the revisions, one for the comments.
  if ($doc.StoryRanges.Reads -ne 2 -or $scan.fields.Count -or $survey[1].items.Count -ne 1 -or
      !(Test-Tracked @{ Start = 3; End = 11 } $insertion $survey[1].items)) { throw 'Lost the body revision survey' }
  if ($timer -and ($null -eq $times.scan -or $null -eq $times.revisions)) { throw 'Missing scan timings' }
}
Test-ConvertScan

# Word gives a quotation of nothing no result, so text written there lands
# beside the field, where no later command can change it.
function Test-NewField {
  $result = [pscustomobject]@{ Kept = ''; Start = 4; End = 5; Selected = $false }
  $result | Add-Member ScriptProperty Text { $this.Kept } { param($text) if ($this.Kept) { $this.Kept = $text } }
  $result | Add-Member ScriptProperty Duplicate { $this }
  $result | Add-Member ScriptMethod SetRange { param($a, $b) }
  $result | Add-Member ScriptMethod Select { $this.Selected = $true }
  $fields = [pscustomobject]@{ Field = @{ Code = @{ Text = '' }; Result = $result } }
  $fields | Add-Member ScriptMethod Add {
    param($range, $kind, $text)
    $this.Field.Result.Kept = ([string]$text.Value).Trim('"')
    $this.Field
  }
  $range = [pscustomobject]@{ Start = 4; Fields = $fields }
  $range | Add-Member ScriptMethod Collapse { param($where) }
  $edit = @{ code = ' ADDIN A '; text = '(Vale, 2024)' }
  $field = Add-Citation @{} $range @{ point = 4; steps = @() } $edit $false
  if ($field.Result.Text -cne $edit.text -or $field.Code.Text -cne $edit.code -or !$result.Selected) { throw 'New field' }
  $result.Selected = $false
  $field = Add-Citation @{} $range @{ point = 4; steps = @() } $edit $true
  if ($result.Selected -or $field.Result.Text -cne $edit.text) { throw 'Moved the live cursor' }
  # Someone who waits writes on after the citation. Someone who typed on stays where they are.
  foreach ($end in 4, 9) {
    $result.Selected = $false
    $result.Kept = ''
    $doc = @{ ActiveWindow = @{ Selection = @{ StoryType = 1; End = $end } } }
    $range | Add-Member NoteProperty StoryType 1 -Force
    $null = Add-Citation $doc $range @{ point = 4; steps = @() } $edit $true
    if ($result.Selected -ne ($end -eq 4)) { throw 'The cursor after a citation' }
  }
}
Test-NewField

# Word adds its own switch to the quotation a new field starts as. An insert
# that stops there must still take the field away, with its letter.
function Test-StoppedField {
  function Test-Plain { $true }
  function Field-Range { }
  $code = [pscustomobject]@{ Start = 5 }
  $code | Add-Member ScriptProperty Text { ' QUOTE "x" \* MERGEFORMAT ' } { throw 'stopped' }
  $made = [pscustomobject]@{ Code = $code; Result = @{ Text = 'x' }; Gone = $false }
  $made | Add-Member ScriptMethod Delete { $this.Gone = $true }
  $fields = [pscustomobject]@{ Field = $made }
  $fields | Add-Member ScriptMethod Add { $this.Field }
  $range = [pscustomobject]@{ Start = 4; Fields = $fields }
  $range | Add-Member ScriptMethod Collapse { param($where) }
  $stopped = $false
  try { $null = Add-Citation @{} $range @{ point = 4; steps = @() } @{ code = ' ADDIN A '; text = '(Vale, 2024)' } }
  catch { $stopped = $true }
  if (!$stopped -or !$made.Gone) { throw 'Stopped field' }
}
Test-StoppedField

# A probe at another range is different. Typing beyond the same range is safe.
function Test-SelectionMark {
  $points = @{ start = 12; end = 12; enclosing = 0; notesBefore = 0 }
  $mark = Selection-Mark @($points, @{ preceding = 'An atlas' })
  if ($mark -cne (Selection-Mark @($points, @{ preceding = 'An atlas'; following = ' typed' }))) { throw 'Typed after' }
  if ($mark -ceq (Selection-Mark @($points, @{ preceding = 'An Atlas' }))) { throw 'Changed before' }
  foreach ($change in @{ start = 11 }, @{ end = 13 }, @{ start = 20; end = 20 }, @{ story = 'n1' }) {
    $moved = $points.Clone()
    foreach ($name in $change.Keys) { $moved[$name] = $change[$name] }
    if ($mark -ceq (Selection-Mark @($moved, @{ preceding = 'An atlas' }))) { throw 'Moved place' }
  }
  $points.enclosing++
  if ($mark -ceq (Selection-Mark @($points, @{ preceding = 'An atlas' }))) { throw 'Inside a field' }
}
Test-SelectionMark

function Test-MoveSurvey($toNotes) {
  function Property-Member($target, $name) { $target.$name }
  $reads = @{ story = 0; range = 0; paragraph = 0; deleted = 0 }
  $stories = [pscustomobject]@{ Parts = @() }
  $stories | Add-Member ScriptMethod Item { param($i) $this.Parts[$i - 1] }
  foreach ($i in 1, 2) {
    $part = [pscustomobject]@{ Changes = @() }
    $part | Add-Member ScriptProperty Revisions { $reads.story++; ,$this.Changes }
    $stories.Parts += $part
  }
  $notes = [pscustomobject]@{ Count = 27; List = @() }
  $notes | Add-Member ScriptMethod Item { param($i) $this.List[$i - 1] }
  $notes | Add-Member ScriptMethod Add {
    param($target)
    $this.Count++
    @{ Reference = @{ Start = $target.Start; Revisions = @() }; Range = @{ Fields = $target.Fields; Revisions = @() } }
  }
  $doc = [pscustomobject]@{ StoryRanges = $stories; Fields = @(); Footnotes = $notes
    Endnotes = @(); CustomDocumentProperties = @(); TrackRevisions = $false }
  $doc | Add-Member ScriptMethod Range { @{ Text = 'Wind' } }
  $paragraphs = [pscustomobject]@{}
  $paragraphs | Add-Member ScriptMethod Item { $reads.paragraph++; @{ Range = @{ Start = 0; End = 1000 } } }
  $fields = [pscustomobject]@{ Count = 1 }
  $fields | Add-Member ScriptMethod Item { $this.Field }
  $span = [pscustomobject]@{ Start = 0; End = 0; StoryType = 1; Text = 'Vale'; Fields = $fields; Paragraphs = $paragraphs
    Comments = @(); Bookmarks = @(); InlineShapes = @(); Tables = @(); FormattedText = 'Vale' }
  $span | Add-Member ScriptProperty Revisions { $reads.range++; ,@() }
  $span | Add-Member ScriptProperty Duplicate { $this.psobject.Copy() }
  $span | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
  $span | Add-Member ScriptMethod Collapse { param($where) if ($where) { $this.End = $this.Start } else { $this.Start = $this.End } }
  $span | Add-Member ScriptMethod MoveStart { $this.Start--; $this.Text = ' ' }
  $span | Add-Member ScriptMethod Delete { $reads.deleted++; 1 }
  $ids = @(foreach ($i in 1..27) {
    $mark = $span.Duplicate
    $mark.SetRange(20 * $i, 20 * $i + 1)
    $mark.Text = 'x'
    $mark | Add-Member -Force ScriptProperty FormattedText { '' } {
      $this.End += 12
      $notes.Item($this.Start / 20).Reference.Start = $this.End
    }
    $body = $span.Duplicate
    $body.SetRange(20 * $i, 20 * $i + 12)
    $body.Fields = $fields.psobject.Copy()
    $body.Fields | Add-Member NoteProperty Field @{
      Code = @{ Text = 'ZOTERO_A'; Start = $body.Start + 1; Duplicate = $body.Duplicate }
      Result = @{ Text = 'Vale'; End = $body.End - 1 }
    }
    $mark.Fields = $body.Fields
    $note = [pscustomobject]@{ Reference = $mark; Range = $body }
    $note | Add-Member ScriptMethod Delete {
      $reads.deleted++
      $notes.Count--
      $this.Reference.Start = $this.Range.Start
    }
    $notes.List += $note
    if ($toNotes) { "b$i" } else { "n$i.1" }
  })
  $inline = [pscustomobject]@{ Count = 27 }
  $inline | Add-Member ScriptMethod Item { param($i) $notes.Item($i).Range.Fields.Field }
  if ($toNotes) { $notes.Count = 0; $doc.Fields = $inline }
  $index = @{}
  $null = Read-Document $doc 'IBIS' $index
  $places = @(Read-Places $doc $toNotes $ids $index)
  $survey = @{}
  $index = @{}
  $null = Read-Document $doc 'IBIS' $index $survey
  $now = @(Read-Places $doc $toNotes $ids $index $survey)
  $steps = @(foreach ($id in $ids) {
    if ($toNotes) { @{ step = 'to-note'; id = $id; remove = ' ' } }
    else { @{ citations = @(@{ id = $id }) } }
  })
  Move-Citations $doc $steps $index $survey
  # The engine follows the moved fields, then write checks that read.
  if ($toNotes) { $doc.Fields = @() } else { $doc.Fields = $inline }
  $null = Read-Document $doc 'IBIS' @{}
  $null = Read-Document $doc 'IBIS' @{}
  # The source and gap, plus the in-text copies and their live note mark.
  $perMove = if ($toNotes) { 2 } else { 4 }
  if ($places.Count -ne 27 -or $now.Count -ne 27 -or $reads.deleted -ne 27 -or
      $reads.story -ne 11 -or $reads.range -ne 27 * $perMove -or $reads.paragraph -ne 2) {
    throw "Unexpected Word calls: $($reads | ConvertTo-Json -Compress)"
  }
  # A formatting change in the next source after the first deletion
  # changes neither the copied words nor the count at the first check.
  $source = if ($toNotes) { $index.b2.code.Duplicate } else { $notes.Item(2).Range }
  $source | Add-Member -Force ScriptProperty Revisions { ,@(1) }
  $notes.Count = 27
  $failed = $false
  try { Move-Citations $doc $steps[0..1] $index $survey } catch { $failed = $true }
  # The first move removes its source. The second leaves the revised one and
  # takes back only the copy it had already put in the text.
  $removed = if ($toNotes) { 28 } else { 29 }
  if (!$failed -or $reads.deleted -ne $removed -or (!$toNotes -and $notes.Count -ne 26)) {
    throw 'Deleted a newly revised source'
  }
  if ($toNotes) { return }
  $notes.Item(2).Reference.Start = 40
  $reads.range = $reads.deleted = 0

  # The same coordinates in the other story must not block a safe note.
  # A formatting change inside note 1, a revised mark 2 and gap 3 all stay.
  $notes.Count = 27
  $stories.Parts[1].Changes = @(@{ Type = 3; Range = @{ Start = 24; End = 25 } })
  $stories.Parts[0].Changes = @(@{ Type = 1; Range = @{ Start = 40; End = 41 } },
                               @{ Type = 2; Range = @{ Start = 59; End = 60 } },
                               @{ Type = 1; Range = @{ Start = 85; End = 86 } })
  $safe = @(Read-Places $doc $false $ids $index)
  if ($safe.Count -ne 24 -or $safe[0].ids[0] -ne 'n4.1' -or $reads.range -ne 1) {
    throw 'Wrong story, mark, adjacent character or note revision'
  }
  # Copying shifts the mark. The scan's positions no longer rule out a
  # revision there, even when the story count is unchanged.
  $survey = @{}
  $null = Read-Places $doc $false @('n4.1') $index $survey
  $notes.Item(4).Reference | Add-Member -Force ScriptProperty Revisions { ,@(1) }
  $failed = $false
  try { Move-Citations $doc @($steps[3]) $index $survey } catch { $failed = $true }
  if (!$failed -or $reads.deleted) { throw 'Trusted revision positions after copying' }
}
Test-MoveSurvey $true
Test-MoveSurvey $false

function Test-Edits {
  $font = [pscustomobject]@{ Italic = 9999999; SmallCaps = -1; Underline = 9999999; Subscript = -1; Superscript = 0 }
  $font | Add-Member ScriptProperty Bold { 0 } { throw 'Unnecessary font write' }
  $result = [pscustomobject]@{ Font = $font; Revisions = @() }
  $result | Add-Member ScriptProperty Text { 'abc' } { throw 'Unnecessary text write' }
  $code = [pscustomobject]@{}
  $code | Add-Member ScriptProperty Text { 'a' } { throw 'Unnecessary code write' }
  $field = [pscustomobject]@{ Result = $result; Code = $code }
  $edit = ConvertFrom-Json '{"id":"b1","expect":"a","code":"a","text":"abc","oldText":"abc","spans":[]}'
  Write-Edits $doc @{ b1 = @{ field = $field } } @($edit)
  if ($font.Italic -or $font.SmallCaps -or $font.Subscript -or $font.Underline) { throw 'Inherited formatting' }
  $edit.spans = ,@(0, 3, 'icup')
  Write-Edits $doc @{ b1 = @{ field = $field } } @($edit)
  if ($font.Italic -ne -1 -or $font.SmallCaps -ne -1 -or $font.Underline -ne 1 -or
      $font.Superscript -ne -1) { throw 'Uniform formatting' }

  $span = [pscustomobject]@{ Font = @{} }
  $span | Add-Member ScriptMethod SetRange { param($a, $b) $this.Font.Start = $a; $this.Font.End = $b }
  $field = @{ Code = @{ Text = 'a' }; Result = @{ Text = ''; Start = 17; Revisions = @(); Font = $font; Duplicate = $span } }
  $edit.oldText = ''
  $edit.spans = ,@(1, 3, 'bs')
  $edit.code = 'A'
  $edit.text = 'ABC'
  Write-Edits $doc @{ b1 = @{ field = $field } } @($edit)
  if ($field.Code.Text -cne 'A' -or $field.Result.Text -cne 'ABC' -or $font.Italic -or
      $span.Font.Start -ne 18 -or $span.Font.End -ne 20 -or $span.Font.Bold -ne -1 -or
      $span.Font.Subscript -ne -1) { throw 'Partial formatting' }
  $edit | Add-Member NoteProperty codeOnly $true
  $field = [pscustomobject]@{ Code = @{ Text = 'a' } }
  $field | Add-Member ScriptProperty Result { throw 'Touched a code-only result' }
  Write-Edits $doc @{ b1 = @{ field = $field } } @($edit)
  if ($field.Code.Text -cne 'A') { throw 'Code-only edit' }
}
Test-Edits

# The second field changed after planning. Reject the entire list.
$index = @{
  b1 = @{ item = @{ code = 'source A'; text = '1' } }
  b2 = @{ item = @{ code = 'source B'; text = '2' } }
}
$edits = @(@{ id = 'b1'; expect = 'source A'; oldText = '1' }, @{ id = 'b2'; expect = 'source B'; oldText = '2' })
if (!(Test-EditsCurrent $index $edits)) { throw 'Unchanged fields' }
# After moving a note the engine follows the fields by code and text.
# A fresh snapshot can now show a partial revision with the same words.
$index.b2.item.held = $true
if (Test-EditsCurrent $index $edits) { throw 'Rewriting a newly held result' }
$index.b2.item.held = $false
$index.b2.item.text = '3'
if (Test-EditsCurrent $index $edits) { throw 'Changed result' }
$index.b2.item.text = '2'
$index.b2.item.code = 'source b'
if (Test-EditsCurrent $index $edits) { throw 'Changed source' }
$index.Remove('b2')
if (Test-EditsCurrent $index $edits) { throw 'Missing field' }

$snapshot = @{ fields = @($index.b1.item); pieces = @(); notes = 0 }
$state = Document-State $snapshot
$index.b1.item.held = $true
if ($state.Equals((Document-State $snapshot))) { throw 'New tracked change' }

foreach ($initial in $true, $false) {
  $word = @{ ScreenUpdating = $initial }
  $doc = @{ TrackRevisions = $initial }
  try {
    Write-Batch $word $doc {
      if ($word.ScreenUpdating -or $doc.TrackRevisions) { throw 'Batch settings' }
      $doc.TrackRevisions = $true
      throw 'Stopped during move'
    }
  } catch { if ($_.Exception.Message -cne 'Stopped during move') { throw } }
  if ($word.ScreenUpdating -ne $initial -or $doc.TrackRevisions -ne $initial) { throw 'Batch cleanup' }
}

function Test-ChangedDuringWrite {
  $second = @{ Code = @{ Text = 'B' }; Result = @{ Text = '2'; Revisions = @(); Font = @{} } }
  $first = [pscustomobject]@{ Value = '1'; Revisions = @(); Font = @{} }
  $first | Add-Member ScriptProperty Text { $this.Value } {
    $this.Value = $args[0]
    $second.Result.Text = 'typed while updating A'
  }
  $index = @{
    b1 = @{ field = @{ Code = @{ Text = 'A' }; Result = $first } }
    b2 = @{ field = $second }
  }
  $edits = @(
    @{ id = 'b1'; expect = 'A'; code = 'A'; oldText = '1'; text = 'one' }
    @{ id = 'b2'; expect = 'B'; code = 'B page 7'; oldText = '2'; text = 'two' }
  )
  $failed = $false
  try { Write-Edits $doc $index $edits } catch { $failed = $true }
  if (!$failed -or $first.Text -cne 'one' -or $second.Code.Text -cne 'B' -or
      $second.Result.Text -cne 'typed while updating A') { throw 'Overwrote a later edit' }
}
Test-ChangedDuringWrite

# A revision can arrive after preflight or as Word replaces the code.
# The stored story is empty and neither the code nor the words give it away.
function Test-LiveRevisions {
  $changes = @()
  $span = [pscustomobject]@{ Start = 0; End = 0 }
  $span | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
  $edit = @{ id = 'b1'; expect = 'A'; code = 'B'; oldText = 'Vale'; text = 'Fen' }
  foreach ($risk in 'partial', 'deleted', 'afterCode', 'inserted', 'noCount', 'noType', 'noRange', 'noStart', 'incomplete', 'noEnd') {
    $result = @{ Text = 'Vale'; Start = 4; End = 8; Font = @{}; Revisions = @() }
    $code = [pscustomobject]@{ Value = 'A'; Start = 2; Duplicate = $span }
    $code | Add-Member ScriptProperty Text { $this.Value } {
      $this.Value = $args[0]
      if ($risk -eq 'afterCode') { $result.Revisions = @(@{ Type = 2; Range = @{ Start = 5; End = 7 } }) }
    }
    $item = @{ code = 'A'; text = 'Vale'; held = Test-Held $result }
    $index = @{ b1 = @{ field = @{ Code = $code; Result = $result }; item = $item } }
    if (!(Test-EditsCurrent $index @($edit))) { throw 'Unexpected preflight failure' }
    switch ($risk) {
      noEnd {
        $result.End = $null
        $result.Revisions = @(@{ Type = 1; Range = @{ Start = 5; End = 7 } })
      }
      noCount { $result.Revisions = [pscustomobject]@{ Count = $null } }
      noType { $result.Revisions = @(@{ Type = $null; Range = @{ Start = 5; End = 7 } }) }
      noRange { $result.Revisions = @(@{ Type = 1; Range = $null }) }
      noStart { $result.Revisions = @(@{ Type = 1; Range = @{ Start = $null; End = 7 } }) }
      incomplete { $result.Revisions = [pscustomobject]@{ Count = 2; Type = 1; Range = @{ Start = 1; End = 9 } } }
      partial  { $result.Revisions = @(@{ Type = 1; Range = @{ Start = 5; End = 7 } }) }
      deleted  { $result.Revisions = @(@{ Type = 2; Range = @{ Start = 1; End = 9 } }) }
      inserted { $result.Revisions = @(@{ Type = 1; Range = @{ Start = 1; End = 9 } }) }
    }
    $failed = $false
    try { Write-Edits $doc $index @($edit) } catch {
      $reason = switch ($risk) {
        noEnd { 'Missing field position.' }
        noCount { 'Cannot read revisions.' }
        incomplete { 'Incomplete revision list.' }
        { $_ -in 'noType', 'noRange', 'noStart' } { 'Missing revision position.' }
        default { 'A citation was revised during the write.' }
      }
      if ($_.Exception.Message -cne $reason) { throw }
      $failed = $true
    }
    if ($risk -eq 'inserted') {
      if ($failed -or $result.Text -cne 'Fen') { throw 'Blocked a whole insertion' }
    } else {
      $expected = if ($risk -eq 'afterCode') { 'B' } else { 'A' }
      if (!$failed -or $code.Text -cne $expected -or $result.Text -cne 'Vale' -or $result.Font.Count) {
        throw "Overwrote a live revision: $risk"
      }
    }
  }
}
Test-LiveRevisions

function Test-EmptyResult {
  $result = [pscustomobject]@{ Font = @{}; Start = 20; End = 20; Revisions = @() }
  $result | Add-Member ScriptProperty Text { '' } { }
  $field = @{ Code = @{ Text = 'A' }; Result = $result }
  $edit = @{ id = 'b1'; expect = 'A'; code = 'A'; oldText = ''; text = 'abc'; spans = ,@(0, 3, 'i') }
  $failed = $false
  try { Write-Edits $doc @{ b1 = @{ field = $field } } @($edit) } catch { $failed = $true }
  if (!$failed -or $result.Font.Count) { throw 'Formatted an empty result after a failed write' }
}
Test-EmptyResult

function Test-NoteProse {
  $changes = @()
  $doc = [pscustomobject]@{ Footnotes = @{ Count = 1 }; Reads = 0 }
  $doc | Add-Member ScriptMethod Range { $this.Reads++; @{ Text = 'body' } }
  $range = [pscustomobject]@{ Start = 0; End = 16; Revisions = @(); Comments = @(); Bookmarks = @(); InlineShapes = @(); Tables = @() }
  $range | Add-Member ScriptProperty Duplicate { $this.psobject.Copy() }
  $range | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
  $range | Add-Member ScriptProperty Text { 'a[one]prose[two]'.Substring($this.Start, $this.End - $this.Start) }
  $paragraphs = [pscustomobject]@{}
  $paragraphs | Add-Member ScriptMethod Item { @{ Range = @{ Start = 0 } } }
  $mark = [pscustomobject]@{ Start = 4; End = 5; Paragraphs = $paragraphs; Revisions = @(); Bookmarks = @(); Comments = @(); Text = 'd' }
  $mark | Add-Member ScriptProperty Duplicate { $this.psobject.Copy() }
  $mark | Add-Member ScriptMethod Collapse { $this.End = $this.Start }
  $mark | Add-Member ScriptMethod MoveStart { $this.Start-- }
  $owner = @{ range = $range; reference = $mark; story = 3 }
  $index = @{
    'e1.1' = @{ owner = $owner; count = 2; item = @{ at = 4 }; code = @{ Start = 2 }; result = @{ End = 5 } }
    'e1.2' = @{ owner = $owner; count = 2; code = @{ Start = 12 }; result = @{ End = 15 } }
  }
  $place = Read-Places $doc $false @('e1.1', 'e1.2') $index
  if ($place.outside -cne 'aprose' -or $range.Start -ne 0 -or $range.End -ne 16) { throw 'Changed the note range' }
  if ($doc.Reads -ne 1 -or $place.notes_before -ne 0) { throw 'Counted notes before a departing note' }
  $state = Place-State @($place) $index
  $owner.text = 'a[one][two]prose'
  if ($state.Equals((Place-State @($place) $index))) { throw 'Only checked the gaps' }
  foreach ($risk in 'Revisions', 'Bookmarks', 'Comments', 'InlineShapes', 'Tables') {
    $range.$risk = @(1)
    if (Read-Places $doc $false @('e1.1', 'e1.2') $index) { throw "Unsafe note: $risk" }
    $range.$risk = @()
  }
  foreach ($risk in 'Revisions', 'Bookmarks', 'Comments') {
    $mark.$risk = @(1)
    if (Read-Places $doc $false @('e1.1', 'e1.2') $index) { throw "Unsafe mark: $risk" }
    $mark.$risk = @()
  }
  if (Test-FreeMark $mark @(@{ Start = 4; End = 5 })) { throw 'Removed the target of NOTEREF' }
  $mark | Add-Member -Force ScriptMethod MoveStart { $this.Start--; $this.Revisions = @(1) }
  if (Read-Places $doc $false @('e1.1', 'e1.2') $index) { throw 'Moved beside a deleted space' }
  $mark | Add-Member -Force ScriptMethod MoveStart { $this.Start-- }
  $index['e1.2'].result.End = 16
  if ($null -ne (Read-Outside $range.Duplicate @('e1.1', 'e1.2') $index)) { throw 'Accepted a field beyond the note' }
  $index['e1.2'].result.End = 15
  $gap = $range.Duplicate
  $gap | Add-Member -Force ScriptProperty Text { '' }
  if ($null -ne (Read-Outside $gap @('e1.1', 'e1.2') $index)) { throw 'Unreadable prose' }
  $range | Add-Member -Force ScriptProperty Text { throw 'Cannot read this note' }
  $place = Read-Places $doc $false @('e1.1', 'e1.2') $index
  if ($null -ne $place.outside) { throw 'An unreadable note was treated as empty' }
}
Test-NoteProse

function Test-Restore {
  $doc = [pscustomobject]@{ Tracked = $true; Busy = $true }
  $doc | Add-Member ScriptProperty TrackRevisions { $this.Tracked } {
    if ($args[0] -and $this.Busy) { $this.Busy = $false; throw 'Busy' }
    $this.Tracked = $args[0]
  }
  $word = [pscustomobject]@{ Paint = $true; Busy = $true }
  $word | Add-Member ScriptProperty ScreenUpdating { $this.Paint } {
    if ($args[0] -and $this.Busy) { $this.Busy = $false; throw 'Busy' }
    $this.Paint = $args[0]
  }
  $failed = $false
  try { Write-Batch $word $doc { throw 'Stopped' } } catch { $failed = $true }
  if (!$failed -or !$doc.Tracked -or !$word.Paint) { throw 'A transient error left Word settings off' }
  $doc | Add-Member -Force ScriptProperty TrackRevisions { $this.Tracked } {
    if (!$args[0]) { $this.Tracked = $false }
  }
  $script:trackingOff = $false
  try { Write-Batch $word $doc { throw 'Stopped' } } catch {}
  if (!$script:trackingOff -or !$word.Paint) { throw 'Silent tracking failure was lost' }
  $script:trackingOff = $false
}
Test-Restore

function Test-Undo {
  $record = [pscustomobject]@{ IsRecordingCustomRecord = $true; CustomRecordName = 'Ibis'; CustomRecordLevel = 1 }
  $record | Add-Member ScriptMethod EndCustomRecord { $this.IsRecordingCustomRecord = $false }
  foreach ($case in 'nested', 'other', 'stopped') {
    $lost = $record.psobject.Copy()
    switch ($case) {
      'nested' { $lost.CustomRecordLevel++ }
      'other' { $lost.CustomRecordName = 'Other' }
      'stopped' { $lost.IsRecordingCustomRecord = $false }
    }
    $failed = $false
    try { Close-Undo $lost } catch { $failed = $true }
    if (!$failed -or ($case -ne 'stopped' -and !$lost.IsRecordingCustomRecord)) { throw "Undo $case" }
  }
  Close-Undo $record
  if ($record.IsRecordingCustomRecord) { throw 'Did not finish our Undo step' }
}
Test-Undo

# Every thing on the shared list, in a citation and in a bibliography. Word
# lists a link as a field of its own, right after the one it is inside.
function Test-HeldFields {
  $list = Get-Content -Raw "$PSScriptRoot/held.json" | ConvertFrom-Json
  $names = @($list.psobject.Properties.Name | Where-Object { $_ -ne 'about' })
  if (!$names.Count) { throw 'No list' }
  function New-Field($code, $start, $end, $text = 'Vale') {
    $whole = [pscustomobject]@{ Start = 0; End = 0 }
    $whole | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
    @{ Code = @{ Text = $code; Start = $start; Duplicate = $whole }
       Result = @{ Text = $text; Start = $start + 2; End = $end } }
  }
  function New-Fields($all) {
    $fields = [pscustomobject]@{ Count = $all.Count; All = $all }
    $fields | Add-Member ScriptMethod Item { param($i) $this.All[$i - 1] } -PassThru
  }
  foreach ($code in ' ADDIN ZOTERO_ITEM CSL_CITATION {} ', ' ADDIN ZOTERO_BIBL {} CSL_BIBLIOGRAPHY ') {
    foreach ($cause in $names) {
      $changes = $comments = @()
      $one = New-Field $code 10 30
      $all = @($one)
      switch ($cause) {
        comment { $comments = @(@{ start = 14; end = 16 }) }
        picture { $one.Result.Text = 'V' + [char]1 }
        note { $one.Result.Text = 'V' + [char]2 }
        revision { $changes = @(@{ Type = 2; Range = @{ Start = 14; End = 16 } }) }
        link { $all += New-Field ' HYPERLINK "https://example.org" ' 14 24 }
        default { throw "Nothing plants $cause" }
      }
      $all += New-Field $code 40 60
      $read = @(Read-Fields (New-Fields $all) 'b' 0 0 @{})
      if ($read.Count -ne 2 -or !$read[0].held -or $read[0].cause -cne $cause -or $read[1].held) { throw "Lost: $cause" }
    }
    $changes = $comments = @()
    foreach ($shapes in @(), @(1)) {
      $one = New-Field $code 10 30 'V/ale'
      $one.Result.InlineShapes = $shapes
      $read = @(Read-Fields (New-Fields @($one)) 'b' 0 0 @{})
      if ($read[0].held -ne [bool]$shapes.Count) { throw 'A slash or a picture' }
    }
    # A link after the citation is the text's own. A page number inside is held
    # without a name, and a link to a citation's bookmark is still a link.
    foreach ($case in @(' HYPERLINK "https://example.org" ', 34, $false, $null), @(' PAGE ', 14, $true, $null),
                      @(' HYPERLINK \l "ZOTERO_BREF_invented" ', 14, $true, 'link')) {
      $all = @((New-Field $code 10 30), (New-Field $case[0] $case[1] ($case[1] + 4)))
      $read = @(Read-Fields (New-Fields $all) 'b' 0 0 @{})
      if ($read[0].held -ne $case[2] -or $read[0].cause -cne $case[3]) { throw "Wrong for $($case[0])" }
    }
  }
}
Test-HeldFields
