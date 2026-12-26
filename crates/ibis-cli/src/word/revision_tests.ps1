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

# Two moves with tracking off must never go back to the range collection.
# When the reference is inserted, check both fields in the note's own story.
function Test-Moves {
  $doc = [pscustomobject]@{ TrackRevisions = $false; Ranges = 0; Surveys = 0; Copies = 0; Body = '' }
  $doc | Add-Member ScriptMethod Range {
    param($a, $b)
    if ($a -ne 5 -or $b -ne 5) { throw 'Wrong reference position' }
    $this.Copies++
    [pscustomobject]@{} | Add-Member ScriptProperty FormattedText { '' } { $doc.Body = $args[0] + $doc.Body } -PassThru
  }
  $reference = [pscustomobject]@{ Start = 5; End = 6 }
  $reference | Add-Member ScriptProperty Revisions { $doc.Ranges++; @() }
  $note = [pscustomobject]@{ Reference = $reference; Range = @{ StoryType = 2; Text = 'text text' }; Deleted = $false }
  $note | Add-Member ScriptMethod Delete { $this.Deleted = $true }
  $r = [pscustomobject]@{ Start = 3; End = 9; FormattedText = 'A p. 8' }
  $r | Add-Member ScriptProperty Revisions { $doc.Ranges++; @() }
  $r | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
  $other = $r.psobject.Copy()
  $other.FormattedText = 'B p. 4'
  $owner = @{ note = $note; reference = $reference; text = $note.Range.Text }
  $index = @{
    'n1.1' = @{ owner = $owner; item = @{ code = 'A'; text = 'text' }
      code = @{ Text = 'A'; Start = 4; Duplicate = $r }; result = @{ Text = 'text'; End = 8 } }
    'n1.2' = @{ owner = $owner; item = @{ code = 'B'; text = 'text' }
      code = @{ Text = 'B'; Start = 11; Duplicate = $other }; result = @{ Text = 'text'; End = 15 } }
  }
  function Read-Revisions($doc, $story) {
    if ($story -ne 2) { throw 'Expected footnotes' }
    $doc.Surveys++
    return ,@()
  }
  $step = @{ citations = @(@{ id = 'n1.1' }, @{ id = 'n1.2' }) }
  $changes = @()
  Move-Citations $doc @($step, $step) $index
  if ($doc.Ranges -or $doc.Surveys -or $doc.Copies -ne 4) { throw 'Empty list expired' }
  $changes = @(@{ Type = 1; Range = $reference })
  Move-Citations $doc @($step) $index
  if ($doc.Ranges -or $doc.Surveys -ne 1 -or $doc.Copies -ne 6) { throw 'Note survey' }
  if ($doc.Body -cne ('A p. 8B p. 4' * 3)) { throw 'Wrong source or page order' }
  $note.Deleted = $false
  $doc | Add-Member -Force ScriptMethod Range { $note.Range.Text = 'text new prose text'; @{} }
  $failed = $false
  try { Move-Citations $doc @($step) $index } catch { $failed = $true }
  if (!$failed -or $note.Deleted) { throw 'Deleted prose typed while copying citations' }
  $note.Range.Text = 'text text'
  $doc | Add-Member -Force ScriptMethod Range { @{} }
  $r | Add-Member -Force ScriptProperty FormattedText { throw 'Cannot read this field' }
  $failed = $false
  try { Move-Citations $doc @($step) $index } catch { $failed = $true }
  if (!$failed -or $note.Deleted) { throw 'Deleted a note after a failed field read' }
}
Test-Moves

# The reference of a tracked insertion is inserted under tracking. The
# copied field already carries its revision. Leave the body alone if copying
# fails, and never swallow the failure after creating the note.
function Test-Note {
  $notes = [pscustomobject]@{ Added = $false; Result = @{} }
  $notes | Add-Member ScriptMethod Add {
    param($target)
    if (!$doc.TrackRevisions -or $target.Start -ne 11) { throw 'Wrong note reference' }
    $this.Added = $true
    # A live range ending at an insertion can expand to include it.
    $whole.End++
    @{ Range = $this.Result }
  }
  $doc = [pscustomobject]@{ TrackRevisions = $false; Footnotes = $notes }
  $doc | Add-Member ScriptMethod Range { param($a, $b) @{ Start = $a; End = $b } }
  $whole = [pscustomobject]@{ Start = 0; End = 0; Deleted = $false; FormattedText = 'source A, p. 8' }
  $whole | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
  $whole | Add-Member ScriptMethod Delete { $this.Deleted = $true; 1 }
  $index = @{ b1 = @{ code = @{ Start = 4; Duplicate = $whole; Text = 'A' }; result = @{ End = 10; Text = 'p. 8' }
    item = @{ code = 'A'; text = 'p. 8' } } }
  $step = @{ step = 'to-note'; id = 'b1'; remove = '' }
  $word = @{ ScreenUpdating = $true }
  $changes = @(@{ Type = 1; Range = @{ Start = 3; End = 11 } })
  Write-Batch $word $doc { Move-Citations $doc @($step) $index }
  if ($whole.End -ne 11) { throw 'Deleted the new note reference with the source' }
  if (!$whole.Deleted -or $notes.Result.FormattedText -cne $whole.FormattedText -or
      $doc.TrackRevisions -or !$word.ScreenUpdating) { throw 'Note transfer' }
  $whole.Deleted = $notes.Added = $false
  $notes.Result = [pscustomobject]@{}
  $failed = $false
  try { Write-Batch $word $doc { Move-Citations $doc @($step) $index } } catch { $failed = $true }
  if (!$failed -or !$notes.Added -or $whole.Deleted -or $doc.TrackRevisions -or
      !$word.ScreenUpdating) { throw 'Interrupted note transfer' }
  $notes.Result = @{}
  $whole | Add-Member -Force ScriptMethod Delete { 0 }
  $failed = $false
  try { Write-Batch $word $doc { Move-Citations $doc @($step) $index } } catch { $failed = $true }
  if (!$failed) { throw 'Ignored failed source deletion' }
  $whole | Add-Member -Force ScriptMethod Delete { $this.Deleted = $true; 1 }
  $notes.Result = [pscustomobject]@{}
  $notes.Result | Add-Member ScriptProperty FormattedText { '' } { $index.b1.result.Text = 'p. 9' }
  $failed = $false
  try { Write-Batch $word $doc { Move-Citations $doc @($step) $index } } catch { $failed = $true }
  if (!$failed -or $whole.Deleted) { throw 'Deleted a changed page after copying the original' }
}
Test-Note

function Test-Edits {
  $font = [pscustomobject]@{ Italic = 9999999; SmallCaps = -1; Underline = 9999999; Subscript = -1; Superscript = 0 }
  $font | Add-Member ScriptProperty Bold { 0 } { throw 'Unnecessary font write' }
  $result = [pscustomobject]@{ Font = $font }
  $result | Add-Member ScriptProperty Text { 'abc' } { throw 'Unnecessary text write' }
  $code = [pscustomobject]@{}
  $code | Add-Member ScriptProperty Text { 'a' } { throw 'Unnecessary code write' }
  $field = [pscustomobject]@{ Result = $result; Code = $code }
  $edit = ConvertFrom-Json '{"id":"b1","expect":"a","code":"a","text":"abc","oldText":"abc","spans":[]}'
  Write-Edits @{ b1 = @{ field = $field } } @($edit)
  if ($font.Italic -or $font.SmallCaps -or $font.Subscript -or $font.Underline) { throw 'Inherited formatting' }
  $edit.spans = ,@(0, 3, 'icup')
  Write-Edits @{ b1 = @{ field = $field } } @($edit)
  if ($font.Italic -ne -1 -or $font.SmallCaps -ne -1 -or $font.Underline -ne 1 -or
      $font.Superscript -ne -1) { throw 'Uniform formatting' }

  $span = [pscustomobject]@{ Font = @{} }
  $span | Add-Member ScriptMethod SetRange { param($a, $b) $this.Font.Start = $a; $this.Font.End = $b }
  $field = @{ Code = @{ Text = 'a' }; Result = @{ Text = ''; Start = 17; Font = $font; Duplicate = $span } }
  $edit.oldText = ''
  $edit.spans = ,@(1, 3, 'bs')
  $edit.code = 'A'
  $edit.text = 'ABC'
  Write-Edits @{ b1 = @{ field = $field } } @($edit)
  if ($field.Code.Text -cne 'A' -or $field.Result.Text -cne 'ABC' -or $font.Italic -or
      $span.Font.Start -ne 18 -or $span.Font.End -ne 20 -or $span.Font.Bold -ne -1 -or
      $span.Font.Subscript -ne -1) { throw 'Partial formatting' }
  $edit | Add-Member NoteProperty codeOnly $true
  $field = [pscustomobject]@{ Code = @{ Text = 'a' } }
  $field | Add-Member ScriptProperty Result { throw 'Touched a code-only result' }
  Write-Edits @{ b1 = @{ field = $field } } @($edit)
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
  $second = @{ Code = @{ Text = 'B' }; Result = @{ Text = '2'; Font = @{} } }
  $first = [pscustomobject]@{ Value = '1'; Font = @{} }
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
  try { Write-Edits $index $edits } catch { $failed = $true }
  if (!$failed -or $first.Text -cne 'one' -or $second.Code.Text -cne 'B' -or
      $second.Result.Text -cne 'typed while updating A') { throw 'Overwrote a later edit' }
}
Test-ChangedDuringWrite

function Test-EmptyResult {
  $result = [pscustomobject]@{ Font = @{}; Start = 20; End = 20 }
  $result | Add-Member ScriptProperty Text { '' } { }
  $field = @{ Code = @{ Text = 'A' }; Result = $result }
  $edit = @{ id = 'b1'; expect = 'A'; code = 'A'; oldText = ''; text = 'abc'; spans = ,@(0, 3, 'i') }
  $failed = $false
  try { Write-Edits @{ b1 = @{ field = $field } } @($edit) } catch { $failed = $true }
  if (!$failed -or $result.Font.Count) { throw 'Formatted an empty result after a failed write' }
}
Test-EmptyResult

function Test-NoteProse {
  $changes = @()
  $doc = [pscustomobject]@{ Footnotes = @{ Count = 0 } }
  $doc | Add-Member ScriptMethod Range { @{ Text = 'body' } }
  $range = [pscustomobject]@{ Start = 0; End = 16 }
  $range | Add-Member ScriptProperty Duplicate { $this.psobject.Copy() }
  $range | Add-Member ScriptMethod SetRange { param($a, $b) $this.Start = $a; $this.End = $b }
  $range | Add-Member ScriptProperty Text { 'a[one]prose[two]'.Substring($this.Start, $this.End - $this.Start) }
  $paragraphs = [pscustomobject]@{}
  $paragraphs | Add-Member ScriptMethod Item { @{ Range = @{ Start = 0 } } }
  $owner = @{ range = $range; reference = @{ Paragraphs = $paragraphs } }
  $index = @{
    'e1.1' = @{ owner = $owner; count = 2; item = @{ at = 4 }; code = @{ Start = 2 }; result = @{ End = 5 } }
    'e1.2' = @{ owner = $owner; count = 2; code = @{ Start = 12 }; result = @{ End = 15 } }
  }
  $place = Read-Places $doc $false @('e1.1', 'e1.2') $index
  if ($place.outside -cne 'aprose' -or $range.Start -ne 0 -or $range.End -ne 16) { throw 'Changed the note range' }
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
