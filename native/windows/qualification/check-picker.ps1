# Drive the given Ibis window and report the sample picker fields.
param(
    [Parameter(Mandatory)][long]$Handle,
    [Parameter(Mandatory)][int]$Owner,
    [ValidateSet('Shortcuts', 'Libraries', 'Appearance')][string]$SettingsPage,
    [switch]$ChooseApa
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
try {
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
    $a = [System.Windows.Automation.AutomationElement]
    $descendants = [System.Windows.Automation.TreeScope]::Descendants
    $any = [System.Windows.Automation.Condition]::TrueCondition
    $root = $a::FromHandle([IntPtr]$Handle)
    function Find-Named($name) {
        $condition = [System.Windows.Automation.PropertyCondition]::new($a::NameProperty, $name)
        $root.FindFirst($descendants, $condition)
    }
    function Find-Id($id) {
        $condition = [System.Windows.Automation.PropertyCondition]::new($a::AutomationIdProperty, $id)
        $root.FindFirst($descendants, $condition)
    }

    if ($ChooseApa) {
        $chosen = $false
        if ($root.Current.ProcessId -eq $Owner -and $root.Current.Name -ceq 'Ibis Picker' -and
            -not $root.Current.IsOffscreen) {
            $apa = Find-Named 'APA'
            if ($apa) {
                $apa.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
                (Find-Named 'Search library').SetFocus()
                $chosen = $true
            } else {
                $format = Find-Id 'FormatChooser'
                if ($format -and $format.Current.IsEnabled) {
                    $menu = $format.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
                    if ($menu.Current.ExpandCollapseState -eq 'Collapsed') { $menu.Expand() }
                }
            }
        }
        @{ chosen = $chosen } | ConvertTo-Json -Compress
        exit
    }

    if ($SettingsPage) {
        $found = $false
        if ($root.Current.ProcessId -eq $Owner -and $root.Current.Name -ceq 'Ibis Settings') {
            $label = switch ($SettingsPage) {
                'Shortcuts' { 'Open Ibis' }
                'Libraries' { 'Replace Library' + [char]0x2026 }
                'Appearance' { 'Show authors' }
            }
            $control = Find-Named $label
            $found = $control -and -not $control.Current.IsOffscreen
            if (-not $found) {
                $page = Find-Named $SettingsPage
                $selection = $null
                if ($page -and $page.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$selection)) {
                    $selection.Select()
                }
            }
        }
        @{ settings = $found } | ConvertTo-Json -Compress
        exit
    }

    $evidence = [ordered]@{
        window = $root.Current.ProcessId -eq $Owner -and $root.Current.Name -ceq 'Ibis Picker' -and
            -not $root.Current.IsOffscreen
        search = $false; focus = 'outside'; query = 'other'
        results = $false; titles = @(); selected = @(); preview = 'unavailable'
    }

    $focused = $a::FocusedElement
    $ownsFocus = $focused -and $focused.Current.ProcessId -eq $Owner -and $focused.Current.HasKeyboardFocus
    $search = Find-Named 'Search library'
    if ($search -and $search.Current.ControlType.ProgrammaticName -ceq 'ControlType.Edit' -and
        -not $search.Current.IsOffscreen -and $search.Current.IsEnabled) {
        $evidence.search = $true
        $pattern = $null
        if ($search.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
            if ($pattern.Current.Value -cin @('', 'vale')) { $evidence.query = $pattern.Current.Value }
        }
    }

    # The picker's own control that holds the keyboard, by AutomationId (x:Name).
    # Any other owned control reports only its AutomationId and control type.
    if ($ownsFocus) {
        $evidence.focus = 'other'
        $known = @('Search', 'ActionsButton', 'ScreenSearchButton', 'OpenSettingsButton', 'Results', 'FormatChooser', 'CopyCitation')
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

    $labels = @('Maps of islands that drift', 'Lantern gardens and the rhythm of imaginary cities')
    $list = Find-Named 'Search results'
    if ($list -and -not $list.Current.IsOffscreen) {
        $evidence.results = $true
        foreach ($item in $list.FindAll($descendants, $any)) {
            $name = $item.Current.Name
            if ($name -cin $labels -and -not $item.Current.IsOffscreen) { $evidence.titles += $name }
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

    $preview = Find-Named 'Citation preview'
    if (-not $preview) {
        $preview = Find-Id 'Preview'
    }
    if ($preview -and -not $preview.Current.IsOffscreen) {
        $text = $null
        $value = $preview.Current.Name
        if ($preview.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern, [ref]$text)) {
            $value = $text.DocumentRange.GetText(256).Trim()
        }
        $evidence.preview = 'other'
        if ($value -cin @('(Reed & Vale, 2025)', '(Vale, 2024)')) { $evidence.preview = $value }
    }
    $evidence | ConvertTo-Json -Compress -Depth 3
} catch [System.Windows.Automation.ElementNotAvailableException] {
    @{ transient = 'element changed' } | ConvertTo-Json -Compress
} catch {
    @{ error = $_.Exception.GetType().Name; line = $_.InvocationInfo.ScriptLineNumber } | ConvertTo-Json -Compress
    exit 1
}
