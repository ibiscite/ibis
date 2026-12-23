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

function Paragraph-Snapshot($paragraph) {
  if ($null -eq $paragraph) { return $null }
  @{ text = [string]$paragraph.Range.Text; style = [string]$paragraph.Style.NameLocal; outline_level = [int]$paragraph.OutlineLevel }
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
    preceding = [string]$doc.Range($paragraph.Range.Start, $range.Start).Text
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

# A restyle between note and in-text styles moves every citation, as Zotero
# does: into a new footnote at its place, or out of its note to the note's
# reference, deleting a note left with nothing else in it. Last first, so the
# places still to visit do not move.
function Convert-Notes($doc, $notes, $ids) {
  $moving = @{}
  foreach ($id in $ids) { $moving[$id] = $true }
  if ($notes) {
    for ($i = $doc.Fields.Count; $i -ge 1; $i--) {
      if (!$moving["b$i"]) { continue }
      $field = $doc.Fields.Item($i)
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
    $nextStart = $null
    for ($j = $list.Count; $j -ge 1; $j--) {
      $note = $list.Item($j)
      $cites = @(for ($i = 1; $i -le $note.Range.Fields.Count; $i++) {
        if ($moving["$kind$j.$i"]) { $note.Range.Fields.Item($i) }
      })
      if (!$cites.Count) { continue }
      # Inspect only what lies outside the moved fields, even when Word
      # displays field codes or the prose repeats a citation's exact text.
      $part = $note.Range.Duplicate
      $end = $part.End
      $rest = ''
      foreach ($field in $cites) {
        $part.End = $field.Code.Start - 1
        $rest += [string]$part.Text
        $part.SetRange(($field.Result.End + 1), $end)
      }
      $rest += [string]$part.Text
      $start = $note.Reference.Start
      # "text.1" becomes "text (Vale, 2024)."; a note at the start of a paragraph,
      # or after a space, gets no space of its own before its citation.
      $before = if ($start -gt 0) { [string]$doc.Range($start - 1, $start).Text } else { '' }
      $spaced = $before -and $before -notmatch '^[\s\x02-\x0e]$'
      # Only a deleted mark needs a space in its place before the next citation.
      $gone = !($rest -replace '[\s\x02.,;]')
      if ($gone -and $note.Reference.End -eq $nextStart) { $doc.Range($start, $start).InsertBefore(' ') }
      $nextStart = $start
      for ($k = $cites.Count - 1; $k -ge 0; $k--) {
        $target = $doc.Range($start, $start)
        $target.FormattedText = (Field-Range $cites[$k]).FormattedText
        if ($k -gt 0 -or $spaced) { $doc.Range($start, $start).InsertBefore(' ') }
      }
      if ($gone) {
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
$placement = $null
$undo = $null
while ($null -ne ($line = [Console]::In.ReadLine())) {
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
    if ($null -ne $request.window) {
      if (!('Ibis.WordFocus' -as [type])) {
        Add-Type -Namespace Ibis -Name WordFocus -MemberDefinition '
          [System.Runtime.InteropServices.DllImport("user32.dll")]
          public static extern System.IntPtr GetForegroundWindow();'
      }
      $switched = $switched -or $window.Hwnd -ne $request.window -or
        [Ibis.WordFocus]::GetForegroundWindow().ToInt32() -ne $request.window
    }
    if ($request.action -in 'placement', 'placeholder', 'convert') {
      $switched = $switched -or $doc.ReadOnly -or $doc.ProtectionType -ne -1
    }
    if ($switched) {
      [Console]::Out.WriteLine('{"switched":true}')
      [Console]::Out.Flush()
      continue
    }
    $data = $null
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
        $range = $window.Selection.Range
        $placement = @($window.Hwnd, $range.StoryType, $range.Start, $range.End)
        $data = Selection-Snapshot $doc $range $request.outline
      }
      'placeholder' {
        $range = $window.Selection.Range
        if (!$placement -or ($placement -join ',') -cne (@($window.Hwnd, $range.StoryType, $range.Start, $range.End) -join ',')) {
          [Console]::Out.WriteLine('{"switched":true}')
          [Console]::Out.Flush()
          continue
        }
        $data = Add-Placeholder $doc $range $request
      }
      # Only the answer below may reach standard output: a stray value, such as the count
      # Range.Delete returns, would be read as the answer to this request.
      'remove' { $null = Remove-Placeholder $doc $request }
      'convert' { $null = Convert-Notes $doc $request.notes $request.ids }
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
