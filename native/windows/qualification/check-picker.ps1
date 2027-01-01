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
            if ($ReviewQuery.windowOnly) { return }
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
            if ($ReviewQuery.dismiss -and $ReviewQuery.id -ceq 'LibraryStatus') {
                $message = $element.Current.Name -creplace '[\u2066-\u2069]', ''
                if (-not ($ReviewQuery.dismiss | Where-Object { $message.StartsWith($_, [StringComparison]::Ordinal) })) {
                    return @{}
                }
                $close = $element.FindFirst($descendants, [System.Windows.Automation.PropertyCondition]::new(
                    $a::AutomationIdProperty, 'CloseButton'))
                if (-not $close -or $close.Current.IsOffscreen -or -not $close.Current.IsEnabled) { return @{} }
                $close.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                return @{ dismissed = $true }
            }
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
            # Fluent puts marks around a name in a sentence.
            return @{ name = $element.Current.Name -creplace '[\u2066-\u2069]', ''; help = $element.Current.HelpText
                      focused = $element.Current.HasKeyboardFocus; checked = $checked; text = $text }
        }

        if ($Action -ceq 'WelcomeReferences' -and $root.Current.Name -ceq 'Welcome to Ibis') {
            $page = Find-Id 'PageScroll'
            $scroll = $page.GetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern)
            if ($scroll.Current.VerticallyScrollable) { $scroll.SetScrollPercent(-1, 100) }
            $first = Find-Id 'Reference0'
            $last = Find-Id 'Reference1'
            $next = Find-Id 'Next'
            return @{ ready = [bool]($first -and $last -and $next -and -not $first.Current.IsOffscreen -and
                -not $last.Current.IsOffscreen -and -not $next.Current.IsOffscreen) }
        }

        if ($Action -ceq 'PracticeOnPage' -and $root.Current.Name -ceq 'Ibis Picker') {
            # Gallery runs only invoke the sample action. Never press an ordinary delivery button.
            $confirm = Find-Id 'PracticeConfirm'
            $preview = Find-Id 'CitationPreviewButton'
            if ($confirm -and $confirm.Current.IsEnabled -and -not $confirm.Current.IsOffscreen -and
                $preview -and -not $preview.Current.IsOffscreen -and
                ($preview.Current.Name -creplace '^Citation: ', '' -creplace '[\u2066-\u2069]', '') -ceq $ReviewQuery.preview) {
                $confirm.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                return @{ ready = $true }
            }
            return @{ ready = $false }
        }

        if ($Action -ceq 'HomeSelectDocuments' -and $root.Current.Name -ceq 'Ibis' -and -not $root.Current.IsOffscreen) {
            $item = Find-Id 'DocumentsItem'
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

        if ($Action -ceq 'HomeLibraryFocus' -and $root.Current.Name -ceq 'Ibis') {
            $control = Find-LibraryControl
            if ($control -and $control.Current.IsEnabled) {
                # A window still busy refuses the focus; the caller asks again.
                try { $control.SetFocus() } catch { return @{ ready = $false } }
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
            $citations = @()
            $finding = $false
            foreach ($item in $root.FindAll($descendants, $any)) {
                $id = $item.Current.AutomationId
                if ($id -ceq 'HomeCitation') { $citations += $item.Current.Name }
                if (-not $item.Current.IsOffscreen -and $item.Current.Name -cmatch '\bclouds2052\b') {
                    $finding = $true
                }
            }
            $problem = Find-Id 'Problem'
            $name = if ($document -and -not $document.Current.IsOffscreen) { $document.Current.Name }
            return @{ document = $name; finding = $finding; citations = $citations
                      problem = [bool]($problem -and -not $problem.Current.IsOffscreen) }
        }

        if ($Action -ceq 'ReadFormatPreview' -and $root.Current.Name -ceq 'Ibis Picker') {
            $format = Find-Id 'FormatChooser'
            $filter = Find-Id 'MenuFilter'
            if (-not $filter -or $filter.Current.IsOffscreen) { return @{ open = $false; format = $format.Current.Name; ready = $format.Current.IsEnabled } }
            $value = $filter.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
            if ($null -ne $ReviewQuery.query -and $value.Current.Value -cne $ReviewQuery.query) {
                $value.SetValue($ReviewQuery.query)
            }
            $choice = if ($ReviewQuery.choice) { Find-Id "style-$($ReviewQuery.choice)" }
            $selection = $null
            $highlight = if ($choice -and $choice.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$selection) -and
                             $selection.Current.IsSelected) { $choice.Current.Name }
            $page = Find-Id 'SampleViewport'
            $list = Find-Id 'MenuList'
            $beside = if ($page -and $list) {
                $aRect = $list.Current.BoundingRectangle
                $bRect = $page.Current.BoundingRectangle
                -not $aRect.IsEmpty -and -not $bRect.IsEmpty -and
                    ($aRect.Right -le $bRect.Left -or $bRect.Right -le $aRect.Left) -and
                    $aRect.Top -lt $bRect.Bottom -and $bRect.Top -lt $aRect.Bottom
            }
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
            return @{ open = $true; format = $format.Current.Name; highlight = $highlight; preview = $preview; beside = [bool]$beside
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
                # Format choices are whole, invokable Settings cards.
                $choice = Find-Named $ReviewQuery.detailChoice
                if ($choice -and -not $choice.GetCurrentPropertyValue($a::IsInvokePatternAvailableProperty)) {
                    return @{ detailChoiceVisible = $false; reason = 'Choice is not invokable' }
                }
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
            $rowVisible = $false
            if ($exactFocus -and $ReviewQuery.checkRow) {
                $layout = Find-Id 'Layout'
                $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
                for ($row = $walker.GetParent($focused); $row; $row = $walker.GetParent($row)) {
                    if ($row.Current.AutomationId -eq 'Layout') { break }
                    if ($row.Current.Name -ceq $ReviewQuery.target) {
                        $bounds = $row.Current.BoundingRectangle
                        $rowVisible = -not $bounds.IsEmpty -and $layout.Current.BoundingRectangle.Contains($bounds)
                        break
                    }
                }
            }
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
                      rowVisible = $rowVisible
                      toggle = $(if ($exactFocus) { $toggle.Current.ToggleState.ToString() }) }
        }

        if ($Action) {
            $chosen = $false
            if ($root.Current.ProcessId -eq $Owner -and $root.Current.Name -ceq 'Ibis Picker' -and
                -not $root.Current.IsOffscreen) {
                switch ($Action) {
                    'SearchActions' {
                        $library = Find-Id 'LibraryButton'
                        $screen = Find-Id 'ScreenSearch'
                        $close = Find-Id 'ClosePicker'
                        return @{ library = $library.Current.AcceleratorKey; screen = $screen.Current.AcceleratorKey
                                  close = $close.Current.AcceleratorKey; screenName = $screen.Current.Name }
                    }
                    'LibraryMenu' {
                        $chosen = [bool](Find-PopupItem ('Choose Folder' + [char]0x2026) ([System.Windows.Automation.ControlType]::MenuItem))
                    }
                    { $_ -in 'LibraryButton', 'DetailsClose', 'CitationPreviewButton', 'cmd-Actions', 'details', 'references', 'pin' } {
                        $button = Find-PopupId $Action
                        if ($button -and $button.Current.IsEnabled) {
                            $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                            $chosen = $true
                        }
                    }
                    'SetAfter' {
                        $after = Find-PopupItem 'Text after' ([System.Windows.Automation.ControlType]::Edit)
                        if ($after -and -not $after.Current.IsOffscreen -and $after.Current.IsEnabled) {
                            $after.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue([string]$ReviewQuery)
                            $chosen = $true
                        }
                    }
                    'ReadPage' {
                        $page = Find-PopupItem 'Page' ([System.Windows.Automation.ControlType]::Edit)
                        $search = Find-Id 'Search'
                        $chosen = $page -and $page.Current.HasKeyboardFocus -and (!$search -or $search.Current.IsOffscreen) -and
                            -not (Find-Id 'MenuFilter') -and
                            $page.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value -ceq $ReviewQuery
                    }
                    { $_ -in 'EditFirst', 'EditSecond', 'RecoverPage', 'Undo', 'Redo' } {
                        $button = [System.Windows.Automation.ControlType]::Button
                        $item = switch ($Action) {
                            'EditFirst' {
                                $row = Find-Id 'ChosenReference0'
                                if ($row -and !$row.Current.IsOffscreen -and $row.Current.Name.StartsWith('A Gazetteer of Invented Harbours')) { $row }
                            }
                            'EditSecond' {
                                $row = Find-Id 'ChosenReference1'
                                if ($row -and !$row.Current.IsOffscreen -and $row.Current.Name.StartsWith('Lanterns at the Edge of Maps')) { $row }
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
                        $keep = Find-Id 'order'
                        if ($keep -and -not $keep.Current.IsOffscreen) {
                            $chosen = $keep.Current.Name -ceq 'Use Style Order'
                            if ($Action -eq 'EnableKeepOrder' -and $keep.Current.Name -ceq 'Keep My Order') {
                                $keep.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                                $chosen = $true
                            }
                        }
                    }
                    'ReadReferenceMenu' {
                        $citation = Find-PopupId 'copy-one'
                        $key = Find-PopupId 'copy-key'
                        $chosen = [bool]($citation -and $citation.Current.IsEnabled -and $key -and $key.Current.IsEnabled)
                    }
                    { $_ -in 'ReadBibliographyPalette', 'ReadAddPalette' } {
                        $name = if ($Action -ceq 'ReadAddPalette') { 'Add Reference' + [char]0x2026 } else { 'Deliver Bibliography Entry' }
                        # In the list: an empty library has a button with the same name.
                        $list = Find-Id 'MenuList'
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
                $pageId = $SettingsPage
                $label = switch ($SettingsPage) {
                    'General' { 'Open Ibis' }
                    'Libraries' { 'Library details' }
                    'Ibis Picker' { $pageId = 'Picker'; 'Picker size' }
                    'Citing' { 'Paste into the app you came from' }
                    'Shortcuts' { 'Edit Page or Locator' }
                    'AI Apps' { $pageId = 'Ai'; 'AI access' }
                    'About' { 'Copy Version ' + [char]0x00B7 + ' Ibis' }
                }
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
            references = $null; undo = $false; resumed = $false
        }

        $focused = $a::FocusedElement
        $ownsFocus = $focused -and $focused.Current.ProcessId -eq $Owner -and $focused.Current.HasKeyboardFocus
        $search = Find-Id 'Search'
        $filter = Find-Id 'MenuFilter'
        $inMenu = $filter -and -not $filter.Current.IsOffscreen
        if ($inMenu) { $search = $filter }
        if ($search -and $search.Current.ControlType.ProgrammaticName -ceq 'ControlType.Edit' -and
            -not $search.Current.IsOffscreen -and $search.Current.IsEnabled) {
            $evidence.search = $true
            $pattern = $null
            if ($search.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
                if ($pattern.Current.Value -cin @('', 'invented', 'vale 417', 'lantern', 'harbour', 'muller', 'edit page or locator', 'start over', 'deliver bibliography entry')) {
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
            $known = @('Search', 'cmd-Actions', 'add-row:0', 'show-paper:0', 'order', 'MenuFilter', 'MenuList', 'Results', 'FormatChooser', 'EmptyPrimary',
                'CitationPreviewButton', 'MainButton', 'DetailsClose')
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
        $labels = @('A Gazetteer of Invented Harbours', 'Lanterns at the Edge of Maps', 'Edit Page or Locator', 'Start Over', 'Deliver Bibliography Entry',
            'Invented lamp survey', 'Invented lantern census', 'Quartzite atlas', 'A quartz census', 'Basalt notes, east', 'Basalt notes, west', 'Invented pebble ledger')
        $headings = @('Best matches', 'Closest matches', 'Cited here recently', 'Recently added', 'Pasted list')
        $list = if ($inMenu) { Find-Id 'MenuList' } else { Find-Named 'Search results' }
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

        $details = Find-Id 'DetailsClose'
        $evidence.details = [bool]($details -and -not $details.Current.IsOffscreen)
        $preview = Find-Id 'CitationPreviewButton'
        if ($preview -and -not $preview.Current.IsOffscreen) {
            $firstChosen = Find-Id 'ChosenReference0'
            $evidence.chosenOpen = [bool]($firstChosen -and -not $firstChosen.Current.IsOffscreen)
            # "2 works" includes the highlighted addition. "2 chosen" is confirmed.
            # Only strip the exact visible badge from the end of the card's accessible name.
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
                $badge.Cached.Name -cmatch '\A([1-9][0-9]*)(?: chosen| works)?\z' -and
                [int]::TryParse($Matches[1], [ref]$count) -and
                $name.EndsWith(', ' + $badge.Cached.Name, [StringComparison]::Ordinal)) {
                if ($count -gt 1) { $evidence.references = $count }
                $name = $name.Substring(0, $name.Length - $badge.Cached.Name.Length - 2)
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
