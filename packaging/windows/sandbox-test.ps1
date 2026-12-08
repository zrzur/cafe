# Full install test of both Windows installers on a clean Windows (Windows
# Sandbox). Runs by itself at sign-in (sandbox-test.wsb), writes PASS/FAIL
# lines to report.txt next to it, then closes the sandbox.
#
# The test folder holds: Zrzur-Cafe-*-setup.exe, Zrzur-Cafe-Server-*-setup.exe,
# talkers.exe (voice bots, from `cargo build --example talkers`).

$ErrorActionPreference = "Continue"
$T = Split-Path -Parent $MyInvocation.MyCommand.Path
$report = "$T\report.txt"
Set-Content $report "Zrzur Café install test, $(Get-Date -Format s), $([Environment]::OSVersion.VersionString)" -Encoding UTF8
$script:fails = 0
function Check($name, [bool]$ok, $detail = "") {
    $line = "{0}  {1}{2}" -f ($(if ($ok) { "PASS" } else { "FAIL" })), $name, $(if ($detail) { "  ($detail)" } else { "" })
    if (-not $ok) { $script:fails++ }
    Add-Content $report $line -Encoding UTF8
}
function Note($text) { Add-Content $report "      $text" -Encoding UTF8 }
function Web($url, $method = "GET", $body = $null, $headers = @{}, $session = $null) {
    try {
        $p = @{ Uri = $url; Method = $method; UseBasicParsing = $true; Headers = $headers; TimeoutSec = 10 }
        if ($body) { $p.Body = $body; $p.ContentType = "application/json" }
        if ($session) { $p.WebSession = $session }
        $r = Invoke-WebRequest @p
        return @{ code = [int]$r.StatusCode; text = $r.Content; raw = $r }
    } catch {
        $c = 0; if ($_.Exception.Response) { $c = [int]$_.Exception.Response.StatusCode }
        return @{ code = $c; text = "$_" }
    }
}
function Listening($port) { [bool](Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue) }
function WaitFor([scriptblock]$cond, $secs) { for ($i = 0; $i -lt $secs * 2; $i++) { if (& $cond) { return $true }; Start-Sleep -Milliseconds 500 }; return $false }

$server = Get-ChildItem "$T\Zrzur-Cafe-Server-*-windows-setup.exe" | Select-Object -First 1
$player = Get-ChildItem "$T\Zrzur-Cafe-*-windows-setup.exe" | Where-Object { $_.Name -notlike "*Server*" } | Select-Object -First 1
Note "server setup: $($server.Name)  player setup: $($player.Name)"
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Note "running as administrator: $admin"

# ---------- the server ----------
$t0 = Get-Date
$p = Start-Process $server.FullName -ArgumentList "/S" -Wait -PassThru
Check "server installer ends without error" ($p.ExitCode -eq 0) "exit $($p.ExitCode), $([int]((Get-Date) - $t0).TotalSeconds) s"
$dir = "C:\Program Files\Zrzur Cafe Server"
Check "program files in place" ((Test-Path "$dir\zrzur-cafe-box.exe") -and (Test-Path "$dir\livekit-server.exe") -and (Test-Path "$dir\LIVEKIT-LICENSE") -and (Test-Path "$dir\uninstall.exe"))
$svc = Get-CimInstance Win32_Service -Filter "Name='ZrzurCafeBox'"
Check "service installed, starts with Windows" ($svc -and $svc.StartMode -eq "Auto") "$($svc.StartMode) as $($svc.StartName)"
Check "service runs as Local Service (not SYSTEM)" ($svc.StartName -eq "NT AUTHORITY\LocalService")
Check "service is running" (WaitFor { (Get-Service ZrzurCafeBox).Status -eq "Running" } 20)
$fail = (sc.exe qfailure ZrzurCafeBox) -join " "
Check "Windows restarts it after a failure" ($fail -match "RESTART") ($fail -replace "\s+", " ").Substring(0, [Math]::Min(120, $fail.Length))
Check "players' port 47801 listens" (WaitFor { Listening 47801 } 20)
Check "voice port 7880 listens (LiveKit)" (WaitFor { Listening 7880 } 20)
Check "owner screen 47802 on this PC only" ((Get-NetTCPConnection -State Listen -LocalPort 47802 -ErrorAction SilentlyContinue).LocalAddress -contains "127.0.0.1")
$data = "C:\ProgramData\ZrzurCafe"
Check "café data in ProgramData" (WaitFor { Test-Path "$data\cafe.db" } 10)
Check "log file written" (Test-Path "$data\box.log") ((Get-Content "$data\box.log" -ErrorAction SilentlyContinue | Select-Object -First 1))
$acl = (icacls $data) -join " "
Check "data folder: Local Service may write, users may not" (($acl -match "LOCAL SERVICE:.*\(M\)|S-1-5-19") -and ($acl -notmatch "BUILTIN\\Users")) ($acl -replace "\s+", " ").Substring(0, [Math]::Min(160, $acl.Length))
$rules = (netsh advfirewall firewall show rule name=all) -join "`n"
Check "firewall rules for box and voice" (($rules -match "Zrzur Café Server") -and ($rules -match "Zrzur Café Server \(voice\)"))
$rule = (netsh advfirewall firewall show rule name="Zrzur Café Server" verbose) -join " "
Check "firewall: café's network only" ($rule -match "LocalSubnet")
Check "start menu: owner panel link" (Test-Path "C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Zrzur Café Server\*.lnk")

# finding the box (what a gaming PC does)
try {
    $u = New-Object Net.Sockets.UdpClient; $u.Client.ReceiveTimeout = 3000
    $ask = [Text.Encoding]::ASCII.GetBytes("ZRZUR-CAFE?1")
    [void]$u.Send($ask, $ask.Length, "127.0.0.1", 47800)
    $ep = New-Object Net.IPEndPoint([Net.IPAddress]::Any, 0)
    $ans = [Text.Encoding]::UTF8.GetString($u.Receive([ref]$ep)); $u.Close()
    Check "the box answers players looking for it (UDP 47800)" ($ans -match '"cafe"') $ans
} catch { Check "the box answers players looking for it (UDP 47800)" $false "$_" }

# the owner screen
$page = Web "http://127.0.0.1:47802/"
$key = if ($page.text -match 'const KEY = "([^"]+)"') { $Matches[1] } else { "" }
Check "owner screen opens on the server PC" ($page.code -eq 200 -and $key.Length -gt 10 -and $page.text -match 'const HERE = "local"')
$H = @{ "x-owner" = $key }
$st = Web "http://127.0.0.1:47802/api/state" -headers $H
$S = $st.text | ConvertFrom-Json
Check "owner state answers" ($st.code -eq 200 -and $S.cafe) "café '$($S.cafe)', voice up: $($S.voice_up), rooms: $($S.rooms.Count)"
Check "voice server up (as the owner sees it)" ([bool]$S.voice_up)
Check "actions need the key" ((Web "http://127.0.0.1:47802/api/state").code -eq 401)

# voice: two bots talk in the first room
if (Test-Path "$T\talkers.exe") {
    $out = & "$T\talkers.exe" "127.0.0.1:47801" 1 16 2 2>&1 | Out-String
    $heard = ([regex]::Matches($out, "hears \(loudest in 5 s\): (Talker \w+ \d+)")).Count
    Check "voice: bots hear each other through the service's LiveKit" ($heard -ge 2) "$heard reports"
    Note (($out -split "`n" | Select-Object -Last 4) -join " | ")
}

# open the screen to the café's network, sign in from "another device"
$ip = (Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notmatch '^(127|169\.254)\.' } | Select-Object -First 1).IPAddress
Note "this PC's address: $ip"
Check "short password refused" ((Web "http://127.0.0.1:47802/api/access" "POST" '{"password":"short"}' $H).code -eq 400)
Check "password set and network door opened" ((Web "http://127.0.0.1:47802/api/access" "POST" '{"password":"sandbox-test-2026","lan":true}' $H).code -eq 204)
Check "owner screen listens on the network now" (WaitFor { (Get-NetTCPConnection -State Listen -LocalPort 47802 -ErrorAction SilentlyContinue).LocalAddress -contains "0.0.0.0" } 10)
$lan = Web "http://${ip}:47802/"
Check "another device first sees the sign-in page, without the key" ($lan.code -eq 200 -and $lan.text -match "/login" -and $lan.text -notmatch [regex]::Escape($key))
Check "wrong password refused" ((Web "http://${ip}:47802/login" "POST" '{"password":"wrong-one-1"}').code -eq 401)
$sess = New-Object Microsoft.PowerShell.Commands.WebRequestSession
$in = Web "http://${ip}:47802/login" "POST" '{"password":"sandbox-test-2026"}' @{} $sess
Check "right password signs in" ($in.code -eq 204)
$lp = Web "http://${ip}:47802/" -session $sess
Check "signed-in device gets the panel" ($lp.text -match [regex]::Escape($key) -and $lp.text -match 'const HERE = "lan"')
Check "close the network door" ((Web "http://127.0.0.1:47802/api/access" "POST" '{"lan":false}' $H).code -eq 204)
Check "owner screen back to this PC only" (WaitFor { -not ((Get-NetTCPConnection -State Listen -LocalPort 47802 -ErrorAction SilentlyContinue).LocalAddress -contains "0.0.0.0") } 10)

# crashes: the box, then the voice server alone
$pid1 = (Get-Process zrzur-cafe-box).Id
Stop-Process -Id $pid1 -Force
Check "box killed: Windows starts the service again" (WaitFor { $p2 = Get-Process zrzur-cafe-box -ErrorAction SilentlyContinue; $p2 -and $p2.Id -ne $pid1 -and (Listening 47801) } 40)
Check "and its voice server too" (WaitFor { Listening 7880 } 20)
$lk = (Get-Process livekit-server).Id
Stop-Process -Id $lk -Force
Check "voice server killed: the box starts it again" (WaitFor { $l2 = Get-Process livekit-server -ErrorAction SilentlyContinue; $l2 -and $l2.Id -ne $lk -and (Listening 7880) } 40)
$page = Web "http://127.0.0.1:47802/"; $key = if ($page.text -match 'const KEY = "([^"]+)"') { $Matches[1] } else { "" }; $H = @{ "x-owner" = $key }
Check "voice up again (owner state)" (WaitFor { ((Web "http://127.0.0.1:47802/api/state" -headers $H).text | ConvertFrom-Json).voice_up } 10)

# ---------- the player ----------
$t0 = Get-Date
$p = Start-Process $player.FullName -ArgumentList "/S", "/BOX=127.0.0.1" -Wait -PassThru
Check "player installer ends without error" ($p.ExitCode -eq 0) "exit $($p.ExitCode), $([int]((Get-Date) - $t0).TotalSeconds) s"
$pd = "C:\Program Files\Zrzur Cafe"
Check "player files in place" ((Test-Path "$pd\zrzur-cafe.exe") -and (Test-Path "$pd\uninstall.exe"))
Check "player.conf points at the box" ((Get-Content "$pd\player.conf" -ErrorAction SilentlyContinue) -contains "box=127.0.0.1")
Check "starts with Windows for every user" ((Get-ItemProperty "HKLM:\Software\Microsoft\Windows\CurrentVersion\Run" -ErrorAction SilentlyContinue).ZrzurCafe -like "*zrzur-cafe.exe*")
Check "desktop and start menu shortcuts" ((Test-Path "C:\Users\Public\Desktop\Zrzur Café.lnk") -and (Test-Path "C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Zrzur Café.lnk"))
Check "player firewall rule" (((netsh advfirewall firewall show rule name="Zrzur Café (player)") -join " ") -match "LocalSubnet")
Check "listed in Apps (uninstall entry)" ([bool](Get-ItemProperty "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ZrzurCafePlayer" -ErrorAction SilentlyContinue))
Start-Process "$pd\zrzur-cafe.exe"
Start-Sleep 8
$pp = Get-Process zrzur-cafe -ErrorAction SilentlyContinue
Check "player opens and stays open" ([bool]$pp) "window: '$($pp.MainWindowTitle)'"
$S = (Web "http://127.0.0.1:47802/api/state" -headers $H).text | ConvertFrom-Json
Check "the box sees this PC (player.conf used)" ($S.pcs.Count -ge 1) "PCs: $(($S.pcs | ForEach-Object { $_.pc }) -join ', ')"
Start-Process "$pd\zrzur-cafe.exe"
Start-Sleep 3
Check "a second start opens no second window" (@(Get-Process zrzur-cafe -ErrorAction SilentlyContinue).Count -eq 1)

# ---------- an update keeps everything ----------
$users = $S.users.Count
$p = Start-Process $server.FullName -ArgumentList "/S" -Wait -PassThru
Check "server update installs over itself" ($p.ExitCode -eq 0 -and (WaitFor { (Get-Service ZrzurCafeBox).Status -eq "Running" -and (Listening 47801) } 30))
$page = Web "http://127.0.0.1:47802/"; $key = if ($page.text -match 'const KEY = "([^"]+)"') { $Matches[1] } else { "" }; $H = @{ "x-owner" = $key }
$S2 = (Web "http://127.0.0.1:47802/api/state" -headers $H).text | ConvertFrom-Json
Check "update keeps the café's accounts" ($S2.users.Count -eq $users -and $users -ge 2) "$users before, $($S2.users.Count) after"

# ---------- uninstall ----------
Stop-Process -Name zrzur-cafe -Force -ErrorAction SilentlyContinue
Start-Process "$pd\uninstall.exe" -ArgumentList "/S" -Wait
Check "player uninstalls cleanly" (WaitFor { -not (Test-Path "$pd\zrzur-cafe.exe") -and -not (Get-ItemProperty "HKLM:\Software\Microsoft\Windows\CurrentVersion\Run" -ErrorAction SilentlyContinue).ZrzurCafe -and -not (Test-Path "C:\Users\Public\Desktop\Zrzur Café.lnk") } 30)
Start-Process "$dir\uninstall.exe" -ArgumentList "/S" -Wait
Check "server uninstalls: service gone" (WaitFor { -not (Get-Service ZrzurCafeBox -ErrorAction SilentlyContinue) } 40)
Check "server uninstalls: programs and ports gone" (WaitFor { -not (Test-Path "$dir\zrzur-cafe-box.exe") -and -not (Listening 47801) -and -not (Get-Process livekit-server -ErrorAction SilentlyContinue) } 30)
Check "server uninstalls: firewall rules gone" (-not (((netsh advfirewall firewall show rule name=all) -join "`n") -match "Zrzur Café"))
Check "the café's data is kept unless asked" (Test-Path "$data\cafe.db")

Add-Content $report "" -Encoding UTF8
Add-Content $report ("DONE: {0} failed" -f $script:fails) -Encoding UTF8
Copy-Item "$data\box.log" "$T\box.log" -ErrorAction SilentlyContinue
if (-not (Test-Path "$T\keep-open")) { shutdown.exe /s /t 5 }
