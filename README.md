# Kizuna Mirror

Aplikasi Windows untuk **mirroring iPhone (AirPlay) dan Android (USB/Wi-Fi)** ke PC dalam satu UI — dengan target HD 1080p60, mode khusus OBS, dan kontrol dua arah untuk Android.

![version](https://img.shields.io/badge/version-2.0.6-blue) ![platform](https://img.shields.io/badge/platform-Windows%2010%2F11-lightgrey) [![download](https://img.shields.io/badge/download-v2.0.6-brightgreen)](https://github.com/randyapr12/kizuna-miror/releases/tag/v2.0.6)

## Fitur

- **v2.0.6: smooth + anti-delay (terkonfirmasi enak buat streaming)** — pipeline video sink D3D11 dengan decoder auto-plug (memaksa decoder+converter D3D11 bikin pipeline gagal dibangun), Mode Lancar kini anti-delay beneran: frame langsung ditampilkan tanpa ditahan sinkronisasi, buffer audio 0,05 detik, prioritas High. Pastikan Mode Lancar menyala.
- **v2.0.3: perbaikan regresi v2.0.2** — engine langsung berhenti kalau nama receiver mengandung spasi (parser `arguments.txt` tidak menerima kutip/spasi di nilai); spasi pada nama sekarang otomatis jadi strip (`Kizuna-Mirror` di iPhone), pipeline OBS tidak lagi ditulis ke file itu.
- **v2.0.2: smooth 60 fps beneran** — ketemu akar masalah patah-patah: engine UxPlay membaca opsinya dari `arguments.txt` (masih berisi default `-n uxplay-windows -nh`, cap 30 fps), bukan dari argumen aplikasi, jadi preset 1080p60/Mode Lancar tidak pernah terjamin diterapkan. Sekarang aplikasi menulis `arguments.txt` setiap receiver dimulai, pipeline video full GPU (decoder D3D11 + converter D3D11 + sink D3D11, frame tidak bolak-balik CPU↔GPU), dan frame dipacing sinkron timestamp (anti judder).
- **v2.0.1: perbaikan engine nyangkut** — di v2.0 engine iPhone bisa orphan dan menumpuk dobel (penyebab mirroring lag/tidak smooth); sekarang selalu satu engine, status jujur, Berhenti/tutup aplikasi benar-benar mematikan engine.
- **v2.0: aplikasi ditulis ulang pakai Rust (native, tanpa Electron)** — file aplikasi menyusut dari ~190 MB jadi 4,4 MB, zip rilis dari 227 MB jadi 119 MB, RAM jauh lebih hemat. Semua fitur di bawah tetap ada, pengaturan lama terbaca otomatis.

**Tab iPhone (AirPlay — engine UxPlay)**
- Preset 720p60 / 1080p30 / 1080p60 / 4K60 H.265, decode hardware D3D11, PIN opsional
- **Mode USB (baru, eksperimental)**: mirroring lewat kabel via Personal Hotspot-over-USB (driver Apple dari iTunes) + set port lama UxPlay, dengan tombol Deteksi iPhone USB buat cek kesiapan PC
- **Mode Lancar**: optimasi anti-lag untuk 1080p60 (frame dipacing sinkron timestamp anti patah-patah, buffer audio diperkecil, prioritas proses engine dinaikkan)
- **Mode OBS Langsung**: video + audio dikirim lurus ke OBS lewat RTP (`obs-gstreamer`) — mengatasi layar hitam pada Window/Game Capture
- Mode Jendela untuk nonton biasa, tombol firewall sekali klik

**Tab Android (engine scrcpy)**
- Preset 720p60 / **1080p60** / 1080p120 / Native, codec H.264 / H.265
- Koneksi **USB** (paling stabil) atau **Wi-Fi** (ada tombol "Aktifkan Wi-Fi via USB", IP terbaca otomatis)
- **Kontrol dua arah** pakai mouse & keyboard PC, audio ke PC (Android 11+), rekam MP4, matikan layar HP saat mirroring

## Download

### ⬇️ [Download KizunaMirror-2.0.6-win.zip (119 MB)](https://github.com/randyapr12/kizuna-miror/releases/download/v2.0.6/KizunaMirror-2.0.6-win.zip)

Semua versi ada di halaman [Releases](https://github.com/randyapr12/kizuna-miror/releases).

Ekstrak zip-nya, jalankan `KizunaMirror.exe` (SmartScreen: *More info → Run anyway*). Panduan lengkap ada di `CARA-PAKAI.txt` (ikut di dalam zip).

SHA-256 file zip: `244967f244f94b16b0b95053a51a1db596c22dcef9877e3077bc5dc042ebbb7e`

## Build dari source

Syarat: Rust (stable) + koneksi internet (script mengambil engine resmi + verifikasi SHA-256).

```bash
# 1. Ambil engine resmi (UxPlay + scrcpy) ke folder engine/ dan scrcpy/
./fetch-engines.sh        # di Windows: .\fetch-engines.ps1

# 2. Build aplikasi Rust
cd app-rust
cargo build --release
# hasil: app-rust/target/release/KizunaMirror.exe

# 3. Susun folder rilis: KizunaMirror.exe di root, lalu
#    resources/engine  <- isi folder engine/
#    resources/android-engine <- isi folder scrcpy/
#    resources/scripts <- isi app-rust/scripts/
#    resources/obs-plugin/obs-gstreamer.dll
```

Folder `app/` adalah UI Electron lama (v1.x) — disimpan sebagai referensi, tidak dipakai lagi sejak v2.0.

Repo ini hanya berisi kode sumber UI-nya. Engine besar (250 MB+) dan DLL biner pihak ketiga memang **tidak** disimpan di git — script `fetch-engines` di atas yang mengunduhnya dari rilis resmi upstream, lengkap dengan verifikasi SHA-256. Pengguna biasa tidak perlu build sendiri: pakai file jadi dari bagian **Download** di atas.

## Catatan jujur

- Konten DRM (Netflix, Apple TV+, dll) tampil hitam di mirroring iPhone — itu proteksi FairPlay Apple, berlaku untuk semua receiver non-Apple.
- Di Android, aplikasi yang melarang perekaman layar juga bisa tampil hitam — kebijakan aplikasinya.
- Mirroring Android butuh **USB Debugging** aktif (Opsi Pengembang). Di Xiaomi, kontrol mungkin butuh juga *USB debugging (Security settings)*.

## Lisensi & kredit

- Kode UI aplikasi ini: **MIT** (lihat `LICENSE`).
- Engine iPhone: [UxPlay 1.73.6](https://github.com/FDH2/UxPlay) (GPLv3), paket Windows [uxplay-windows](https://github.com/leapbtw/uxplay-windows) — tanpa modifikasi; script build menambahkan DLL GStreamer RTP/UDP dari paket resmi MSYS2 1.28.1 agar Mode OBS Langsung berfungsi (sumber persisnya di `ENGINE-NOTICE.txt`).
- Engine Android: [scrcpy 5.0.1](https://github.com/Genymobile/scrcpy) (Apache-2.0) — dibundel tanpa modifikasi.
- Plugin OBS: [obs-gstreamer](https://github.com/fzwoch/obs-gstreamer) (GPL-2.0).

Detail asal-usul, versi, dan hash setiap komponen: **`ENGINE-NOTICE.txt`**.
