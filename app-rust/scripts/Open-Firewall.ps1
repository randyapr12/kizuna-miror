# Kizuna Mirror - buka Windows Firewall untuk engine UxPlay
# Dijalankan elevated (UAC) dari aplikasi, atau manual:
#   powershell -ExecutionPolicy Bypass -File Open-Firewall.ps1 -EngineExe "C:\...\uxplay-windows.exe"
param(
  [string]$EngineExe = ""
)

$ErrorActionPreference = "Continue"

function Add-Rule($name, $params) {
  if (Get-NetFirewallRule -DisplayName $name -ErrorAction SilentlyContinue) {
    Write-Host "Sudah ada: $name"
  } else {
    New-NetFirewallRule -DisplayName $name @params | Out-Null
    Write-Host "Ditambahkan: $name"
  }
}

if ($EngineExe -and (Test-Path $EngineExe)) {
  # Aturan khusus program engine: dibuka untuk SEMUA profil jaringan.
  # Alasannya Mode USB iPhone — adapter "Apple Mobile Device Ethernet"
  # (jalur hotspot kabel) biasanya terdeteksi Windows sebagai jaringan
  # Public/Unidentified, jadi aturan Private-only tidak akan meloloskan
  # koneksi mirroring lewat kabel. Aturan ini sempit: hanya exe engine.
  $engineRule = Get-NetFirewallRule -DisplayName "Kizuna Mirror (Engine)" -ErrorAction SilentlyContinue
  if ($engineRule) {
    $engineRule | Set-NetFirewallRule -Profile Any
    Write-Host "Diperbarui (semua profil): Kizuna Mirror (Engine)"
  } else {
    New-NetFirewallRule -DisplayName "Kizuna Mirror (Engine)" -Direction Inbound -Action Allow -Program $EngineExe -Profile Any | Out-Null
    Write-Host "Ditambahkan: Kizuna Mirror (Engine)"
  }
}

Add-Rule "Kizuna Mirror (Port 7000-7002 TCP)" @{
  Direction = "Inbound"; Action = "Allow"; Protocol = "TCP"; LocalPort = "7000-7002"; Profile = "Private"
}
Add-Rule "Kizuna Mirror (Port 7000-7002 UDP)" @{
  Direction = "Inbound"; Action = "Allow"; Protocol = "UDP"; LocalPort = "7000-7002"; Profile = "Private"
}
Add-Rule "Kizuna Mirror (mDNS 5353 UDP)" @{
  Direction = "Inbound"; Action = "Allow"; Protocol = "UDP"; LocalPort = "5353"; Profile = "Private"
}
# Port legacy untuk Mode USB iPhone (set port lama UxPlay: -p tanpa nomor)
Add-Rule "Kizuna Mirror (USB Legacy TCP 7100)" @{
  Direction = "Inbound"; Action = "Allow"; Protocol = "TCP"; LocalPort = "7100"; Profile = "Private"
}
Add-Rule "Kizuna Mirror (USB Legacy UDP 6000-6001)" @{
  Direction = "Inbound"; Action = "Allow"; Protocol = "UDP"; LocalPort = "6000-6001"; Profile = "Private"
}
Add-Rule "Kizuna Mirror (USB Legacy UDP 7011)" @{
  Direction = "Inbound"; Action = "Allow"; Protocol = "UDP"; LocalPort = "7011"; Profile = "Private"
}

Write-Host ""
Write-Host "Selesai. Firewall Kizuna Mirror sudah dibuka (aturan engine: semua profil; aturan port: Private)."
Write-Host "Tekan Enter untuk menutup."
[void][System.Console]::ReadLine()
