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
  $doc = [pscustomobject]@{ TrackRevisions = $false; Ranges = 0; Surveys = 0; Copies = 0 }
  $doc | Add-Member ScriptMethod Range { param($a, $b) $this.Copies++; @{} }
  $reference = [pscustomobject]@{ Start = 5; End = 6 }
  $reference | Add-Member ScriptProperty Revisions { $doc.Ranges++; @() }
  $note = [pscustomobject]@{ Reference = $reference; Range = @{ StoryType = 2 } }
  $note | Add-Member ScriptMethod Delete {}
  function Find-Field { @{ note = $note; field = $null } }
  function Field-Range {
    $r = [pscustomobject]@{ Start = 3; End = 4; FormattedText = 'text' }
    $r | Add-Member ScriptProperty Revisions { $doc.Ranges++; @() }
    $r
  }
  function Read-Revisions($doc, $story) {
    if ($story -ne 2) { throw 'Expected footnotes' }
    $doc.Surveys++
    return ,@()
  }
  $step = @{ citations = @(@{ id = 'n1.1' }, @{ id = 'n1.2' }) }
  $changes = @()
  Move-Citations $doc @($step, $step)
  if ($doc.Ranges -or $doc.Surveys -or $doc.Copies -ne 4) { throw 'Empty list expired' }
  $changes = @(@{ Type = 1; Range = $reference })
  Move-Citations $doc @($step)
  if ($doc.Ranges -or $doc.Surveys -ne 1 -or $doc.Copies -ne 6) { throw 'Note survey' }
}
Test-Moves
