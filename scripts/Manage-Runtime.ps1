[CmdletBinding(SupportsShouldProcess=$true,ConfirmImpact='High')]
param(
    [ValidateSet('Status','Download','Verify','SelfTest','Install','Repair','Update','Uninstall')]
    [string]$Action='Status',
    [string]$Package,
    [switch]$Account,
    [int[]]$MaintenancePids=@(),
    [string]$Extractor
)
$ErrorActionPreference='Stop'
$version='6.0.2.47'
$base='C:\Program Files\XiaomiConnect\Runtime'
$root=Join-Path $base $version
$url='https://cdn.cnbj1.fds.api.mi-img.com/ota-packages/GBkP_XiaomiPCManager_main_6.0.2.47_7b3e0968.exe'
$cache=Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) "XiaomiConnect\Downloads\XiaomiPCManager-$version.exe"
$signer='北京小米智能科技有限公司'
$spec=[ordered]@{
    XiaomiService='XiaomiService.exe'
    MAFSvr='MiSmartShare\MAFSvr.exe'
    micont_service='MiSmartShare\micont_service.exe'
    DistributedService='MiSmartShare\DistributedService.exe'
    handoff_service='MiSmartShare\handoff\handoff_svc.exe'
    dist_service='MiSmartShare\dist_service.exe'
}
$critical=@('XiaomiPCManager.exe','XiaomiPCManager.dll','XiaomiHost.exe','xpmcli.exe','MiSmartShare\MiSmartShareHost.exe','MiSmartShare\MiDropTransfer.dll')
$tar='C:\Windows\System32\tar.exe'
$marker='.xiaomiconnect-runtime.json'
$excluded=@('PcyybAssistant.exe','pcyyb_sdk_dll.dll','AndrowsInstaller.exe','androws_logo.png')
$nvidiaDllHash='9F14229D3742D5FD5440E931F58C474BD702FDEC99EFBAAC35AD6FE93E28009F'
$virtualDrivers=@(
    @{Name='XiaomiBusEnumerator';Label='虚拟总线';Inf='Drivers\Bus\XiaomiBusEnumerator.inf';Kind='bus'},
    @{Name='VirtualAudio';Label='音频';Inf='Drivers\Audio\VirtualAudio.inf';Kind='package'},
    @{Name='VirtualHID';Label='键鼠';Inf='Drivers\HID\VirtualHID.inf';Kind='package'},
    @{Name='VirtualDisplayDriver';Label='扩展显示';Inf='Drivers\Display\VirtualDisplayDriver.inf';Kind='package'},
    @{Name='VirtualCamera';Label='摄像头';Inf='Drivers\Camera\virtualcamera.inf';Kind='package'}
)

function Assert-XiaomiSignature([string]$Path) {
    $sig=Get-AuthenticodeSignature -LiteralPath $Path
    $issuer=if ($sig.SignerCertificate) { $sig.SignerCertificate.GetNameInfo('SimpleName',$false) }
    $accountFile=(Split-Path -Leaf $Path) -in 'MiService2_Setup.exe','MiService.exe'
    if ($sig.Status -ne 'Valid' -or ($issuer -ne $signer -and !($accountFile -and $issuer -eq 'Xiaomi Communications Co., Ltd.'))) {
        throw "小米签名不匹配 $Path $($sig.Status) $issuer"
    }
}
function Assert-PlainPath([string]$Path) {
    $p=[IO.Path]::GetFullPath($Path)
    while ($p) {
        if ((Test-Path -LiteralPath $p) -and ((Get-Item -Force -LiteralPath $p).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "不允许链接目录 $p" }
        $p=[IO.Path]::GetDirectoryName($p)
    }
}
function Get-MemberPath([string]$Folder,[string]$Member) {
    if (!$Member -or $Member.Contains(':') -or [IO.Path]::IsPathRooted($Member) -or $Member -match '(^|[\\/])\.\.?([\\/]|$)') { throw '归档路径异常' }
    $path=[IO.Path]::GetFullPath((Join-Path $Folder $Member))
    if (!$path.StartsWith($Folder+'\',[StringComparison]::OrdinalIgnoreCase)) { throw '路径超出组件目录' }
    return $path
}
function Assert-InstallerSignature([string]$Path) {
    $sig=Get-AuthenticodeSignature -LiteralPath $Path
    $issuer=if ($sig.SignerCertificate) { $sig.SignerCertificate.GetNameInfo('SimpleName',$false) }
    if ($sig.Status -ne 'Valid' -or $issuer -notin @($signer,'Xiaomi Communications Co., Ltd.')) {
        throw "驱动安装工具签名不匹配 $Path $($sig.Status) $issuer"
    }
}
function Assert-DriverCatalog([string]$Folder) {
    $cats=@(Get-ChildItem -LiteralPath $Folder -Filter '*.cat' -File -ErrorAction Stop)
    if ($cats.Count -ne 1) { throw "驱动目录缺少唯一的签名目录文件 $Folder" }
    $sig=Get-AuthenticodeSignature -LiteralPath $cats[0].FullName
    $issuer=if ($sig.SignerCertificate) { $sig.SignerCertificate.GetNameInfo('SimpleName',$false) }
    if ($sig.Status -ne 'Valid' -or $issuer -ne 'Microsoft Windows Hardware Compatibility Publisher') {
        throw "驱动目录签名无效 $($cats[0].Name) $($sig.Status) $issuer"
    }
}
function Test-DriverPackage([string]$InfName) {
    $repository=Join-Path $env:SystemRoot 'System32\DriverStore\FileRepository'
    $prefix=$InfName.ToLowerInvariant()+'_amd64_'
    foreach ($dir in (Get-ChildItem -LiteralPath $repository -Directory -Filter ($InfName+'_*') -ErrorAction SilentlyContinue)) {
        if ($dir.Name.ToLowerInvariant().StartsWith($prefix) -and (Test-Path -LiteralPath (Join-Path $dir.FullName $InfName) -PathType Leaf)) { return $true }
    }
    return $false
}
function Test-RuntimeDriver($Driver) {
    if ($Driver.Kind -eq 'bus') {
        $service=Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Services\XiaomiBusEnumerator' -ErrorAction SilentlyContinue
        if (!$service -or $service.Start -ge 4) { return $false }
        $present=@(Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | Where-Object {$_.FriendlyName -eq 'Xiaomi Bus Enumerator' -and $_.Status -eq 'OK'})
        return $present.Count -eq 1
    }
    return Test-DriverPackage (Split-Path -Leaf $Driver.Inf)
}
function Install-RuntimeDrivers {
    $installed=@()
    foreach ($driver in $virtualDrivers) {
        if (Test-RuntimeDriver $driver) { continue }
        $inf=Get-MemberPath $root ('MiSmartShare\'+$driver.Inf)
        Assert-PlainPath $inf
        if (!(Test-Path -LiteralPath $inf -PathType Leaf)) { throw "缺少运行时随附的驱动文件 $($driver.Inf)" }
        Assert-DriverCatalog (Split-Path -Parent $inf)
        if ($driver.Kind -eq 'bus') {
            $devcon=Join-Path $root 'MiSmartShare\devcon.exe'
            Assert-PlainPath $devcon
            Assert-InstallerSignature $devcon
            $existing=@(Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object {$_.InstanceId -ieq 'ROOT\XIAOMIBUSENUMERATOR' -or $_.FriendlyName -eq 'Xiaomi Bus Enumerator'})
            $mode=if ($existing.Count) {'update'} else {'install'}
            $null=& $devcon $mode $inf 'Root\XiaomiBusEnumerator' | Out-String
        } else {
            $pnputil=Join-Path $env:SystemRoot 'System32\pnputil.exe'
            if (!(Test-Path -LiteralPath $pnputil -PathType Leaf)) { throw '缺少系统 pnputil.exe，无法安装小米虚拟驱动' }
            $null=& $pnputil /add-driver $inf /install | Out-String
        }
        $ready=$false
        for ($attempt=0; $attempt -lt 10; $attempt++) {
            if (Test-RuntimeDriver $driver) { $ready=$true; break }
            Start-Sleep -Milliseconds 300
        }
        if (!$ready) { throw "虚拟驱动未就绪：$($driver.Label)。请检查管理员权限、系统驱动签名和原厂包完整性后重试。" }
        $installed+=$driver.Label
    }
    if ($installed.Count) { Write-Output ("已补齐小米虚拟驱动：" + ($installed -join '、')) }
}
function Get-NvidiaGuardPatch([byte[]]$Bytes) {
    $hits=@()
    for ($i=0; $i -le $Bytes.Length-21; $i++) {
        if ($Bytes[$i] -ne 0xBA -or $Bytes[$i+1] -ne 0x03 -or $Bytes[$i+2] -ne 0 -or $Bytes[$i+3] -ne 0 -or $Bytes[$i+4] -ne 0) { continue }
        for ($j=$i+5; $j -le [Math]::Min($i+21,$Bytes.Length-6); $j++) {
            if ($Bytes[$j] -eq 0xFF -and ($Bytes[$j+1] -band 0xF8) -eq 0x90 -and $Bytes[$j+2] -eq 0xA0 -and $Bytes[$j+3] -eq 0 -and $Bytes[$j+4] -eq 0 -and $Bytes[$j+5] -eq 0) {
                $hits+=$i
                break
            }
        }
    }
    if ($hits.Count -ne 1) { return $null }
    $m=$hits[0]
    for ($k=$m-1; $k -ge [Math]::Max(2,$m-16); $k--) {
        if ($Bytes[$k] -in 0x74,0x75 -and ($k+2+[int]$Bytes[$k+1]) -eq ($m+19)) {
            return @{Offset=$k;Old=[byte[]]@($Bytes[$k]);New=[byte[]]@(0xEB)}
        }
        if ($Bytes[$k-1] -eq 0x0F -and $Bytes[$k] -in 0x84,0x85) {
            $relative=[BitConverter]::ToInt32($Bytes,$k+1)
            if (($k-1)+6+$relative -eq ($m+19)) {
                $next=[BitConverter]::GetBytes([int]($relative+1))
                $old=[byte[]]$Bytes[($k-1)..($k+4)]
                $new=[byte[]]@(0xE9,$next[0],$next[1],$next[2],$next[3],0x90)
                return @{Offset=($k-1);Old=$old;New=$new}
            }
        }
    }
    return $null
}
function Repair-NvidiaCompat([string]$File) {
    $adapters=@(Get-CimInstance Win32_VideoController -ErrorAction Stop | Where-Object {$_.ConfigManagerErrorCode -eq 0})
    $nvidia=@($adapters | Where-Object {$_.Name -match 'NVIDIA' -or $_.AdapterCompatibility -match 'NVIDIA'})
    $mixed=@($adapters | Where-Object {$_.Name -match 'Intel|AMD|Radeon' -or $_.AdapterCompatibility -match 'Intel|AMD|Advanced Micro Devices'})
    if ($nvidia.Count -eq 0 -or $mixed.Count -ne 0) { return $false }
    Assert-XiaomiSignature $File
    if ((Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash -ne $nvidiaDllHash) {
        throw '当前运行库版本与 NVIDIA 独显兼容补丁不匹配，未部署。请更新 MiConnect 的运行时版本支持。'
    }
    $bytes=[IO.File]::ReadAllBytes($File)
    $patch=Get-NvidiaGuardPatch $bytes
    if (!$patch) { throw '未找到当前运行库的 NVIDIA 显卡守卫，未部署。请更新 MiConnect 的运行时兼容规则。' }
    for ($i=0; $i -lt $patch.New.Count; $i++) { $bytes[$patch.Offset+$i]=$patch.New[$i] }
    [IO.File]::WriteAllBytes($File,$bytes)
    return $true
}

function Get-ExpectedCommand([string]$Name) {
    $cmd='"'+(Join-Path $root $spec[$Name])+'"'
    if ($Name -eq 'XiaomiService') { $cmd+=' --service' }
    return $cmd
}
function Get-Registration([string]$Name) {
    if (!$spec.Contains($Name) -and $Name -ne 'MiService') { throw '未知服务' }
    return Get-CimInstance Win32_Service -Filter "Name='$Name'"
}
function Assert-ExternalAccount($svc) {
    $path=$svc.PathName.Trim().Trim('"')
    if ($path -notmatch '^[A-Za-z]:\\.+\\MiService\.exe$' -or $path.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase)) {throw 'MiService 路径异常，未接管'}
    Assert-PlainPath $path
    Assert-XiaomiSignature $path
}
function Resolve-Account {
    $svc=Get-Registration 'MiService'
    if (!$svc) {return $true}
    if ($svc.StartMode -notin 'Auto','Manual') {throw 'MiService 已禁用，请先修复原账号服务'}
    if ($inventory.Account) {
        if ($svc.PathName.Trim() -ine ('"'+(Join-Path $root 'MiService\MiService.exe')+'"')) {throw 'MiService 已由其他安装占用'}
        return $true
    }
    Assert-ExternalAccount $svc
    return $false
}
function Get-LocalPackage {
    if ($Package) { return (Get-Item -LiteralPath $Package).FullName }
    if (!(Test-Path -LiteralPath $cache -PathType Leaf)) { throw "请先用普通权限运行 -Action Download 或指定 -Package 原厂安装包" }
    return $cache
}
function Assert-DownloadActive([string]$ticket) {
    if ($ticket -and ![IO.File]::Exists($ticket)) {throw [OperationCanceledException]::new('已取消下载')}
}
function Publish-Package([string]$part,[string]$cache,[string]$ticket) {
    Assert-PlainPath $part
    Assert-XiaomiSignature $part
    $null=Read-Container $part 'XiaomiPCManager' $version
    Assert-DownloadActive $ticket
    Assert-PlainPath $cache
    if (Test-Path -LiteralPath $cache) {
        if (!(Test-Path -LiteralPath $cache -PathType Leaf)) {throw "缓存路径被目录占用，请选择本地包：$cache"}
        if ((Get-Item -LiteralPath $part).Length -eq (Get-Item -LiteralPath $cache).Length -and
            (Get-FileHash -LiteralPath $part -Algorithm SHA256).Hash -eq (Get-FileHash -LiteralPath $cache -Algorithm SHA256).Hash) {
            Write-Output "缓存与新下载的原厂包一致，无需替换：$cache"
            return
        }
        $previous=$part+'.old'
        if (Test-Path -LiteralPath $previous) {throw '缓存备份路径已被占用，请重试'}
        Assert-DownloadActive $ticket
        [IO.File]::Replace($part,$cache,$previous)
        Write-Output "旧缓存已保留：$previous"
    } else {
        Assert-DownloadActive $ticket
        [IO.File]::Move($part,$cache)
    }
    Write-Output "已缓存经验证的原厂安装包 $cache"
}
function Copy-Download($inputStream,$output,[long]$total,[string]$ticket) {
    Assert-DownloadActive $ticket
    $buf=New-Object byte[] 1048576
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while (($n=$inputStream.Read($buf,0,$buf.Length)) -gt 0) {
        if ($output.Length+$n -gt 2GB) {throw '安装包超过限制'}
        $output.Write($buf,0,$n)
        if ($ticket -and ($output.Length -eq $n -or $clock.ElapsedMilliseconds -ge 250)) {
            Assert-DownloadActive $ticket
            [Console]::WriteLine("XC_BYTES $($output.Length) $total")
            $clock.Restart()
        }
    }
    if ($total -ge 0 -and $output.Length -ne $total) {throw '下载不完整，请重新下载原厂包。'}
    if ($ticket) {
        Assert-DownloadActive $ticket
        [Console]::WriteLine('XC_VERIFY')
    }
}
function Save-Package {
    $ticket=$env:XC_DOWNLOAD_TICKET
    Assert-DownloadActive $ticket
    $dir=Split-Path -Parent $cache
    Assert-PlainPath $dir
    [void][IO.Directory]::CreateDirectory($dir)
    $part=Join-Path $dir ([guid]::NewGuid().ToString('N')+'.exe')
    $request=[Net.HttpWebRequest]::Create($url)
    $request.AllowAutoRedirect=$false
    $request.Timeout=30000
    $request.ReadWriteTimeout=30000
    Assert-DownloadActive $ticket
    $response=$request.GetResponse()
    try {
        if ([int]$response.StatusCode -ne 200 -or $response.ContentLength -gt 2GB) {throw '下载响应异常'}
        $inputStream=$response.GetResponseStream()
        $output=[IO.File]::Open($part,'CreateNew','Write','None')
        try {
            Copy-Download $inputStream $output $response.ContentLength $ticket
        } finally { $output.Dispose(); $inputStream.Dispose() }
        Publish-Package $part $cache $ticket
    } finally {
        $response.Dispose()
        if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part }
    }
}

# Read a signed TS container without executing its installer or bundled scripts.
function Read-Container([string]$Path,[string]$Product,[string]$Version) {
    $stream=[IO.File]::Open($Path,'Open','Read','Read')
    $reader=[IO.BinaryReader]::new($stream)
    try {
        if ($stream.Length -gt 2GB -or $reader.ReadUInt16() -ne 0x5a4d) {throw '不是受支持的安装包'}
        $stream.Position=60
        $pe=[long]$reader.ReadUInt32()
        $stream.Position=$pe
        if ($reader.ReadUInt32() -ne 17744) {throw 'PE 头错误'}
        $stream.Position=$pe+6
        $sections=$reader.ReadUInt16()
        $stream.Position=$pe+20
        $size=$reader.ReadUInt16()
        $stream.Position=$pe+24
        $dir=switch ($reader.ReadUInt16()) { 523 {112} 267 {96} default {throw '未知 PE 类型'} }
        if ($sections -gt 96 -or $size -lt ($dir+40)) {throw 'PE 节表异常'}
        $stream.Position=$pe+24+$dir+32
        $certificate=[long]$reader.ReadUInt32()
        $end=0L
        for ($i=0;$i -lt $sections;$i++) {
            $stream.Position=$pe+24+$size+40*$i+16
            $length=[long]$reader.ReadUInt32()
            $pos=[long]$reader.ReadUInt32()
            $end=[Math]::Max($end,($pos+$length))
        }
        if (!$end -or $end -ge $certificate -or $certificate -ge $stream.Length) {throw '签名区边界异常'}
        $stream.Position=$end
        if ($reader.ReadUInt32() -ne 0x5354) {throw '缺少 TS 清单'}
        $count=$reader.ReadUInt32()
        if ($count -lt 2 -or $count -gt 256) {throw '归档数量异常'}
        $parts=@{}
        for ($i=0;$i -lt $count;$i++) {
            $kind=$reader.ReadUInt32()
            $name=[Text.Encoding]::UTF8.GetString($reader.ReadBytes(16)).TrimEnd([char]0)
            $length=[long]$reader.ReadUInt32()
            $pos=$stream.Position
            if ($pos+$length -gt $certificate) {throw '归档超出签名范围'}
            if (!$i) {
                if ($kind -ne 1 -or $name -or $length -gt 16MB) {throw '安装清单格式错误'}
                $manifest=[Text.Encoding]::UTF8.GetString($reader.ReadBytes([int]$length)) | ConvertFrom-Json
                if ($manifest.productName -ne $Product -or $manifest.productVersion -ne $Version -or $manifest.mainAppName -ne "$Product.exe") {throw "只支持 $Product $Version"}
            } else {
                if ($kind -ne 2 -or !$name -or $parts.ContainsKey($name) -or $length -lt 32 -or [BitConverter]::ToString($reader.ReadBytes(6)) -ne '37-7A-BC-AF-27-1C') {throw '归档记录错误'}
                $parts[$name]=@{Offset=$pos;Length=$length}
                $stream.Position=$pos+$length
            }
        }
        if ([Math]::Ceiling($stream.Position/8)*8 -ne $certificate) {throw '归档尾部异常'}
        return @{Parts=$parts;Manifest=$manifest;Path=$Path}
    } finally { $reader.Dispose() }
}
function Expand-Part($Container,[string]$Name,[string]$Folder,[string]$Only='') {
    $part=$Container.Parts[$Name]
    $group=@($Container.Manifest.packages | Where-Object name -eq $Name)
    if (!$part -or $group.Count -ne 1) { throw "缺少归档 $Name" }
    foreach ($member in $group[0].files) { $null=Get-MemberPath $Folder $member }
    [void][IO.Directory]::CreateDirectory($Folder)
    $packed=Join-Path $stage ($Name+'.7z')
    $stream=[IO.File]::OpenRead($Container.Path)
    try {
        $stream.Position=$part.Offset
        $remaining=$part.Length
        $out=[IO.File]::Open($packed,'CreateNew','Write','None')
        try {
            $buf=New-Object byte[] 1048576
            while ($remaining -gt 0) {
                $n=$stream.Read($buf,0,[int][Math]::Min([long]$buf.Length,[long]$remaining))
                if (!$n) {throw '归档被截断'}
                $out.Write($buf,0,$n)
                $remaining-=$n
            }
        } finally { $out.Dispose() }
    } finally { $stream.Dispose() }
    if ($Extractor) {
        $log = & $Extractor --runtime-unpack $packed $Folder | Out-String
        if ($LASTEXITCODE -ne 0) {throw "原生解压失败 $Name $log"}
    } elseif ($Only) { & $tar -xf $packed -C $Folder $Only }
    else {
        $skip=foreach($file in $excluded){"--exclude=$file";"--exclude=*/$file"}
        & $tar -xf $packed -C $Folder @skip
    }
    if ($LASTEXITCODE -ne 0) {throw "解压失败 $Name"}
    Remove-Item -LiteralPath $packed
    foreach ($member in $group[0].files) {
        if ($Only -and $Only -ne $member) { continue }
        $path=Get-MemberPath $Folder $member
        if ([IO.Path]::GetFileName($path) -in $excluded) { continue }
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) {throw "缺少文件 $member"}
    }
}

function Assert-Core([string]$Folder) {
    foreach ($member in ($critical + @($spec.Values))) {
        $file=Get-MemberPath $Folder $member
        Assert-PlainPath $file
        Assert-XiaomiSignature $file
        if ($member -in 'XiaomiHost.exe','XiaomiPCManager.exe','MiSmartShare\MiSmartShareHost.exe','xpmcli.exe','MiService\MiService.exe') {
            $v=[Diagnostics.FileVersionInfo]::GetVersionInfo($file)
            $actual="$($v.FileMajorPart).$($v.FileMinorPart).$($v.FileBuildPart).$($v.FilePrivatePart)"
            $wanted=if ($member -eq 'MiService\MiService.exe') {'4.1.1.870'} else {$version}
            if ($actual -ne $wanted) {throw "组件版本不符 $member $actual"}
        }
    }
}
function Get-RuntimeFiles([string]$Folder) {
    foreach ($entry in (Get-ChildItem -Force -LiteralPath $Folder)) {
        if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw "拒绝链接 $($entry.Name)"}
        if ($entry.PSIsContainer) { Get-RuntimeFiles $entry.FullName }
        else { $entry }
    }
}
function Write-Inventory([string]$Folder) {
    $items=foreach ($file in (Get-RuntimeFiles $Folder)) {
        if ($file.Name -in $excluded) {throw "拒绝部署应用宝组件 $($file.Name)"}
        [pscustomobject]@{Name=$file.FullName.Substring($Folder.Length+1);Hash=(Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash}
    }
    $data=[ordered]@{Owner='XiaomiConnect';Version=$version;Account=[bool]$Account;Files=@($items)}
    $data | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $Folder $marker) -Encoding UTF8
}
function Show-Inventory($Inventory) {
    $mismatch=0
    foreach ($item in $Inventory.Files) {
        $path=Get-MemberPath $root $item.Name
        Assert-PlainPath $path
        if (!(Test-Path -LiteralPath $path -PathType Leaf) -or (Get-FileHash -LiteralPath $path).Hash -ne $item.Hash) {
            $mismatch++
            Write-Warning "文件缺失或变化 $($item.Name)"
        }
    }
    Write-Output "清单文件 $($Inventory.Files.Count)，异常 $mismatch"
}
function Get-BlockingClients {
    Get-Process -Name 'XiaomiHost','MiSmartShareHost','HyperFluent.Desktop','XiaomiPCManager','MiConnect','miconnect-probe','xiaomi-connect','xiaomi-probe' -ErrorAction SilentlyContinue |
        Where-Object { $_.ProcessName -notin 'MiConnect','xiaomi-connect' -or $_.Id -notin $MaintenancePids }
}
function Get-OwnedRuntimeClients {
    $owned=@()
    $foreign=@()
    foreach ($proc in @(Get-BlockingClients)) {
        $path=$null
        try { $path=$proc.Path } catch {}
        if (!$path -or !$path.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase)) {
            $foreign+=$proc
            continue
        }
        $relative=$path.Substring($root.Length+1)
        $record=@($inventory.Files | Where-Object Name -eq $relative)
        $hash=$null
        if ($record.Count -eq 1 -and (Test-Path -LiteralPath $path -PathType Leaf)) {
            $hash=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
        }
        if ($record.Count -ne 1 -or $hash -ne $record[0].Hash) {
            throw "进程 $($proc.ProcessName) 与运行时清单不符，未结束进程"
        }
        Assert-XiaomiSignature $path
        $owned+=$proc
    }
    return @{Owned=$owned;Foreign=$foreign}
}
function Stop-OwnedRuntime {
    $checked=Get-OwnedRuntimeClients
    if ($checked.Foreign.Count) {
        throw "请先退出其他小米客户端：$(($checked.Foreign.ProcessName | Sort-Object -Unique) -join '、')"
    }
    # Check every registration before stopping any service. Never force dependents.
    Assert-ServiceState -AllowRunning
    foreach ($name in 'handoff_service','DistributedService','micont_service','MAFSvr','XiaomiService','dist_service','MiService') {
        if (!$spec.Contains($name)) {continue}
        $svc=Get-Registration $name
        if (!$svc -or $svc.State -eq 'Stopped') {continue}
        if ($svc.PathName.Trim() -ine (Get-ExpectedCommand $name) -or $svc.StartMode -ne 'Manual') {throw "服务身份改变 $name"}
        Stop-Service -Name $name -ErrorAction Stop
    }
    Assert-ServiceState
    $checked=Get-OwnedRuntimeClients
    if ($checked.Foreign.Count) {
        throw "请先退出其他小米客户端：$(($checked.Foreign.ProcessName | Sort-Object -Unique) -join '、')"
    }
    foreach ($proc in $checked.Owned) {
        $path=$proc.Path
        # Pin the process handle across the grace period and identity check.
        $null=$proc.Handle
        if ($proc.WaitForExit(3000)) {continue}
        $current=Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
        if (!$current -or $current.Id -ne $proc.Id -or $current.StartTime -ne $proc.StartTime -or $current.Path -ine $path) {
            throw '进程状态已变化，请重试'
        }
        $proc.Kill()
        if (!$proc.WaitForExit(5000)) {throw "自管进程仍在运行：$($proc.ProcessName)。请重启电脑后重试。"}
    }
}
function Assert-Available {
    if ($inventory) { Stop-OwnedRuntime }
    $clients=@(Get-BlockingClients)
    if ($clients) {throw "请先退出其他小米客户端：$(($clients.ProcessName | Sort-Object -Unique) -join '、')"}
    Assert-ServiceState
}
function Assert-ServiceState([switch]$AllowRunning) {
    foreach ($name in $spec.Keys) {
        $svc=Get-Registration $name
        if (!$svc) {continue}
        if (!$inventory -or $svc.PathName.Trim() -ine (Get-ExpectedCommand $name)) {throw "服务 $name 已由其他安装占用，未接管"}
        if (($svc.State -ne 'Stopped' -and !($AllowRunning -and $svc.State -eq 'Running')) -or $svc.StartMode -ne 'Manual') {throw "服务 $name 尚未停止或配置已改变，未修改"}
        $service=Get-Service -Name $name
        try {
            if ($service.DependentServices.Count) {throw "$name 存在依赖服务，未修改"}
        } finally { $service.Dispose() }
    }
}
function Remove-OwnedService([string]$Name) {
    $svc=Get-Registration $Name
    if (!$svc) {return}
    if ($svc.State -ne 'Stopped' -or $svc.PathName.Trim() -ine (Get-ExpectedCommand $Name) -or $svc.StartMode -ne 'Manual') {throw "服务身份改变 $Name"}
    $r=Invoke-CimMethod -InputObject $svc -MethodName Delete
    if ($r.ReturnValue -ne 0) {throw "服务注销失败 $Name"}
}
function Add-OwnedService([string]$Name) {
    $null=New-Service -Name $Name -BinaryPathName (Get-ExpectedCommand $Name) -StartupType Manual -DisplayName "MiConnect - $Name"
}
function Clear-OwnedFiles([string]$Folder,$Inventory) {
    # Remove only unmodified files from the recorded version, preserving unknown user data.
    $pending=$Inventory.Files
    for ($attempt=0;$attempt -le 5;$attempt++) {
        if ($attempt) {Start-Sleep -Seconds $attempt}
        $blocked=@()
        foreach ($item in $pending) {
            $file=Get-MemberPath $Folder $item.Name
            Assert-PlainPath $file
            try {
                if ((Test-Path -LiteralPath $file -PathType Leaf) -and (Get-FileHash -LiteralPath $file -ErrorAction Stop).Hash -eq $item.Hash) {
                    Remove-Item -LiteralPath $file -ErrorAction Stop
                }
            } catch {
                $blocked+=$item
            }
        }
        if (!$blocked.Count) {break}
        $pending=$blocked
    }
    if ($blocked.Count) {
        throw "服务已注销，仍有 $($blocked.Count) 个文件无法清理。保留目录及清单：$Folder。文件：$(($blocked.Name | Select-Object -First 8) -join '、')"
    }
    Remove-Item -LiteralPath (Join-Path $Folder $marker)
    $dirs=Get-ChildItem -LiteralPath $Folder -Directory -Recurse -Force | Sort-Object { $_.FullName.Length } -Descending
    foreach ($d in $dirs) {
        if (!(Get-ChildItem -LiteralPath $d.FullName -Force)) { [IO.Directory]::Delete($d.FullName) }
    }
    if (!(Get-ChildItem -LiteralPath $Folder -Force)) { [IO.Directory]::Delete($Folder) }
    else { Write-Warning "已保留未知或已修改的文件 $Folder" }
}

$mafKey='HKLM:\SOFTWARE\Classes\AppID\{846d36ff-1cb4-4d2c-8d90-b292f8b5a1d0}'
function Ensure-MafRegistration {
    # ATL reads LocalService before connecting to the service dispatcher.
    if (Test-Path -LiteralPath $mafKey) {
        $key=Get-Item -LiteralPath $mafKey
        if ($key.GetValue('LocalService') -ne 'MAFSvr') {throw 'MAFSvr AppID 已被占用，未覆盖'}
        return
    }
    $key=New-Item -Path $mafKey -ErrorAction Stop
    try {
        $null=New-ItemProperty -LiteralPath $mafKey -Name XiaomiConnectOwner -PropertyType String -Value $root
        $null=New-ItemProperty -LiteralPath $mafKey -Name LocalService -PropertyType String -Value MAFSvr
    } catch {
        if (!$key.SubKeyCount -and (!$key.ValueCount -or ($key.ValueCount -eq 1 -and $key.GetValue('XiaomiConnectOwner') -eq $root))) {
            Remove-Item -LiteralPath $mafKey -Confirm:$false
        }
        throw
    } finally { $key.Dispose() }
}
function Remove-MafRegistration {
    if (!(Test-Path -LiteralPath $mafKey)) {return}
    $key=Get-Item -LiteralPath $mafKey
    if ($key.GetValue('XiaomiConnectOwner') -eq $root -and $key.GetValue('LocalService') -eq 'MAFSvr' -and
        $key.ValueCount -eq 2 -and !$key.SubKeyCount) {
        Remove-Item -LiteralPath $mafKey -Confirm:$false
    }
}
function Report-Stage([string]$Name) {
    if (!$MaintenancePids) {return}
    # Display only: a missing maintenance window must not interrupt a transaction.
    try {
        $event=[Threading.EventWaitHandle]::OpenExisting("Local\MiConnect-Deploy-$($MaintenancePids[0])-$Name",[Security.AccessControl.EventWaitHandleRights]::Modify)
        try { [void]$event.Set() } finally { $event.Dispose() }
    } catch {}
}
function Install-Payload {
        Report-Stage Deploy
        $created=@()
        $swapped=$false
        if ($inventory) { [IO.Directory]::Move($root,$backup) }
        try {
            [IO.Directory]::Move($payload,$root)
            $swapped=$true
            foreach ($name in $spec.Keys) {
                if (!(Get-Registration $name)) { Add-OwnedService $name; $created+=$name }
                $svc=Get-Registration $name
                if (!$svc -or $svc.PathName.Trim() -ine (Get-ExpectedCommand $name) -or $svc.StartMode -ne 'Manual') {throw "服务注册未确认 $name"}
            }
            Install-RuntimeDrivers
            Ensure-MafRegistration
        } catch {
            foreach ($name in $created) { Remove-OwnedService $name }
            if ($swapped) { [IO.Directory]::Move($root,$payload) }
            if ($inventory) { [IO.Directory]::Move($backup,$root) }
            throw
        }
}
function Uninstall-Payload {
        Report-Stage Remove
        $removed=@()
        try {
            foreach ($name in $spec.Keys) {
                if (Get-Registration $name) { Remove-OwnedService $name; $removed+=$name }
            }
            [IO.Directory]::Move($root,$backup)
            try { Remove-MafRegistration } catch {
                [IO.Directory]::Move($backup,$root)
                throw
            }
        } catch {
            foreach ($name in $removed) { if (!(Get-Registration $name)) {Add-OwnedService $name} }
            throw
        }
        Report-Stage Cleanup
        Clear-OwnedFiles $backup $inventory
}
function New-Payload([string]$source,[string]$stage,[string]$payload) {
        Report-Stage Extract
        $local=Join-Path $stage 'package.exe'
        [IO.File]::Copy($source,$local,$false)
        Assert-XiaomiSignature $local
        $container=Read-Container $local 'XiaomiPCManager' $version
        Expand-Part $container 'main' $payload
        Expand-Part $container 'shellExt' (Join-Path $payload 'MiSmartShare')
        if ($Account) {
            Expand-Part $container 'dependences' $stage 'MiService2_Setup.exe'
            $setup=Join-Path $stage 'MiService2_Setup.exe'
            Write-Output "Checking account package"
            Assert-XiaomiSignature $setup
            $service=Read-Container $setup 'MiService' '4.1.1.870'
            Expand-Part $service 'main' (Join-Path $payload 'MiService')
            Expand-Part $service 'vc2015' (Join-Path $payload 'MiService')
        }
        Write-Output "Checking runtime signatures"
        Report-Stage Signatures
        Assert-Core $payload
        if ($Action -in 'Install','Repair','Update') {
            if (Repair-NvidiaCompat (Get-MemberPath $payload 'MiSmartShare\MiSmartShareDLL.dll')) {
                Write-Output '已应用 NVIDIA 独显兼容修正'
            }
        }
        Write-Inventory $payload
}
function Test-PayloadTransaction {
    $ConfirmPreference='None'
    $token=[guid]::NewGuid().ToString('N')
    $temp=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
    $base=Join-Path $temp ('XiaomiConnect-mock-'+$token)
    Assert-PlainPath $base
    $root=Join-Path $base 'runtime'
    $payload=Join-Path $base 'stage'
    $backup=Join-Path $base 'backup'
    $inventory=$null
    $services=@{}
    $failAt='micont_service'
    $failDrivers=$false
    function Get-Registration([string]$Name) { return $services[$Name] }
    function Get-Process { if (!$mockState.Killed) { return $mockClient } }
    function Assert-XiaomiSignature([string]$Path) { if ($Path -ne (Join-Path $root 'XiaomiHost.exe')) {throw 'wrong host'} }
    function Stop-Service([string]$Name) { $services[$Name].State='Stopped' }
    $mockClient=$null
    $mockState=@{Maf=$false;Drivers=$false}
    function Install-RuntimeDrivers { if ($failDrivers) { throw 'mock driver failure' }; $mockState.Drivers=$true }
    function Ensure-MafRegistration { $mockState.Maf=$true }
    function Remove-MafRegistration { $mockState.Maf=$false }
    function Get-Service([string]$Name) {
        $mock=[pscustomobject]@{DependentServices=@()}
        $mock | Add-Member -MemberType ScriptMethod -Name Dispose -Value {}
        return $mock
    }
    function Add-OwnedService([string]$Name) {
        if ($Name -eq $failAt) {throw 'mock failure'}
        $services[$Name]=@{PathName=(Get-ExpectedCommand $Name);StartMode='Manual';State='Stopped'}
    }
    function Remove-OwnedService([string]$Name) { $services.Remove($Name) }
    function New-MockFiles([string]$v) {
        [void][IO.Directory]::CreateDirectory($payload)
        [IO.File]::WriteAllText((Join-Path $payload 'host.bin'),$v)
        [IO.File]::WriteAllText((Join-Path $payload 'XiaomiHost.exe'),$v)
        Write-Inventory $payload
    }
    function Assert-Mock([bool]$ok,[string]$message) {if (!$ok){throw $message}}
    try {
        & {
            [void][IO.Directory]::CreateDirectory($base)
            $cache=Join-Path $base 'cached.exe'
            $part=Join-Path $base 'download.exe'
            $stream=[IO.MemoryStream]::new([byte[]](1,2,3))
            $dest=[IO.MemoryStream]::new()
            try {
                try {Copy-Download $stream $dest 3 $part;throw 'cancel ignored'} catch {if ($_.Exception.Message -ne '已取消下载') {throw}}
                Assert-Mock ($stream.Position -eq 0 -and $dest.Length -eq 0) 'cancelled transfer read data'
                try {Copy-Download $stream $dest 4 '';throw 'truncation ignored'} catch {if ($_.Exception.Message -notlike '下载不完整*') {throw}}
                $stream.Position=0
                $dest.SetLength(0)
                Copy-Download $stream $dest -1 ''
                Assert-Mock ($dest.Length -eq 3) 'unknown-length download failed'
            } finally { $stream.Dispose(); $dest.Dispose() }
            function Assert-XiaomiSignature($path) {if ([IO.File]::ReadAllText($path) -eq 'broken') {throw 'bad signature'}}
            function Read-Container($path) {if ([IO.File]::ReadAllText($path) -ne 'verified') {throw 'wrong version'}}
            [IO.File]::WriteAllText($cache,'broken')
            foreach ($invalid in 'broken','outdated') {
                [IO.File]::WriteAllText($part,$invalid)
                try {Publish-Package $part $cache;throw 'invalid download accepted'} catch {if ($_.Exception.Message -notin 'bad signature','wrong version') {throw}}
                Assert-Mock ([IO.File]::ReadAllText($cache) -eq 'broken') 'failed download changed cache'
            }
            [IO.File]::WriteAllText($part,'verified')
            try {Publish-Package $part $cache ($part+'.cancelled');throw 'late cancellation ignored'} catch [OperationCanceledException] {}
            Assert-Mock ([IO.File]::ReadAllText($cache) -eq 'broken' -and [IO.File]::Exists($part)) 'cancelled download changed cache'
            $null=Publish-Package $part $cache
            Assert-Mock ([IO.File]::ReadAllText($cache) -eq 'verified' -and [IO.File]::ReadAllText($part+'.old') -eq 'broken') 'cache recovery failed'
            [IO.File]::WriteAllText($part,'verified')
            $null=Publish-Package $part $cache
            Assert-Mock ([IO.File]::Exists($part) -and [IO.File]::ReadAllText($part+'.old') -eq 'broken') 'identical download replaced cache'
        }
        $short=[byte[]]::new(96)
        $pattern=[byte[]]@(0x48,0x8B,0xCB,0x48,0x85,0xDB,0x75,0xEB,0xBA,0x18,0,0,0,0x48,0x8B,0xCF,0xE8,0x52,0xCF,0x13,0,0x45,0x84,0xFF,0x74,0x19,0x48,0x8B,0x06,0x4D,0x8B,0xC6,0xBA,0x03,0,0,0,0x48,0x8B,0xCE,0xFF,0x90,0xA0,0,0,0,0xE9,0x16,0x01,0,0)
        [Array]::Copy($pattern,0,$short,16,$pattern.Length)
        $guard=Get-NvidiaGuardPatch $short
        Assert-Mock ($guard -and $guard.Offset -eq 40 -and $guard.Old.Count -eq 1 -and $guard.Old[0] -eq 0x74 -and $guard.New.Count -eq 1 -and $guard.New[0] -eq 0xEB) 'short NVIDIA guard patch not found'
        $near=[byte[]]::new(96)
        $near[15]=0x0F; $near[16]=0x84; $near[17]=0x15
        $near[23]=0xBA; $near[24]=0x03
        $near[28]=0x48; $near[29]=0x8B; $near[30]=0xCE
        $near[31]=0xFF; $near[32]=0x90; $near[33]=0xA0
        $near[37]=0xE9
        $guard=Get-NvidiaGuardPatch $near
        Assert-Mock ($guard -and $guard.Offset -eq 15 -and $guard.Old.Count -eq 6 -and $guard.New.Count -eq 6 -and $guard.New[0] -eq 0xE9 -and $guard.New[1] -eq 0x16 -and $guard.New[5] -eq 0x90) 'near NVIDIA guard patch not found'
        Assert-Mock (!$short -or (Get-NvidiaGuardPatch ([byte[]]::new(80))) -eq $null) 'unexpected NVIDIA guard match'
        Assert-Mock (Resolve-Account) 'missing account not selected'
        $services.MiService=@{PathName='"C:\external\MiService.exe"';StartMode='Disabled'}
        try {Resolve-Account;throw 'disabled account accepted'} catch {if ($_.Exception.Message -notlike '*MiService*'){throw}}
        $services.MiService.StartMode='Auto'
        function Assert-ExternalAccount($svc) {if ($svc.PathName -ne '"C:\external\MiService.exe"') {throw 'unexpected account'}}
        Assert-Mock (!(Resolve-Account)) 'external account overwritten'
        $services.Remove('MiService')
        New-MockFiles 'v1'
        try {Install-Payload;throw 'missing injection'}catch{if ($_.Exception.Message -ne 'mock failure'){throw}}
        Assert-Mock ($services.Count -eq 0 -and !(Test-Path -LiteralPath $root)) 'partial install not rolled back'
        $failAt=''
        Install-Payload
        Assert-Mock ($services.Count -eq 6) 'registration count'
        Assert-Mock $mockState.Maf 'MAFSvr AppID missing'
        $inventory=Get-Content -LiteralPath (Join-Path $root $marker) -Raw -Encoding UTF8 | ConvertFrom-Json
        $mockClient=[pscustomobject]@{ProcessName='XiaomiHost';Path=(Join-Path $root 'XiaomiHost.exe');Id=42;StartTime=[datetime]::Now;Handle=1}
        $mockClient | Add-Member -MemberType ScriptMethod -Name WaitForExit -Value {return [bool]$mockState.Killed}
        $mockClient | Add-Member -MemberType ScriptMethod -Name Kill -Value {$mockState.Killed=$true}
        $mockState.Killed=$false
        Assert-Available
        Assert-Mock $mockState.Killed 'owned host not terminated'
        $Action='Uninstall'
        $owned=$mockClient
        $mockClient=@($owned,[pscustomobject]@{ProcessName='XiaomiPCManager'})
        $mockState.Killed=$false
        try {Assert-Available;throw 'other client allowed'} catch {if ($_.Exception.Message -notlike '*退出其他小米客户端*'){throw}}
        Assert-Mock (!$mockState.Killed) 'foreign blocker allowed owned process termination'
        $mockClient=$owned
        [IO.File]::WriteAllText($owned.Path,'modified')
        try {Assert-Available;throw 'modified host allowed'} catch {if ($_.Exception.Message -notlike '*清单*'){throw}}
        Assert-Mock (!$mockState.Killed) 'unsafe host termination'
        [IO.File]::WriteAllText($owned.Path,'v1')
        $services.XiaomiService.State='Running'
        $mockState.Killed=$false
        Assert-Available
        Assert-Mock ($mockState.Killed -and $services.XiaomiService.State -eq 'Stopped') 'orphan not released'
        $Action='SelfTest'
        $mockClient=$null
        Assert-Available
        $services.MAFSvr.PathName='foreign'
        try {Assert-Available;throw 'foreign service allowed'} catch {if ($_.Exception.Message -notlike '*其他安装*'){throw}}
        $services.Remove('MAFSvr')
        New-MockFiles 'v2'
        $failAt='MAFSvr'
        try {Install-Payload;throw 'missing repair injection'}catch{if ($_.Exception.Message -ne 'mock failure'){throw}}
        Assert-Mock ((Get-Content -LiteralPath (Join-Path $root 'host.bin') -Raw) -eq 'v1') 'original directory not restored'
        $failAt=''
        $mockState.Drivers=$false
        $failDrivers=$true
        try {Install-Payload;throw 'missing driver failure'}catch{if ($_.Exception.Message -ne 'mock driver failure'){throw}}
        Assert-Mock ((-not $mockState.Drivers) -and (Get-Content -LiteralPath (Join-Path $root 'host.bin') -Raw) -eq 'v1' -and $services.Count -eq 5) 'driver failure did not restore runtime'
        $failDrivers=$false
        Install-Payload
        Assert-Mock ($mockState.Drivers -and $services.Count -eq 6 -and (Get-Content -LiteralPath (Join-Path $root 'host.bin') -Raw) -eq 'v2') 'repair or driver deployment failed'
        $backup=Join-Path $base 'removed'
        $inventory=Get-Content -LiteralPath (Join-Path $root $marker) -Raw -Encoding UTF8 | ConvertFrom-Json
        [IO.File]::WriteAllText((Join-Path $root 'user.bin'),'preserve')
        Uninstall-Payload
        Assert-Mock (!$mockState.Maf) 'MAFSvr AppID left behind'
        Assert-Mock ($services.Count -eq 0 -and !(Test-Path -LiteralPath (Join-Path $backup 'host.bin')) -and (Test-Path -LiteralPath (Join-Path $backup 'user.bin'))) 'uninstall ownership'
        $inventory=$null
        $services.MiService=@{PathName='"C:\external\MiService.exe"';StartMode='Auto'}
        $Account=Resolve-Account
        New-MockFiles 'external-account'
        Install-Payload
        $inventory=Get-Content -LiteralPath (Join-Path $root $marker) -Raw -Encoding UTF8 | ConvertFrom-Json
        $backup=Join-Path $base 'removed-external'
        Uninstall-Payload
        Assert-Mock (!$inventory.Account -and $services.Count -eq 1 -and $services.MiService.StartMode -eq 'Auto') 'external account removed'
        $services.Remove('MiService')
        $inventory=$null
        New-MockFiles 'legacy-six-services'
        Install-Payload
        $inventory=Get-Content -LiteralPath (Join-Path $root $marker) -Raw -Encoding UTF8 | ConvertFrom-Json
        Assert-Mock (!$inventory.Account -and $services.Count -eq 6) 'legacy service count'
        $backup=Join-Path $base 'legacy-backup'
        $Account=Resolve-Account
        $spec['MiService']='MiService\MiService.exe'
        New-MockFiles 'with-account'
        Install-Payload
        $inventory=Get-Content -LiteralPath (Join-Path $root $marker) -Raw -Encoding UTF8 | ConvertFrom-Json
        Assert-Mock ($inventory.Account -and $services.Count -eq 7 -and (Resolve-Account)) 'managed account not recorded'
        $originalAccount=$services.MiService
        $services.MiService=@{PathName='"C:\external\MiService.exe"';StartMode='Auto'}
        try {Resolve-Account;throw 'foreign account accepted'} catch {if ($_.Exception.Message -notlike '*其他安装*'){throw}}
        $services.MiService=$originalAccount
        $backup=Join-Path $base 'removed-account'
        Uninstall-Payload
        Assert-Mock ($services.Count -eq 0) 'owned account registration left behind'
        Write-Output 'Runtime transaction tests passed: registration, drivers, collision, rollback, repair, uninstall, user file preservation.'
    } finally {
        if ((Split-Path -Parent $base) -eq $temp -and (Split-Path -Leaf $base) -eq ('XiaomiConnect-mock-'+$token) -and (Test-Path -LiteralPath $base)) {
            Assert-PlainPath $base
            $null=Get-RuntimeFiles $base
            Remove-Item -LiteralPath $base -Recurse -Force
        }
    }
}
if ($Action -eq 'SelfTest') {Test-PayloadTransaction;return}
if (![Environment]::Is64BitProcess) {throw '请用 64 位 PowerShell'}
if ($Action -eq 'Download') {
    if ($PSCmdlet.ShouldProcess($cache,'下载并核验小米电脑管家原厂包')) { $ConfirmPreference='None'; Save-Package }
    return
}
if ($Action -eq 'Verify') {
    $ConfirmPreference='None'
    if ($Account) { $spec['MiService']='MiService\MiService.exe' }
    $source=Get-LocalPackage
    if ([IO.Path]::GetExtension($source) -ine '.exe' -or (Get-Item -LiteralPath $source).Length -gt 2GB) {throw '需要原厂 EXE 文件'}
    $token=[guid]::NewGuid().ToString('N')
    $temp=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
    $stage=Join-Path $temp ('XiaomiConnect-verify-'+$token)
    $payload=Join-Path $stage 'files'
    Assert-PlainPath $stage
    [void][IO.Directory]::CreateDirectory($payload)
    try {
        New-Payload $source $stage $payload
        $manifest=Get-Content -LiteralPath (Join-Path $payload $marker) -Raw -Encoding UTF8 | ConvertFrom-Json
        Write-Output "Verified $version files=$($manifest.Files.Count) account=$Account"
    } finally {
        if ((Split-Path -Parent $stage) -eq $temp -and (Split-Path -Leaf $stage) -eq ('XiaomiConnect-verify-'+$token)) {
            Assert-PlainPath $stage
            $null=Get-RuntimeFiles $stage
            Remove-Item -LiteralPath $stage -Recurse -Force
        }
    }
    return
}
Assert-PlainPath $root
$inventory=$null
$manifestFile=Join-Path $root $marker
Assert-PlainPath $manifestFile
if (Test-Path -LiteralPath $manifestFile -PathType Leaf) {
    $inventory=Get-Content -LiteralPath $manifestFile -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($inventory.Owner -ne 'XiaomiConnect' -or $inventory.Version -ne $version -or !$inventory.Files.Count) {throw '不受支持的安装记录'}
}
$deploying=$Action -in 'Install','Repair','Update'
if ($deploying) {
    $needed=Resolve-Account
    if ($Extractor -and [bool]$Account -ne $needed) {throw '账号服务状态已变化，请重新确认'}
    $Account=$needed
} else { $Account=[bool]$inventory.Account }
if ($Account) { $spec['MiService']='MiService\MiService.exe' }
if ($Action -eq 'Status') {
    foreach ($name in $spec.Keys) {
        $svc=Get-Registration $name
        if (!$svc) { Write-Output "$name 未注册";continue }
        $owner=if ($inventory -and $svc.PathName.Trim() -ieq (Get-ExpectedCommand $name)) {'本程序'} else {'外部安装'}
        Write-Output "$name $owner $($svc.State) $($svc.StartMode) $($svc.PathName)"
    }
    if ($inventory) {Assert-Core $root;Show-Inventory $inventory}
    else { Write-Output '没有 MiConnect 自管运行时，仍可使用兼容的现有运行时。' }
    return
}
$principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw '请仅在安装、修复、更新和卸载时使用管理员 PowerShell' }
if ($Action -eq 'Install') {
    if (Test-Path -LiteralPath $root) {throw '目标目录已存在，未覆盖'}
} elseif (!$inventory) {throw '只处理本程序创建的运行时'}
if (!$PSCmdlet.ShouldProcess($root,"$Action 运行时与手动服务 $($spec.Keys -join ', ')")) {return}
$ConfirmPreference='None'
$lock=[Threading.Mutex]::new($false,'Global\XiaomiConnectServiceManagement')
$locked=$false
try {
    try { $locked=$lock.WaitOne(0) } catch [Threading.AbandonedMutexException] { $locked=$true }
    if (!$locked) {throw '另一项运行时管理事务尚未完成'}
    Report-Stage Check
    Assert-Available
    if ($inventory) {
        $null=Get-RuntimeFiles $root
        $current=Get-Content -LiteralPath $manifestFile -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($current.Owner -ne 'XiaomiConnect' -or $current.Version -ne $version -or $current.Account -ne $inventory.Account) {throw '安装记录已变化，请重新操作'}
        $inventory=$current
    }
    $token=[guid]::NewGuid().ToString('N')
    $backup=Join-Path $base ("previous-"+$token)
    if ($Action -eq 'Uninstall') {
        Uninstall-Payload
        Write-Output '已卸载自管运行时，未删除账号数据和下载缓存。'
        return
    }
    $source=Get-LocalPackage
    if ([IO.Path]::GetExtension($source) -ine '.exe' -or (Get-Item -LiteralPath $source).Length -gt 2GB) {throw '需要原厂 EXE 文件'}
    if (!$Extractor -and !(Test-Path -LiteralPath $tar -PathType Leaf)) {throw '缺少 Windows tar.exe'}
    [void][IO.Directory]::CreateDirectory($base)
    $stage=Join-Path $base ('.stage-'+$token)
    $payload=Join-Path $stage 'files'
    [void][IO.Directory]::CreateDirectory($payload)
    try {
        New-Payload $source $stage $payload
        if ([bool]$Account -ne (Resolve-Account)) {throw '账号服务状态已变化，部署已中止'}
        Assert-Available
        Install-Payload
        if ($inventory) { Write-Output "上个版本及其数据已保留在 $backup" }
        Write-Output "运行时 $version 已部署。双击 MiConnect.exe 即可启动。"
    } finally {
        if ((Split-Path -Parent $stage) -eq $base -and (Split-Path -Leaf $stage) -eq ('.stage-'+$token) -and (Test-Path -LiteralPath $stage)) {
            Assert-PlainPath $stage
            $null=Get-RuntimeFiles $stage
            Remove-Item -LiteralPath $stage -Force -Recurse
        }
    }
} finally {
    if ($locked) { $lock.ReleaseMutex() }
    $lock.Dispose()
}
