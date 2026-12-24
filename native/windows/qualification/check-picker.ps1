# Read and drive an owned picker window, one JSON request and response per line.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes

function Read-Picker([long]$Handle, [int]$Owner, [string]$SettingsPage, [string]$Action, $ReviewQuery) {
    try {
        $a = [System.Windows.Automation.AutomationElement]
        $descendants = [System.Windows.Automation.TreeScope]::Descendants
        $any = [System.Windows.Automation.Condition]::TrueCondition
        $root = $a::FromHandle([IntPtr]$Handle)
        if (-not $root -or $root.Current.ProcessId -ne $Owner) { return @{ window = $false } }
        if ($Action -cin @('KeepClipboard', 'RestoreClipboard')) {
            Add-Type -AssemblyName System.Windows.Forms
            $clipboard = [System.Windows.Forms.Clipboard]
            if ($Action -ceq 'KeepClipboard') {
                $data = $clipboard::GetDataObject()
                $script:prior = [System.Windows.Forms.DataObject]::new()
                if ($data) {
                    foreach ($format in $data.GetFormats($false)) {
                        if ($format -in 'DataObject', 'Ole Private Data') { continue }
                        if ($format -notin 'UnicodeText','Text','OEMText','Locale','HTML Format','Rich Text Format',
                            'CanIncludeInClipboardHistory','CanUploadToCloudClipboard','ExcludeClipboardContentFromMonitorProcessing') {
                            return @{ ready = $false }
                        }
                        $script:prior.SetData($format, $false, $data.GetData($format, $false))
                    }
                }
            } else {
                if ($clipboard::GetText() -cne $ReviewQuery) { return @{ ready = $false } }
                # On a thread that ends: this one waits for the next request, and Windows holds up
                # every later copy until the window that wrote the last one answers.
                $runspace = [runspacefactory]::CreateRunspace()
                $runspace.ApartmentState = 'STA'
                $runspace.Open()
                $restore = [powershell]::Create()
                $restore.Runspace = $runspace
                $null = $restore.AddScript({
                    param($data)
                    if ($data.GetFormats($false).Length) { [System.Windows.Forms.Clipboard]::SetDataObject($data, $true) }
                    else { [System.Windows.Forms.Clipboard]::Clear() }
                }).AddArgument($script:prior).Invoke()
                $restore.Dispose()
                $runspace.Dispose()
                if ($clipboard::GetText() -cne [string]$script:prior.GetData('UnicodeText')) { return @{ ready = $false } }
            }
            return @{ ready = $true }
        }
        function Find-Named($name, $type) {
            $condition = [System.Windows.Automation.PropertyCondition]::new($a::NameProperty, $name)
            if ($type) {
                $control = [System.Windows.Automation.PropertyCondition]::new($a::ControlTypeProperty, $type)
                $condition = [System.Windows.Automation.AndCondition]::new([System.Windows.Automation.Condition[]]@($condition, $control))
            }
            $root.FindFirst($descendants, $condition)
        }
        function Find-PopupItem($name, $type) {
            $condition = [System.Windows.Automation.PropertyCondition]::new($a::NameProperty, $name)
            if ($type) {
                $control = [System.Windows.Automation.PropertyCondition]::new($a::ControlTypeProperty, $type)
                $condition = [System.Windows.Automation.AndCondition]::new([System.Windows.Automation.Condition[]]@($condition, $control))
            }
            Find-PopupElement $condition
        }
        function Find-PopupId($id) {
            Find-PopupElement ([System.Windows.Automation.PropertyCondition]::new($a::AutomationIdProperty, $id))
        }
        function Find-PopupElement($condition) {
            $item = $root.FindFirst($descendants, $condition)
            # The rest of a long review is reached by scrolling.
            if ($item -and ($ReviewQuery.scrolled -or -not $item.Current.IsOffscreen)) { return $item }
            $owned = [System.Windows.Automation.PropertyCondition]::new($a::ProcessIdProperty, $Owner)
            foreach ($popup in $a::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $owned)) {
                $item = $popup.FindFirst($descendants, $condition)
                if ($item -and ($ReviewQuery.scrolled -or -not $item.Current.IsOffscreen)) { return $item }
            }
        }
        function Find-Id($id) {
            $condition = [System.Windows.Automation.PropertyCondition]::new($a::AutomationIdProperty, $id)
            $root.FindFirst($descendants, $condition)
        }

        # Each person in the reference form repeats the same names, so a field also has a position.
        function Find-Field($name, $position) {
            $named = [System.Windows.Automation.PropertyCondition]::new($a::NameProperty, $name)
            $edit = [System.Windows.Automation.PropertyCondition]::new($a::ControlTypeProperty,
                [System.Windows.Automation.ControlType]::Edit)
            $both = [System.Windows.Automation.AndCondition]::new([System.Windows.Automation.Condition[]]@($named, $edit))
            $found = $root.FindAll($descendants, $both)
            if ($found.Count -gt $position) { $found[$position] }
        }

        if ($Action -ceq 'OpenReaderLink') {
            $link = Find-Id 'PreviewLink'
            if ($link -and $link.Current.IsEnabled -and -not $link.Current.IsOffscreen) {
                $link.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                return @{ ready = $true }
            }
            return @{ ready = $false }
        }
        if ($Action -ceq 'SearchReaderLink') {
            $search = Find-PopupId 'PreviewLinkSearch'
            if ($search -and $search.Current.HasKeyboardFocus) {
                $value = $search.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
                if ($value.Current.Value -cne 'tidal') { $value.SetValue('tidal') }
                elseif (Find-PopupItem '1 result' $null) { return @{ ready = $true } }
            }
            return @{ ready = $false }
        }

        function Expand-Control($control) {
            if ($control -and $control.Current.IsEnabled) {
                $menu = $control.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
                if ($menu.Current.ExpandCollapseState -eq 'Collapsed') { $menu.Expand() }
            }
        }

        if ($Action -ceq 'HomeReviewControl') {
            $element = if ($ReviewQuery.id) { Find-PopupId $ReviewQuery.id }
                       elseif ($null -ne $ReviewQuery.field) { Find-Field $ReviewQuery.name $ReviewQuery.field }
                       else { Find-PopupItem $ReviewQuery.name }
            if (-not $element) { return @{} }
            if (-not $element.Current.IsEnabled) { return @{ disabled = $true } }
            if ($ReviewQuery.focus) {
                try { $element.SetFocus() } catch { return @{} }
            }
            $toggle = $null
            $checked = if ($element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$toggle)) {
                $toggle.Current.ToggleState.ToString()
            }
            $value = $null
            $text = if ($element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$value)) {
                $value.Current.Value
            }
            return @{ name = $element.Current.Name; focused = $element.Current.HasKeyboardFocus; checked = $checked; text = $text }
        }

        if ($Action -ceq 'ReadWelcome' -and $root.Current.Name -ceq 'Welcome to Ibis') {
            $progress = Find-Id 'Progress'
            if ($progress -and $progress.Current.Name -match 'Step [^0-9]*([1234])[^0-9]* of [^0-9]*4') {
                $step = [int]$Matches[1]
                $page = Find-Id 'PageScroll'
                $heading = Find-Id 'Heading'
                $bounds = $root.Current.BoundingRectangle
                $area = $page.Current.BoundingRectangle
                $fills = $page -and $heading -and -not $page.Current.IsOffscreen -and -not $heading.Current.IsOffscreen -and
                    $area.Width -ge $bounds.Width * .85 -and $area.Height -ge $bounds.Height * .55 -and
                    $heading.Current.BoundingRectangle.Width -ge $bounds.Width * .3
                return @{ step = $step; fills = [bool]$fills; practiced = [bool](Find-Named 'Try Again') }
            }
            return @{ step = 0 }
        }
        if ($Action -cin @('WelcomeNext', 'WelcomeSkip') -and $root.Current.Name -ceq 'Welcome to Ibis') {
            $button = if ($Action -ceq 'WelcomeNext') { Find-Id 'Next' } else { Find-Id 'Alternative' }
            if ($button -and $button.Current.IsEnabled -and -not $button.Current.IsOffscreen) {
                $button.SetFocus()
                return @{ focused = $button.Current.HasKeyboardFocus; ready = $button.Current.HasKeyboardFocus }
            }
            return @{ focused = $false }
        }

        if ($Action -cin @('HomeLibraryCheckFocus', 'HomeLibraryState') -and $root.Current.Name -ceq 'Ibis') {
            $button = Find-Id 'home-check-library'
            $visible = $button -and -not $button.Current.IsOffscreen -and $button.Current.Name -ceq 'Check Library'
            if ($Action -ceq 'HomeLibraryCheckFocus') {
                if ($visible -and $button.Current.IsEnabled) {
                    $button.SetFocus()
                    return @{ focused = $button.Current.HasKeyboardFocus }
                }
                return @{ focused = $false }
            }
            $file = Find-Id 'LibraryName'
            $tidy = Find-Id 'home-tidy-file'
            $checked = Find-Id 'LibraryChecked'
            $references = Find-Id 'LibraryReferences'
            $start = Find-Id 'LibraryRefresh'
            $history = Find-Id 'CitedMessage'
            $refresh = Find-Id 'CitedRefresh'
            $problem = Find-Id 'Problem'
            $summary = Find-Id 'LibraryReportMessage'
            $note = Find-Id 'LibraryReportNote'
            # Each review entry groups its title and field comparisons in one selectable block.
            $finding = $entry = $comparison = $false
            if ($summary -and -not $summary.Current.IsOffscreen) {
                foreach ($row in $root.FindAll($descendants, $any)) {
                    if ($row.Current.IsOffscreen) { continue }
                    switch -Regex ($row.Current.Name) {
                        'lantern2026.*not-a-doi' { $finding = $true }
                        'fen2025' { $entry = $true }
                        '(?m)^doi\s+.*https://doi\.org/10\.5555/Bridges.*10\.5555/Bridges' { $comparison = $true }
                    }
                }
            }
            return @{ start = [bool]($start -and $start.Current.IsEnabled -and -not $start.Current.IsOffscreen)
                      tidy = [bool]($tidy -and $tidy.Current.IsEnabled -and -not $tidy.Current.IsOffscreen)
                      checked = $(if ($checked) { $checked.Current.Name })
                      references = $(if ($references) { $references.Current.Name })
                      enabled = [bool]($visible -and $button.Current.IsEnabled)
                      file = $(if ($file -and -not $file.Current.IsOffscreen) { $file.Current.Name })
                      history = [bool]($history -and -not $history.Current.IsOffscreen)
                      ready = [bool]($refresh -and $refresh.Current.IsEnabled -and -not $refresh.Current.IsOffscreen)
                      problem = [bool]($problem -and -not $problem.Current.IsOffscreen)
                      summary = [bool]($summary -and -not $summary.Current.IsOffscreen -and $summary.Current.Name)
                      offline = [bool]($note -and -not $note.Current.IsOffscreen -and $note.Current.Name -match 'Online actions')
                      finding = $finding
                      entry = $entry
                      comparison = $comparison }
        }

        if ($Action -cin @('HomeSelectLibrary', 'HomeSelectDocuments', 'HomeSelectCited', 'HomeCitedSinceOpening', 'HomeCitedState',
                          'HomeCitedFocusRefresh', 'HomeCitedClipboard') -and
            $root.Current.Name -ceq 'Ibis' -and -not $root.Current.IsOffscreen) {
            if ($Action -ceq 'HomeCitedClipboard') {
                Add-Type -AssemblyName System.Windows.Forms
                $clipboard = [System.Windows.Forms.Clipboard]::GetDataObject()
                if (-not $clipboard) { return @{} }
                if ($ReviewQuery.title) {
                    return @{ text = $clipboard.GetData('UnicodeText', $false) -like ('*' + $ReviewQuery.title + '*') }
                }
                $html = $clipboard.GetData('HTML Format', $false)
                $fragment = $null
                if ($html -match '(?m)^StartFragment:\s*(\d+)\r?\nEndFragment:\s*(\d+)') {
                    $utf8 = [System.Text.Encoding]::UTF8
                    $bytes = $utf8.GetBytes($html)
                    $start = [int]$Matches[1]
                    $end = [int]$Matches[2]
                    if ($start -le $end -and $end -le $bytes.Length) {
                        $fragment = $utf8.GetString($bytes, $start, $end - $start)
                    }
                }
                return @{ text = $clipboard.GetData('UnicodeText', $false) -ceq $ReviewQuery.text
                          html = $null -ne $fragment -and $fragment.Trim() -ceq $ReviewQuery.html
                          rtf = $clipboard.GetData('Rich Text Format', $false) -ceq $ReviewQuery.rtf }
            }
            if ($Action -ceq 'HomeCitedFocusRefresh') {
                $refresh = Find-Id 'CitedRefresh'
                if ($refresh -and $refresh.Current.IsEnabled -and -not $refresh.Current.IsOffscreen) {
                    $refresh.SetFocus()
                    return @{ focused = $refresh.Current.HasKeyboardFocus }
                }
                return @{ focused = $false }
            }
            if ($Action -ceq 'HomeCitedState') {
                $reference = Find-Named 'An Anonymous Almanac'
                $empty = Find-Named 'Recent citations will appear here after you cite.'
                $bibliography = Find-Id 'CitedBibliographyText'
                $copy = Find-Named 'Copy Citation' ([System.Windows.Automation.ControlType]::Button)
                $copyVisible = $copy -and -not $copy.Current.IsOffscreen
                $status = Find-Id 'CitedStatus'
                $focused = $a::FocusedElement
                $export = Find-Named 'Export References' ([System.Windows.Automation.ControlType]::Button)
                $existing = Find-Named 'Something is already there with that name. Choose another name or place; Ibis never replaces it.'
                return @{ historical = [bool]($reference -and -not $reference.Current.IsOffscreen)
                          bibliography = [bool]($bibliography -and
                                                $bibliography.Current.Name -match 'An Anonymous Almanac')
                          groupList = [bool]($bibliography -and $bibliography.Current.Name -match 'Invented Harbours' -and
                                           $bibliography.Current.Name -match 'Lanterns at the Edge' -and
                                           $bibliography.Current.Name -notmatch 'Anonymous Almanac')
                          copy = [bool]$copyVisible
                          copyFocused = [bool]($copyVisible -and $copy.Current.HasKeyboardFocus -and
                                               $copy.Current.HelpText -ceq 'An Anonymous Almanac')
                          copied = [bool]($status -and $status.Current.Name -ceq 'Citation copied.')
                          export = [bool]($export -and -not $export.Current.IsOffscreen)
                          focusName = $focused.Current.Name
                          focusHelp = $focused.Current.HelpText
                          exportFocused = [bool]($focused -and $focused.Current.ProcessId -eq $Owner -and
                                                  $focused.Current.Name -ceq 'Export References' -and
                                                  $focused.Current.HelpText -ceq 'Visual Studio Code')
                          exported = [bool]((Find-Named 'Saved the references.'))
                          existing = [bool]($existing -and -not $existing.Current.IsOffscreen)
                          empty = [bool]($empty -and -not $empty.Current.IsOffscreen) }
            }

            if ($Action -ceq 'HomeCitedSinceOpening') {
                $filter = Find-Id 'CitedHistory'
                if (-not $filter -or $filter.Current.IsOffscreen -or -not $filter.Current.IsEnabled) {
                    return @{ selected = $false }
                }
                $filter.SetFocus()
                return @{ selected = $filter.Current.HasKeyboardFocus }
            }
            $item = switch -CaseSensitive ($Action) {
                'HomeSelectLibrary' { Find-Id 'LibraryItem' }
                'HomeSelectDocuments' { Find-Id 'DocumentsItem' }
                default { Find-Id 'CitedItem' }
            }
            $selection = $null
            if ($item -and $item.Current.IsEnabled -and -not $item.Current.IsOffscreen -and
                $item.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$selection)) {
                $selection.Select()
                return @{ selected = $true }
            }
            return @{ selected = $false }
        }

        if ($Action -ceq 'HomeDocumentDialog' -and $root.Current.ClassName -ceq '#32770') {
            # Windows exposes the focused file-name combo or its edit child, depending on the dialog provider.
            $field = $a::FocusedElement
            return @{ ready = [bool]($field -and $field.Current.ProcessId -eq $Owner -and
                $field.Current.HasKeyboardFocus -and ($field.Current.AutomationId -cin @('1148', '1001') -or
                ($field.Current.ControlType -eq [System.Windows.Automation.ControlType]::Edit -and
                 $field.Current.Name -ceq 'File name:'))) }
        }

        function Find-LibraryControl {
            $control = Find-Id $ReviewQuery.id
            if ($control -and $ReviewQuery.id -ceq 'LibrarySearch' -and
                $control.Current.ControlType -ne [System.Windows.Automation.ControlType]::Edit) {
                $edit = [System.Windows.Automation.PropertyCondition]::new($a::ControlTypeProperty,
                    [System.Windows.Automation.ControlType]::Edit)
                $control = $control.FindFirst($descendants, $edit)
            }
            $control
        }

        if ($Action -ceq 'HomeEditReady' -and $root.Current.Name -ceq 'Ibis') {
            $field = Find-LibraryControl
            $value = $null
            return @{ ready = [bool]($field -and $field.TryGetCurrentPattern(
                [System.Windows.Automation.ValuePattern]::Pattern, [ref]$value) -and
                $value.Current.Value -ceq $ReviewQuery.text) }
        }

        if ($Action -ceq 'HomeLibraryFocus' -and $root.Current.Name -ceq 'Ibis') {
            $control = Find-LibraryControl
            if ($control -and $control.Current.IsEnabled) {
                $control.SetFocus()
                return @{ ready = $control.Current.HasKeyboardFocus }
            }
            return @{ ready = $false }
        }

        if ($Action -ceq 'HomeLibraryRow' -and $root.Current.Name -ceq 'Ibis') {
            $row = Find-Named $ReviewQuery.title ([System.Windows.Automation.ControlType]::ListItem)
            $selection = $null
            if ($row -and $row.Current.AutomationId -ceq 'LibraryRow' -and $row.Current.IsEnabled -and
                $row.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$selection)) {
                if ($ReviewQuery.select) { $selection.Select() }
                if ($ReviewQuery.add) { $selection.AddToSelection() }
                if ($ReviewQuery.focus -and -not $row.Current.IsOffscreen) { $row.SetFocus() }
                return @{ found = $true; selected = $selection.Current.IsSelected; focused = $row.Current.HasKeyboardFocus
                          details = $row.Current.HelpText; top = $row.Current.BoundingRectangle.Top }
            }
            return @{ found = $false; selected = $false }
        }

        if ($Action -ceq 'HomeLibraryNotes' -and $root.Current.Name -ceq 'Ibis') {
            $notes = Find-Named $ReviewQuery.text ([System.Windows.Automation.ControlType]::Text)
            return @{ found = [bool]($notes -and -not $notes.Current.IsOffscreen -and $notes.Current.Name -ceq $ReviewQuery.text) }
        }

        if ($Action -ceq 'HomeRecentDocument' -and $root.Current.Name -ceq 'Ibis') {
            $recent = Find-Named $ReviewQuery.name ([System.Windows.Automation.ControlType]::Button)
            if ($recent -and $recent.Current.IsEnabled -and -not $recent.Current.IsOffscreen) {
                $recent.SetFocus()
                return @{ focused = $recent.Current.HasKeyboardFocus }
            }
            return @{ focused = $false }
        }

        if ($Action -cin @('HomeChooseDocument', 'HomeReport') -and $root.Current.Name -ceq 'Ibis') {
            if ($Action -ceq 'HomeChooseDocument') {
                $choose = Find-Id 'HomeChooseDocument'
                if (-not $choose -or $choose.Current.IsOffscreen) {
                    $choose = Find-Id 'ChooseItem'
                }
                if ($choose -and $choose.Current.IsEnabled -and -not $choose.Current.IsOffscreen) {
                    # Opening a modal dialog can block Invoke until it closes. Drive the focused button with a key.
                    $choose.SetFocus()
                    return @{ ready = $choose.Current.HasKeyboardFocus }
                }
                return @{ ready = $false }
            }

            if ($ReviewQuery.focus) {
                $control = Find-Id $ReviewQuery.focus
                if ($control -and $control.Current.IsEnabled -and -not $control.Current.IsOffscreen) {
                    $control.SetFocus()
                    return @{ focused = $control.Current.HasKeyboardFocus }
                }
                return @{ focused = $false }
            }
            $document = Find-Id 'HomeDocumentName'
            $actions = @()
            $citations = @()
            $finding = $false
            foreach ($item in $root.FindAll($descendants, $any)) {
                $id = $item.Current.AutomationId
                if ($id -clike 'home-*' -and -not $item.Current.IsOffscreen) {
                    $actions += @{ id = $id; name = $item.Current.Name; enabled = $item.Current.IsEnabled
                                   focus = $item.Current.HasKeyboardFocus; help = $item.Current.HelpText }
                }
                if ($id -ceq 'HomeCitation') { $citations += $item.Current.Name }
                if (-not $item.Current.IsOffscreen -and $item.Current.Name -cmatch '\bclouds2052\b') {
                    $finding = $true
                }
            }
            $problem = Find-Id 'Problem'
            $name = if ($document -and -not $document.Current.IsOffscreen) { $document.Current.Name }
            return @{ document = $name; finding = $finding; actions = $actions; citations = $citations
                      problem = [bool]($problem -and -not $problem.Current.IsOffscreen) }
        }

        if ($Action -ceq 'ReadFormatPreview' -and $root.Current.Name -ceq 'Ibis Picker') {
            $format = Find-Id 'FormatChooser'
            $filter = if (Find-PopupId 'FormatOnce') { Find-Id 'Search' }
            if (-not $filter) { return @{ open = $false; format = $format.Current.Name; ready = $format.Current.IsEnabled } }
            $value = $filter.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
            if ($null -ne $ReviewQuery.query -and $value.Current.Value -cne $ReviewQuery.query) {
                $value.SetValue($ReviewQuery.query)
            }
            $choice = if ($ReviewQuery.choice) { Find-PopupId "FormatChoice-$($ReviewQuery.choice)" }
            $selection = $null
            $highlight = if ($choice -and $choice.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$selection) -and
                             $selection.Current.IsSelected) { $choice.Current.Name }
            $page = Find-PopupId 'FormatPreviewPage'
            $scroll = $null
            $scrollPercent = if ($page -and $page.TryGetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern, [ref]$scroll)) {
                $scroll.Current.VerticalScrollPercent
            }
            $noteInView = $false
            $preview = @{}
            foreach ($part in 'Sentence', 'Heading', 'Bibliography', 'Note', 'Unavailable') {
                $item = Find-PopupId "FormatPreview$part"
                if (-not $item) { continue }
                if ($part -eq 'Note' -and $page) {
                    $bounds = $item.Current.BoundingRectangle
                    $noteInView = -not $bounds.IsEmpty -and $page.Current.BoundingRectangle.Contains($bounds)
                }
                $text = $null
                if ($item.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern, [ref]$text)) {
                    $preview[$part] = $text.DocumentRange.GetText(-1).TrimEnd([char[]]"`r`n")
                } else {
                    $preview[$part] = $item.Current.Name
                }
            }
            return @{ open = $true; format = $format.Current.Name; highlight = $highlight; preview = $preview
                      query = $value.Current.Value; searchFocused = $filter.Current.HasKeyboardFocus
                      choiceStatus = $(if ($choice) { $choice.Current.ItemStatus })
                      pageFocused = [bool]($page -and $page.Current.HasKeyboardFocus); scrollPercent = $scrollPercent
                      noteInView = $noteInView
                      empty = [bool](Find-PopupId 'FormatNoMatches')
                      saveError = [bool](Find-PopupId 'FormatError')
                      searchError = [bool](Find-PopupId 'FormatSearchError') }
        }

        if ($Action -ceq 'SettingsSearch' -and $root.Current.Name -ceq 'Ibis Settings') {
            $listItem = [System.Windows.Automation.ControlType]::ListItem
            if ($ReviewQuery.page) {
                $item = Find-Named $ReviewQuery.page $listItem
                $selection = $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern)
                $selection.Select()
                return @{ selected = $selection.Current.IsSelected }
            }
            if ($ReviewQuery.back) {
                $back = Find-Id 'PART_BackButton'
                if (-not $back -or $back.Current.IsOffscreen) { return @{ backFocused = $false } }
                $back.SetFocus()
                return @{ backFocused = $back.Current.HasKeyboardFocus }
            }
            if ($ReviewQuery.detailChoice) {
                $name = "Select $([char]0xB7) $($ReviewQuery.detailChoice)"
                $choice = Find-Named $name ([System.Windows.Automation.ControlType]::Button)
                $layout = Find-Id 'Layout'
                if (-not $choice -or -not $layout) { return @{ detailChoiceVisible = $false } }
                $bounds = $choice.Current.BoundingRectangle
                $viewport = $layout.Current.BoundingRectangle
                return @{ detailChoiceVisible = [bool](-not $choice.Current.IsOffscreen -and
                                                       -not $bounds.IsEmpty -and $viewport.Contains($bounds))
                          choiceBounds = $bounds.ToString(); viewportBounds = $viewport.ToString() }
            }

            $focused = $a::FocusedElement
            if ($focused -and $focused.Current.ProcessId -ne $Owner) { $focused = $null }
            $edit = $null
            if ($box = Find-Id 'SearchBox') {
                $condition = [System.Windows.Automation.PropertyCondition]::new($a::ControlTypeProperty,
                    [System.Windows.Automation.ControlType]::Edit)
                $edit = $box.FindFirst($descendants, $condition)
            }
            $suggestion = $false
            if ($ReviewQuery.suggestion) { $suggestion = [bool](Find-PopupItem $ReviewQuery.suggestion $listItem) }
            $toggle = $null
            $exactFocus = $focused -and $focused.Current.Name -ceq $ReviewQuery.target -and
                $focused.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$toggle)
            $targetControl = $null
            if ($ReviewQuery.targetControl) {
                $name = [System.Windows.Automation.PropertyCondition]::new($a::NameProperty, $ReviewQuery.targetControl)
                $isToggle = [System.Windows.Automation.PropertyCondition]::new($a::IsTogglePatternAvailableProperty, $true)
                $condition = [System.Windows.Automation.AndCondition]::new([System.Windows.Automation.Condition[]]@($name, $isToggle))
                $targetControl = $root.FindFirst($descendants, $condition)
            }
            $pane = Find-Id 'PART_PaneToggleButton'
            $heading = Find-Id 'PageTitle'
            return @{ page = $heading.Current.Name; suggestion = $suggestion
                      paneToggle = [bool]($pane -and -not $pane.Current.IsOffscreen)
                      focus = $(if ($focused) { $focused.Current.Name })
                      focusId = $(if ($focused) { $focused.Current.AutomationId })
                      paneFocused = [bool]($pane -and $pane.Current.HasKeyboardFocus)
                      searchVisible = [bool]($edit -and -not $edit.Current.IsOffscreen)
                      searchFocused = [bool]($edit -and $edit.Current.HasKeyboardFocus)
                      targetPresent = [bool]$targetControl
                      targetEnabled = [bool]($targetControl -and $targetControl.Current.IsEnabled)
                      targetFocused = [bool]($exactFocus -and -not $focused.Current.IsOffscreen)
                      toggle = $(if ($exactFocus) { $toggle.Current.ToggleState.ToString() }) }
        }

        if ($Action) {
            $chosen = $false
            if ($root.Current.ProcessId -eq $Owner -and $root.Current.Name -ceq 'Ibis Picker' -and
                -not $root.Current.IsOffscreen) {
                switch ($Action) {
                    'FormatOption' {
                        $type = [System.Windows.Automation.ControlType]::MenuItem
                        $choice = Find-PopupItem $ReviewQuery.choice $type
                        if ($choice -and $choice.Current.IsEnabled) {
                            $choice.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                            $chosen = $true
                        } elseif ($submenu = Find-PopupItem $ReviewQuery.menu $type) {
                            Expand-Control $submenu
                        } else {
                            Expand-Control (Find-PopupId 'FormatOptions')
                        }
                    }
                    'PinAPA' {
                        $row = Find-PopupId 'FormatChoice-apa'
                        if ($row) {
                            $pin = $row.FindFirst($descendants, [System.Windows.Automation.PropertyCondition]::new(
                                $a::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button))
                            if ($pin -and $pin.Current.IsEnabled -and -not $pin.Current.IsOffscreen) {
                                $pin.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                                $chosen = $true
                            }
                        }
                    }
                    { $_ -in 'FormatOnce', 'DetailsAdd', 'CitationPreviewButton', 'CitationOptions', 'ActionsButton' } {
                        $button = Find-PopupId $Action
                        if ($button -and $button.Current.IsEnabled) {
                            $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                            $chosen = $true
                        }
                    }
                    'SetAfter' {
                        $after = Find-Named 'Text after' ([System.Windows.Automation.ControlType]::Edit)
                        if ($after -and -not $after.Current.IsOffscreen -and $after.Current.IsEnabled) {
                            $after.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue([string]$ReviewQuery)
                            $chosen = $true
                        }
                    }
                    'ReadPage' {
                        $page = Find-Named 'Page' ([System.Windows.Automation.ControlType]::Edit)
                        $chosen = $page -and $page.Current.HasKeyboardFocus -and -not (Find-PopupId 'FormatOnce') -and
                            $page.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value -ceq $ReviewQuery
                    }
                    { $_ -in 'EditFirst', 'RecoverPage', 'Undo', 'Redo' } {
                        $button = [System.Windows.Automation.ControlType]::Button
                        $item = switch ($Action) {
                            'EditFirst' {
                                $buttons = [System.Windows.Automation.PropertyCondition]::new($a::ControlTypeProperty, $button)
                                foreach ($row in $root.FindAll($descendants, $buttons)) {
                                    if (-not $row.Current.IsOffscreen -and $row.Current.Name.StartsWith('A Gazetteer of Invented Harbours')) {
                                        $row
                                        break
                                    }
                                }
                            }
                            'RecoverPage' { Find-PopupItem 'Page' $button }
                            default { Find-PopupItem $Action ([System.Windows.Automation.ControlType]::MenuItem) }
                        }
                        if ($item -and $item.Current.IsEnabled) {
                            $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                            $chosen = $true
                        }
                    }
                    'ChooseYearOnly' {
                        $form = Find-Named 'Show as' ([System.Windows.Automation.ControlType]::ComboBox)
                        $year = Find-PopupItem 'Year only'
                        if ($year) {
                            $year.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
                            $chosen = $true
                            if ($form) {
                                $menu = $form.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
                                if ($menu.Current.ExpandCollapseState -eq 'Expanded') { $menu.Collapse() }
                            }
                        } elseif ($form -and -not $form.Current.IsOffscreen) { Expand-Control $form }
                    }
                    { $_ -in 'EnableKeepOrder', 'ReadKeepOrder' } {
                        $keep = Find-PopupItem 'Keep My Order'
                        if ($keep) {
                            $toggle = $keep.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
                            $chosen = $toggle.Current.ToggleState -eq 'On'
                            if ($Action -eq 'EnableKeepOrder' -and -not $chosen) {
                                $toggle.Toggle()
                                $chosen = $true
                            }
                        } else {
                            # Open the card, then its own menu.
                            $card = Find-PopupId 'CitationOptions'
                            if (-not $card) { $card = Find-Id 'CitationPreviewButton' }
                            if ($card -and -not $card.Current.IsOffscreen) {
                                $card.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                            }
                        }
                    }
                    'ReadReferenceMenu' {
                        $kind = [System.Windows.Automation.ControlType]::MenuItem
                        $page = Find-PopupItem 'Edit Page or Locator' $kind
                        $copy = Find-PopupItem 'Copy' $kind
                        if ($page -and $page.Current.IsEnabled -and $copy) {
                            Expand-Control $copy
                            $key = Find-PopupItem 'Copy Citation Key' $kind
                            $chosen = [bool]($key -and $key.Current.IsEnabled)
                        }
                    }
                    { $_ -in 'ReadBibliographyPalette', 'ReadAddPalette' } {
                        $name = if ($Action -ceq 'ReadAddPalette') { 'Add Reference' + [char]0x2026 } else { 'Deliver Bibliography Entry' }
                        # In the list: an empty library has a button with the same name.
                        $list = Find-Named 'Search results'
                        $command = if ($list) {
                            $list.FindFirst($descendants, [System.Windows.Automation.PropertyCondition]::new($a::NameProperty, $name))
                        }
                        $chosen = [bool]($command -and -not $command.Current.IsOffscreen)
                    }
                }
            }
            return @{ chosen = $chosen }
        }

        if ($SettingsPage) {
            $found = $false
            if ($root.Current.ProcessId -eq $Owner -and $root.Current.Name -ceq 'Ibis Settings') {
                $label = switch ($SettingsPage) {
                    'General' { 'Open Ibis' }
                    'Libraries' { 'Library details' }
                    'Citing' { 'Paste into the app you came from' }
                    'Shortcuts' { 'Edit Page or Locator' }
                    'AI Apps' { 'Pause All AI Access' }
                    'About' { 'Copy Version ' + [char]0x00B7 + ' Ibis' }
                }
                $pageId = if ($SettingsPage -ceq 'AI Apps') { 'Ai' } else { $SettingsPage }
                $title = Find-Id 'PageTitle'
                if ($title -and $title.Current.Name -ceq $SettingsPage) {
                    $controls = [System.Windows.Automation.PropertyCondition]::new($a::NameProperty, $label)
                    foreach ($control in $root.FindAll($descendants, $controls)) {
                        # The card title alone can be visible with the recorder disabled.
                        if ($SettingsPage -ceq 'General' -and (-not $control.Current.IsEnabled -or
                            $control.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button)) {
                            continue
                        }
                        if (-not $control.Current.IsOffscreen) {
                            $found = $true
                            break
                        }
                    }
                } else {
                    $page = Find-Id "SettingsPage$pageId"
                    $selection = $null
                    if ($page -and $page.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$selection)) {
                        $selection.Select()
                    }
                }
            }
            return @{ settings = $found }
        }

        $evidence = [ordered]@{
            window = $root.Current.ProcessId -eq $Owner -and $root.Current.Name -ceq 'Ibis Picker' -and
                -not $root.Current.IsOffscreen
            search = $false; focus = 'outside'; query = 'other'
            results = $false; titles = @(); headings = @(); selected = @(); preview = 'unavailable'
            readsAs = $null; references = $null; undo = $false; resumed = $false
        }

        $focused = $a::FocusedElement
        $ownsFocus = $focused -and $focused.Current.ProcessId -eq $Owner -and $focused.Current.HasKeyboardFocus
        $search = Find-Id 'Search'
        if ($search -and $search.Current.ControlType.ProgrammaticName -ceq 'ControlType.Edit' -and
            -not $search.Current.IsOffscreen -and $search.Current.IsEnabled) {
            $evidence.search = $true
            $pattern = $null
            if ($search.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
                if ($pattern.Current.Value -cin @('', 'invented', 'vale 417', 'lantern', 'harbour', 'muller', 'reference actions', 'start over', 'deliver bibliography entry')) {
                    $evidence.query = $pattern.Current.Value
                }
                if ($null -ne $ReviewQuery) {
                    $evidence.reviewQuery = $pattern.Current.Value -ceq $ReviewQuery
                }
            }
        }

        # The picker's own control that holds the keyboard, by AutomationId (x:Name).
        # Any other owned control reports only its AutomationId and control type.
        if ($ownsFocus) {
            $evidence.focus = 'other'
            $known = @('Search', 'ActionsButton', 'Results', 'FormatChooser', 'EmptyPrimary',
                'CitationPreviewButton', 'CopyCitation')
            $ancestor = $focused
            $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
            for ($depth = 0; $ancestor -and $depth -lt 20; $depth++) {
                if ($ancestor.Current.AutomationId -cin $known) {
                    $evidence.focus = $ancestor.Current.AutomationId
                    break
                }
                $ancestor = $walker.GetParent($ancestor)
            }
            if ($evidence.focus -ceq 'other') {
                $evidence.other = "$($focused.Current.AutomationId) $($focused.Current.ControlType.ProgrammaticName)"
            }
        }

        $format = Find-Id 'FormatChooser'
        $evidence.libraryReady = [bool]($format -and $format.Current.IsEnabled -and -not $format.Current.IsOffscreen)
        $labels = @('A Gazetteer of Invented Harbours', 'Lanterns at the Edge of Maps', 'Reference Actions', 'Start Over', 'Deliver Bibliography Entry',
            'Invented lantern census', 'Quartzite atlas', 'A quartz census', 'Basalt notes, east', 'Basalt notes, west', 'Invented pebble ledger')
        $headings = @('Best matches', 'Closest matches', 'Cited here recently', 'Recently added', 'Pasted list')
        $list = Find-Named 'Search results'
        if ($list -and -not $list.Current.IsOffscreen) {
            $evidence.results = $true
            foreach ($item in $list.FindAll($descendants, $any)) {
                if ($item.Current.IsOffscreen) { continue }
                $name = $item.Current.Name
                if ($name -cin $labels) { $evidence.titles += $name }
                if ($name -cin $headings -and $name -cnotin $evidence.headings) { $evidence.headings += $name }
            }
            $selection = $null
            if ($list.TryGetCurrentPattern([System.Windows.Automation.SelectionPattern]::Pattern, [ref]$selection)) {
                foreach ($item in $selection.Current.GetSelection()) {
                    if ($item.Current.IsOffscreen) { continue }
                    $names = @($item.Current.Name)
                    foreach ($child in $item.FindAll($descendants, $any)) { $names += $child.Current.Name }
                    $evidence.selected += @($labels | Where-Object { $_ -cin $names })
                }
            }
        }

        $details = Find-Id 'DetailsAdd'
        $evidence.details = [bool]($details -and -not $details.Current.IsOffscreen)
        $preview = Find-Id 'CitationPreviewButton'
        if ($preview -and -not $preview.Current.IsOffscreen) {
            # With several references the card shows a count badge, silent to screen readers (raw
            # view), and its name ends with the engine's count label in the reading language, such as
            # ", 2 chosen". The count comes from the badge's digits, so it holds in any language.
            $name = $preview.Current.Name
            $raw = [System.Windows.Automation.CacheRequest]::new()
            $raw.TreeFilter = [System.Windows.Automation.Automation]::RawViewCondition
            $raw.Add($a::NameProperty)
            $raw.Add($a::IsOffscreenProperty)
            $scope = $raw.Activate()
            try {
                $badge = $root.FindFirst($descendants,
                    [System.Windows.Automation.PropertyCondition]::new($a::AutomationIdProperty, 'ReferencesLabel'))
            } finally { $scope.Dispose() }
            $count = 0
            if ($badge -and -not $badge.Cached.IsOffscreen -and
                [int]::TryParse($badge.Cached.Name, [System.Globalization.NumberStyles]::Integer,
                    [System.Globalization.CultureInfo]::CurrentCulture, [ref]$count) -and $count -gt 1) {
                $evidence.references = $count
                $name = $name -creplace '(?s), [^,]*$', ''
            }
            # Fluent wraps the citation variable in a bidirectional isolate.
            # A citation that is being drawn anew has no place for a moment.
            $place = $preview.Current.BoundingRectangle
            if (-not $place.IsEmpty) { $evidence.previewTop = [int]($place.Top - $root.Current.BoundingRectangle.Top) }
            $evidence.preview = $name -creplace '^Citation: ', '' -creplace '(?s)^\u2068(.*)\u2069$', '$1'
        }
        if ($null -ne $ReviewQuery) {
            $empty = Find-Id 'EmptyTitle'
            $evidence.empty = [bool]($empty -and -not $empty.Current.IsOffscreen)
            if ($evidence.empty) {
                foreach ($id in 'EmptyPrimary', 'EmptySecondary') {
                    $button = Find-Id $id
                    $evidence[$id] = [bool]($button -and -not $button.Current.IsOffscreen -and
                        $button.Current.BoundingRectangle.Height -gt 0 -and $button.Current.BoundingRectangle.Width -gt 0)
                }
            }
            $included = Find-Named 'In citation'
            $evidence.inCitation = [bool]($included -and -not $included.Current.IsOffscreen)
        }
        $readsAs = Find-Id 'ReadsAs'
        if ($readsAs -and -not $readsAs.Current.IsOffscreen) {
            $evidence.readsAs = $readsAs.Current.Name -creplace '[\u2066-\u2069]', ''
        }
        $undo = Find-Named 'Undo' ([System.Windows.Automation.ControlType]::Button)
        $evidence.undo = [bool]($undo -and $undo.Current.IsEnabled -and -not $undo.Current.IsOffscreen)
        $resume = Find-Named 'Where you left off, just now'
        $evidence.resumed = [bool]($resume -and -not $resume.Current.IsOffscreen)
        return $evidence
    } catch [System.Windows.Automation.ElementNotAvailableException] {
        return @{ transient = 'element changed' }
    } catch {
        return @{ error = $_.Exception.GetType().Name; line = $_.InvocationInfo.ScriptLineNumber }
    }
}

while ($null -ne ($line = [Console]::ReadLine())) {
    $request = ConvertFrom-Json -InputObject $line
    Read-Picker $request.handle $request.owner $request.settingsPage $request.action $request.reviewQuery | ConvertTo-Json -Compress -Depth 3
}
