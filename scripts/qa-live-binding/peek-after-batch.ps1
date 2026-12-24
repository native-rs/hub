# Only used by the guarded disposable Windows batch fixture. No Windows associations,
# shell-session registration or downloaded scripts. Path itself is the fixed official .75.
function Test-PeekAfterBatch($Hub,$HubExe,$PeekExe,$File,$Flag,$Evidence,[string]$AlreadyVerifiedPath) {
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
    if($AlreadyVerifiedPath){
        # The enclosing physical Hub batch independently verified the exact installed .78 payload.
        $pathExe=$AlreadyVerifiedPath;$expectedVersion='0.3.78'
    }else{
        $name='Path-Rebuilt-Preview-Setup-0.3.75.exe'
        Setup $name 'cb0da5a6bae1975ab33027473b79d458fcc62f6b949147094796307c125429a3' "https://github.com/native-rs/path/releases/download/v0.3.75/$name"
        $expectedVersion='0.3.75';$pathExe=$null
    }
    $k=Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Path.Rebuilt.Preview_is1'
    $actual=[IO.Path]::GetFullPath((Join-Path $k.InstallLocation 'current/Path.exe'))
    if($pathExe -and $pathExe -ine $actual){throw 'Full Path install root changed before route test'}
    $pathExe=$actual
    if($k.DisplayVersion -cne $expectedVersion -or (Get-Item $pathExe).VersionInfo.ProductVersion -cne $expectedVersion){throw 'Not the exact verified full Path'}
    $keys=New-Object -ComObject WScript.Shell
    foreach($mode in 'disabled','enabled'){
        if ($mode -eq 'enabled') {
            # Return to the ordinary catalogue, not the Updates filter. Switch the link
            # through the original installed Hub; do not directly manipulate the .off file.
            [void]$Hub.Proc.CloseMainWindow()
            if (!$Hub.Proc.WaitForExit(6000)) {throw 'Hub did not exit with tray disabled'}
            $Hub=Open-InstalledHubLink $HubExe $Evidence
            $script:proc=$Hub.Proc
            Invoke-HubLinkMenu $Hub 'native.peek' $true 'enable-peek-after-update'
        }
        if((Test-Path -LiteralPath $Flag) -ne ($mode -eq 'disabled')){throw 'Wrong integration state'}
        $profile=Join-Path $env:RUNNER_TEMP "path-after-batch-$mode"
        $null=New-Item $profile -ItemType Directory
        'language = "en"','theme = "light"','auto_update = false','catch_explorer_windows = false','run_in_background = false','dock_enabled = false','directlook_enabled = false','name_index = false','quick_setup_closed = true' | Set-Content (Join-Path $profile 'settings.toml') -Encoding utf8NoBOM
        $p=Start-Process $pathExe -ArgumentList ('"--select='+ $File +'"') -Environment @{PATH_CONFIG_DIR=$profile;RUSTYFILES_CONFIG_DIR=$profile;RUSTYFILES_MULTI_INSTANCE='1';RUSTYFILES_NO_INDEX='1'} -PassThru
        try {
            Wait-ForHubUi {$p.Refresh(); $p.MainWindowHandle -ne [IntPtr]::Zero -and $p.Responding} 'Published Path window did not appear' 35000
            $h=$p.MainWindowHandle
            Start-Sleep -Milliseconds 650
            [void]$keys.AppActivate($p.Id);[void][NativeHubLinkQa]::SetForegroundWindow($h)
            Wait-ForHubUi { [NativeHubLinkQa]::GetForegroundWindow() -eq $h } 'Path did not gain foreground'
            $keys.SendKeys('^+p');Start-Sleep -Milliseconds 300
            $keys.SendKeys('Preview file');Start-Sleep -Milliseconds 220
            $keys.SendKeys('{ENTER}')
            $a=[System.Windows.Automation.AutomationElement]
            $group=[System.Windows.Automation.PropertyCondition]::new($a::NameProperty,'File preview')
            $until=[DateTime]::UtcNow.AddSeconds(25);$ok=$false
            do {
                $providers=@(Get-Process Peek -ErrorAction SilentlyContinue|Where-Object {$_.Path -ieq $PeekExe -and $_.SessionId -eq $p.SessionId})
                if($mode -eq 'disabled'){
                    if($providers.Count){throw 'Disabled provider unexpectedly opened'}
                    $root=$a::FromHandle($h)
                    $local=@($root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$group)|Where-Object {$_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Group -and !$_.Current.IsOffscreen})
                    $ok=$local.Count -gt 0
                } elseif ($providers.Count -gt 1) {
                    throw 'More than one installed Peek process for this session'
                } elseif ($providers.Count -eq 1) {
                    # The exact process starts before Windows creates its visible HWND.
                    # IntPtr.Zero is truthy in pwsh; do not pass it to UI Automation.
                    $provider=$providers[0];$provider.Refresh();$candidate=$provider.MainWindowHandle
                    if($candidate -ne [IntPtr]::Zero -and $provider.Responding){
                        try {
                            $top=$a::FromHandle($candidate)
                            $ok=$top.Current.ProcessId -eq $provider.Id -and
                                $top.Current.Name -ceq 'Peek' -and !$top.Current.IsOffscreen -and
                                $top.Current.BoundingRectangle.Width -ge 600 -and
                                $top.Current.BoundingRectangle.Height -ge 300
                        } catch [System.Windows.Automation.ElementNotAvailableException] { $ok=$false }
                    }
                }
                if(!$ok){Start-Sleep -Milliseconds 180}
            } until($ok -or [DateTime]::UtcNow -gt $until)
            if(!$ok){throw "Published Path command did not resolve correctly: $mode"}
            $screen=[Windows.Forms.Screen]::PrimaryScreen.Bounds
            $img=[Drawing.Bitmap]::new($screen.Width,$screen.Height);$g=[Drawing.Graphics]::FromImage($img)
            try {$g.CopyFromScreen($screen.Location,[Drawing.Point]::Empty,$screen.Size);$img.Save((Join-Path $Evidence "path-peek-$mode.png"))}finally{$g.Dispose();$img.Dispose()}
            if ($mode -eq 'enabled') {
                $provider=$providers[0]
                $provider.Refresh(); $ph=$provider.MainWindowHandle
                if($ph -eq [IntPtr]::Zero){throw 'Verified Peek window disappeared before close'}
                $win=$a::FromHandle($ph)
                if($provider.Path -ine $PeekExe -or $provider.SessionId -ne $p.SessionId -or
                   $win.Current.ProcessId -ne $provider.Id -or $win.Current.Name -cne 'Peek' -or
                   $win.Current.IsOffscreen){throw 'Peek ownership or window changed before close'}
                [void]$keys.AppActivate($provider.Id)
                [void][NativeHubLinkQa]::SetForegroundWindow($ph)
                Wait-ForHubUi { [NativeHubLinkQa]::GetForegroundWindow() -eq $ph } 'Expected installed Peek window in foreground'
                # Close via the normal user action, not the cached main window selected
                # by CloseMainWindow() while the provider was still starting.
                $keys.SendKeys('%{F4}')
                if(!$provider.WaitForExit(5500)){
                    $provider.Refresh()
                    throw "Foreground Peek did not exit after Alt+F4: pid=$($provider.Id), hwnd=$ph, current=$($provider.MainWindowHandle), title=$($provider.MainWindowTitle), responding=$($provider.Responding)"
                }
                Write-Host "Confirmed: exact Peek PID $($provider.Id) closed through its own window after the Path action"
            }
            if ((Get-Process -Name Shell -ErrorAction SilentlyContinue)) {throw 'Unexpected Shell dependency'}
        } finally {
            if (!$p.HasExited) { [void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000) }
            $p.Dispose()
        }
    }
}
