# Blueprint Arsitektur & Spesifikasi Teknis: Rust Desktop Cat (Video Littleone + KuroCat)

> **Status**: Dokumen Spesifikasi Arsitektur & Implementasi (v1.3 — Windows-First Rust Core · Future macOS SwiftUI Shell)  
> **Target Bahasa**: **Rust Core (100% untuk Windows)** + **Thin Swift/SwiftUI Shell** (khusus macOS Apple Silicon di Phase 6)  
> **Prioritas Saat Ini**: **Fokus penuh Windows 10/11 (`x86_64-pc-windows-msvc`) terlebih dahulu**; macOS Apple Silicon (`aarch64-apple-darwin`) menyusul memakai Rust Core yang sama lewat `cat-ffi`.  
> **Karakter Kucing**: **Maru** — 1 karakter kucing custom eksklusif (_Chonky Grey-Brown Mackerel Tabby_) yang didesain prosedural 2.5D langsung dari 4 foto asli Maru (tanpa sistem multi-skin / Dressing Room / SkinSwap).  
> **Referensi Utama**:
>
> 1. Video referensi: [`Xiaozhi_-_Littleone_video_no_watermark.mp4`](../assets/reference/video/Xiaozhi_-_Littleone_video_no_watermark.mp4) (720×1280, 13.54s)
> 2. Repository sumber terbuka: [`KuroCat`](https://github.com/chanke17/KuroCat) (v1.7.3 — macOS Swift, Windows Win32/GDI+ C++17, Shared Rig & Audio DSP)

---

## 1. Ringkasan Eksekutif & Visi Produk

Dokumen ini merancang aplikasi **Desktop Cat Companion native berbasis Rust** untuk **1 karakter kucing custom** (mengikuti foto asli kucing pengguna) yang menggabungkan:

1. **Kehangatan visual & kejelasan mikro-interaksi dari video referensi (_Littleone_)**: gaya ilustrasi _cozy flat-vector_ yang ramah, lampu tombol individual (_solid keycap lighting_), sakelar satu-klik untuk menampilkan/menyembunyikan huruf QWERTY pada keycap, mouse yang benar-benar meluncur secara 2D dengan tombol kiri/kanan menyala terpisah, **animasi scroll wheel yang diikuti gerakan cakar naik-turun**, **mode kidal (_left-handed_) sejati** yang memindahkan mouse ke sisi kanan tanpa merusak susunan huruf keyboard, **Live "Recolor Everything" Studio** untuk periferal meja, serta ekspresi mata tersenyum dengan partikel hati kuning (`💛`).
2. **Kedalaman teknis, performa ekstrem, & fitur lengkap dari _KuroCat_ (v1.7.3)**: sistem pelacakan kepala 2.5D sferis (_ellipsoid dome_), fisika pegas orde-2 (_damped harmonic springs_), input tingkat perangkat keras **True NKRO** yang bekerja di dalam game DirectX/Vulkan fullscreen, alokasi 4 anggota tubuh (2 cakar depan + kaki belakang untuk tombol ke-3 + ekor untuk tombol ke-4), _hunting mode_ (pupil boba), _petting_, _yawn/sleep_, _long-cat scruff drag_, deteksi musik (headphone + not balok), **privasi tutup mata otomatis saat fokus di kolom password**, mode Gamepad/Pen Tablet/Trackpad, sintesis audio mekanikal & dengkuran (_purr_) 100% prosedural tanpa aset audio, serta dukungan streaming OBS (_transparent_ & _green screen_).

### Mengapa Rust Core + Native Shell (Windows-First, SwiftUI di macOS)?

Dengan memisahkan **Pure Rust Core** (zero dependensi OS) dari **Native Shell**, kita mendapat keunggulan maksimal di kedua OS tanpa duplikasi:

- **Zero Duplikasi Core**: Fisika pegas, 2.5D rig, desain karakter kucing custom, 2D vector renderer (`tiny-skia` dengan AVX2 di Windows & NEON di Apple Silicon), deduplikasi input, dan sintesis audio DSP ditulis **satu kali saja dalam Rust** — 100% identik piksel-per-piksel!
- **Windows (Fokus Utama Saat Ini — 100% Rust)**: Integrasi langsung tanpa FFI ke crate resmi Microsoft `windows` + `egui` on-demand untuk Settings/Recolor Studio → single binary `.exe` **≤ 3 MB**, RAM idle **≤ 15 MB**, render **≤ 2.5 ms @ 2× DPI**, dan CPU **~0%** saat diam.
- **macOS Apple Silicon (Phase 6 — SwiftUI + Rust `.a`)**: Shell tipis Swift memanggil Rust Core melalui `cat-ffi` (`cbindgen`), sehingga kita langsung mendapat jendela Settings & `ColorPicker` **SwiftUI 100% native Apple**, `NSPanel`, `IOHIDManager`, dan `GameController` tanpa harus menulis binding `unsafe` AppKit manual di Rust.
- **Kualitas visual karakter jauh lebih maksimal**: corak bulu, gradasi, telinga, pola wajah, warna iris mata, kaus kaki cakar (_paw socks_), dan bantalan cakar (_toe beans_) dirancang khusus sesuai foto asli kucing pengguna.

> **Catatan Evaluasi REA (Reverse Engineer Anything)**:  
> REA tidak perlu dijalankan pada tahap investigasi ini karena seluruh kode sumber `KuroCat` tersedia utuh secara open-source di workspace (`Sources/`, `windows/src/`, `linux/src/`, `shared/`, `docs/`, `mcp/`), sedangkan referensi kedua berupa video MP4 standar yang telah dianalisis secara langsung frame-by-frame beserta metadata kontainernya. Seluruh fakta arsitektur di bawah berasal langsung dari pembacaan kode sumber aktual dan observasi visual video.

---

## 2. Analisis Mendalam Sumber Referensi

### 2.1 Breakdown Frame-by-Frame Video Referensi (`Xiaozhi_-_Littleone_video_no_watermark.mp4`)

| Timestamp     | Teks / Fitur di Video                                    | Observasi Visual & Perilaku Mikro                                                                                                                                                                                                                                                                                                                                                  | Kebutuhan Teknis untuk Rust App                                                                                                                                                                                          |
| ------------- | -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `00:00`       | _"That tiny keyboard & mouse — just for show?"_          | Kucing oranye tabby gemuk duduk di belakang keyboard mekanikal putih-kompak berbingkai gelap dengan tombol aksen oranye di sisi kiri & kanan, serta mouse oval putih di sisi kiri penonton. **4 cakar krem bulat** berjajar rapi di belakang keyboard. Mata hijau besar berpupil oval gelap, 3 kumis per sisi, tanpa mulut di posisi netral, garis luar (_outline_) hangat lembut. | Preset bawaan **Cozy Orange Tabby**; layout meja 65% kompak; 4-paw idle resting pose; gaya _outline_ hangat.                                                                                                             |
| `00:01–00:02` | _"Press a key — the same key lights up"_                 | Saat tombol ditekan, **tombol fisik yang sama di keyboard mini menyala solid** (hijau terang). Kepala kucing miring dan mata melirik ke tombol tersebut. Cakar yang mengetik turun menekan tombol, sedangkan **cakar yang tidak mengetik sedikit melipat/menekuk manis ke dada** (_tuck-paw pose_). Muncul **floating keycap pill** (`3`, `2`) dengan bevel 3D ringan.             | Per-key **solid emissive highlight** (warna bisa dikustomisasi); _tuck-paw_ animasi untuk tangan menganggur saat 1-hand typing; queue floating keycap pill.                                                              |
| `00:03`       | _"Letters on the keycaps — one switch in Settings"_      | Keyboard beralih dari keycap polos minimalis (`00:00–00:02`) menjadi **huruf QWERTY tercetak jelas** pada setiap tombol (berorientasi menghadap kucing / terbalik dari penonton). Ditampilkan pill `E` saat ditekan.                                                                                                                                                               | Toggle boolean `show_keycap_legends` 1-klik di Settings (default bersih/polos atau menyala, cached offscreen).                                                                                                           |
| `00:04`       | _"Holding a key? it holds it too"_                       | Tombol `space` ditahan → cakar tetap menempel di spacebar, spacebar tetap menyala & tertekan, dan pill `space` tetap aktif selama tombol ditahan.                                                                                                                                                                                                                                  | _True key-down/key-up hold state_ (bukan one-shot animation); floating pill mode _held-sticky_ opsional atau hold highlight kontinu.                                                                                     |
| `00:05`       | _"Now the mouse — left & right light up separately"_     | Lengan kucing **memanjang secara ekspresif** dari bahu menuju mouse dengan siluet mulus; badan ikut condong ke arah mouse. Belahan tombol kiri dan tombol kanan pada mouse mini **menyala secara terpisah** (oranye hangat). Indikator `Left` / `Right` terlihat jelas.                                                                                                            | IK lengan elastis berkontur mulus; mask tombol mouse kiri & kanan independen dengan warna glow kustom; opsional pill `Left`/`Right`.                                                                                     |
| `00:06–00:07` | _"The scroll wheel too — up, down, the paw follows"_     | Roda gulir (_scroll wheel_) di tengah mouse menyala dan bergeser naik/turun, sementara **cakar kucing di atas mouse ikut menggeser naik-turun mengikuti arah scroll**!                                                                                                                                                                                                             | **Fitur kunci pembeda dari KuroCat**: menangkap `RI_MOUSE_WHEEL`/`scrollWheel`/`REL_WHEEL`, menggerakkan spring `scroll_wheel_pos` + `scroll_paw_offset_y` + glow roda gulir.                                            |
| `00:08`       | _"Move your mouse — its little mouse slides along"_      | Saat kursor pengguna bergerak di layar, **mouse mini benar-benar meluncur secara 2D** di atas area meja, sementara lengan panjang, kepala, dan mata kucing terus melacak posisi mouse tersebut.                                                                                                                                                                                    | **2D Mousepad Tracking Zone**: memetakan koordinat normalisasi layar `(nx, ny)` ke area gerak mouse di meja (mis. `±16×10` unit kanvas) + antisipasi kecepatan, bukan sekadar getaran velocity `±5.5px` seperti KuroCat. |
| `00:09`       | _"Left-handed? switch the mouse to the other side"_      | **Mouse berpindah ke sisi kanan penonton** (kiri kucing), keyboard bergeser ke kiri untuk keseimbangan komposisi, dan kucing mengulurkan lengan sebelahnya ke mouse — **sementara orientasi huruf keyboard tidak ikut terbalik cermin!**                                                                                                                                           | **True Left-Handed Desk Rig** (`Handedness::RightHanded                                                                                                                                                                  | LeftHanded`) yang mengubah koordinat mouse/keyboard & pemetaan lengan tanpa melakukan `Scale(-1, 1)` pada teks keycap. |
| `00:10`       | _"Recolor everything — keyboard, key glow, mouse"_       | Warna casing keyboard berubah seketika menjadi hijau mint pastel (`#A8E6CF`), tombol aksen oranye, glow tombol & warna mouse berubah sesuai pilihan pengguna.                                                                                                                                                                                                                      | **Live Recolor Studio**: color picker instan langsung di Settings untuk `keyboard_case`, `keycap_base`, `keycap_accent`, `key_glow`, `mouse_body`, `mouse_glow`, `scroll_wheel` (tersimpan langsung di `config.toml`).   |
| `00:11–00:13` | _"Every key, every click, it's right there with you 💛"_ | Transisi tema keyboard biru navy gelap (`00:11`), lalu kucing menutup mata membentuk **garis senyum melengkung lembut (`— —`)** disertai **partikel hati kuning (`💛`)** yang melayang lembut ke atas kepala, lalu duduk tenang.                                                                                                                                                   | Ekspresi _happy closed eyes_ + sistem partikel **Heart (`💛`)** saat dielus (_petting_), mencapai milestone ketikan, atau transisi istirahat nyaman.                                                                     |

---

### 2.2 Breakdown Arsitektur Mendalam `KuroCat` (v1.7.3)

Hasil bedah kode sumber aktual KuroCat di [`shared/`](https://github.com/chanke17/KuroCat/tree/main/shared), [`windows/src/`](https://github.com/chanke17/KuroCat/tree/main/windows/src), [`Sources/`](https://github.com/chanke17/KuroCat/tree/main/Sources), dan [`linux/src/`](https://github.com/chanke17/KuroCat/tree/main/linux/src):

1. **Single-Source Coordinate Rig ([`shared/rig.json`](https://github.com/chanke17/KuroCat/blob/main/shared/rig.json), [`shared/Rig.hpp`](https://github.com/chanke17/KuroCat/blob/main/shared/Rig.hpp))**:
   - Kanvas logis `360 × 320`, `SeatAnchor = (184, 226)`, `HeadRest ≈ (184, 126)`.
   - Rotasi kepala 2.5D ortografis (`Ry` lalu `Rx`): `yawRad = headYaw * 0.50`, `pitchRad = headPitch * 0.36`, geser horizontal `headYaw * 7.5`.
   - Permukaan kepala `dome` elipsoid (`rx=46, ry=40, depth=29.6`, `z = 29.6 * sqrt(max(0, 1 - x²/46² - y²/40²))`) atau `plane` (`z = 27.5`).
   - Deformasi tubuh: `sy = bodySquash * (1 - lieS * 0.42)`, `sx = (1 + (1 - bodySquash) * 0.55) * (1 + lieS * 0.03)`.
   - Pembatas rahang (_jaw line_) 3D `skinJawSide`: kurva kubik `(-44c, 8) → (0, 34) → (44c, 8)` yang ikut berputar 3D bersama kepala sehingga warna/pola kepala dan badan tidak saling bocor di leher.
2. **Mesin Fisika Orde-2 & State Machine ([`CatPhysics.hpp`](https://github.com/chanke17/KuroCat/blob/main/windows/src/CatPhysics.hpp), [`CatPhysics.swift`](https://github.com/chanke17/KuroCat/blob/main/Sources/CatPhysics.swift))**:
   - Semua gerak animasi memakai _semi-implicit Euler spring_ (`v += ((target - x)*k - v*c)*dt; x += v*dt`), dengan _substepping_ hingga 4 langkah saat `dt > 1/28s` agar pegas kaku tetap stabil di mode hemat daya 15–30 Hz.
   - **NKRO 4-limb**: tombol ke-1 & ke-2 → cakar depan kiri/kanan (dengan _cross-side borrowing_ saat 2 tombol ditekan di sisi yang sama dan mouse tidak aktif), tombol ke-3 → **kaki belakang (`hindFoot`)**, tombol ke-4 → **ekor (`tailTip`)** dengan pantulan `18 rad/s`.
   - **Perilaku lengkap**: _Hunting mode_ (kecepatan mouse `> 1500 px/s` → pupil slit `5×13.5` melebar jadi boba `18.8×18.8`, tubuh merunduk), _Always Hunt_, _Mouse-shake Dizzy_ (`> 6.8s` warning bintang berputar, `>= 10.0s` rebah `-83.7°` selama `6.0s`), _Scruff-shake Dizzy_, _Episodic Anger_ (`>= 260 KPM` selama `3.2s` → alis V + urat marah `4.2s`, cepat reda saat dielus `2.6×`), _Petting_ (zona elips kepala, akumulator `> 45px`), _Yawn_ (`42s` idle, durasi `2.35s`) & _Sleep/Lie_ (`45s..80s` idle, `z` setiap `2.6s`), _Scruff Drag_ (pendulum long-cat membawa keyboard + mouse/tablet skala `0.74×`), _Music Headphones_ (`0.8s` sustain / `1.8s` grace, angguk ritmis ~112 BPM), _Password Focus Privacy_, _Gamepad Mode_ (ekor melilit 3 putaran heliks), _Pen Tablet_ (ink trail 28 titik), _Trackpad_ (macOS), dan _Skin Swap_ (`2.0s` animasi tabrak kepala di [`SkinSwap.hpp`](https://github.com/chanke17/KuroCat/blob/main/shared/SkinSwap.hpp)).
3. **Format Skin `.kurocat` v1/v2 & `.kurokb` v1 ([`SkinSpec.hpp`](https://github.com/chanke17/KuroCat/blob/main/shared/SkinSpec.hpp), [`KeyboardSkinSpec.hpp`](https://github.com/chanke17/KuroCat/blob/main/shared/KeyboardSkinSpec.hpp), [`PartTextureWarp.hpp`](https://github.com/chanke17/KuroCat/blob/main/shared/PartTextureWarp.hpp))**:
   - Data vektor murni (bukan sprite statis!): 27 slot `palette`, 19 parameter `shape`, hingga 64 `regions` (kurva Bézier kubik di-subdivisi 16 segmen), hingga 1024 `marks` (poligon & stroke dengan brush `round`/`soft`/`airbrush`/`smudge`), `partGradients`, 12 `partTextures` PNG v2 (di-warp secara analitik _ray-ellipsoid_ `256×232` untuk kepala dan _strip mesh_ untuk lengan/ekor/badan), dan hingga 8 `decorations` (stiker PNG @2x pada anchor `headTop`/`face`/`neck`/`tailTip`).
4. **Input Capture Lintas-OS & Anti-Race Condition ([`InputEngine.hpp`](https://github.com/chanke17/KuroCat/blob/main/windows/src/InputEngine.hpp), [`KeyboardState.hpp`](https://github.com/chanke17/KuroCat/blob/main/windows/src/KeyboardState.hpp))**:
   - Windows 3-layer: Raw Input (`RIDEV_INPUTSINK | RIDEV_DEVNOTIFY`, buffer stack `256 B` zero-alloc) + thread khusus `WH_KEYBOARD_LL` (delay `40 ms`) + fallback `GetAsyncKeyState` sadar `HKL` (aman untuk layout Colemak/Dvorak) + deduplikasi 30 ms per-device + guard `80 ms` + pemulihan tombol nyangkut `200 ms` + auto-recovery `5 s`.
   - macOS: `IOHIDManager` persisten (mencegah kebocoran handle pada Karabiner-Elements) + `CGEventTap` listen-only + diskriminasi Trackpad vs Mouse via `LocationID` tanpa `IOHIDManagerOpen`.
   - Linux: XInput2 (`XI 2.2` agar menembus grab game) + kernel `evdev` + estimasi kursor Wayland + sinkronisasi HiDPI root-pixel.
5. **Sintesis Audio Prosedural Real-Time ([`KeySound.hpp`](https://github.com/chanke17/KuroCat/blob/main/shared/KeySound.hpp))**:
   - 0 byte file audio! 48 kHz _damped modal cavity resonators_ + mikro-transien 0.3–0.8 ms: 4 switch (_Linear_, _Tactile_, _Clicky_, _Mahjong_), 6 varian acak per jenis (`down/up × normal/wide`), _stabilizer pitch_ `0.88×` untuk Space/Enter/Shift/Backspace/CapsLock, `PurrSynth` (~25 Hz + siklus napas asimetris `2.45s`), 24-voice polyphony + soft limiter `tanh()`, dan **auto-release perangkat audio setelah 1.5–2.0 detik hening**.
6. **Windowing, Privasi, Streaming & Keamanan**:
   - Windows: `UpdateLayeredWindow` BGRA premultiplied + geometric hit-test click-through + 4 jalur unlock (`Alt`, `Ctrl+Alt+Shift+P`, Tray, Second-Instance) + perbaikan drag lintas-monitor `WM_DPICHANGED` + jendela non-layered terpisah untuk OBS Green Screen (`#00FF00`) + batasan drain message loop `10 ms` (anti-starvation mouse 8000 Hz).
   - Privasi Password: Win32 `ES_PASSWORD` + UIA MTA thread (`CurrentIsPassword`), macOS `IsSecureEventInputEnabled` + AX, Linux AT-SPI D-Bus dengan status `pending_` agar karakter pertama password tidak pernah bocor.
   - Auto-updater terverifikasi SHA-256 langsung dari GitHub Releases API digest (tidak pernah mengikuti URL dari JSON mirror).

---

### 2.3 Matriks Fusi Fitur (Video Littleone + KuroCat → Rust Desktop Cat)

| Kategori             | Fitur dari Video (_Littleone_)                                                                                    | Fitur dari _KuroCat_                                                                         | Desain Gabungan di Rust                                                                                                                                              |
| -------------------- | ----------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Visual Karakter**  | Cozy flat-vector, 4 cakar idle berjajar, mata ekspresif, outline hangat, tuck-paw typing                          | 2.5D dome head turn, slit→boba eyes, siluet mulus + proporsi fleksibel                       | **1 karakter kucing custom** yang dibentuk langsung dari **foto kucing pengguna** dengan estetika cozy video + rig 2.5D KuroCat _(tanpa sistem multi-skin/SkinSwap)_ |
| **Keyboard**         | Per-key solid glow, 1-click toggle legends (blank vs QWERTY), hold fidelity                                       | 65% 3D mechanical keycaps (`1.44px` sink), RGB marquee comet, 3rd hind paw, 4th tail         | 3D mechanical keycaps + **solid glow customizable** + **1-click Legend Switch** + **RGB Marquee** (opsional) + **NKRO 4-limb** + **Tuck-paw**                        |
| **Mouse & Scroll**   | Tombol L/R menyala terpisah, **scroll wheel glow + cakar ikut naik-turun**, **2D sliding mouse** + lengan panjang | Mouse velocity nudge, Pen Tablet + ink trail, Trackpad, Gamepad 3-coil tail                  | **2D Sliding Mousepad** (lengan IK memanjang mulus) + **L/R split lighting** + **Scroll Wheel paw-scrub** + Pen Tablet + Trackpad + Gamepad                          |
| **Handedness**       | **Switch mouse ke sisi lain (Left-Handed)** tanpa merusak keyboard                                                | `flipHorizontal` seluruh kanvas                                                              | **`Handedness` layout rig sejati** (mouse pindah kanan, keyboard geser kiri, huruf tetap normal) + `flipHorizontal` terpisah                                         |
| **Kustomisasi**      | **Recolor Everything** instan (keyboard, key glow, mouse)                                                         | 3 tema keyboard bawaan + preset warna mata                                                   | **Live Recolor Studio** untuk seluruh periferal meja (keyboard case, keycap, aksen, key glow, mouse, click glow, scroll wheel) + preset tersimpan di `config.toml`   |
| **Emosi & Partikel** | Mata senyum (`— —`) + **hati kuning (`💛`)**                                                                      | Hunting boba, dizzy spiral, anger vein, petting shimmer, sleep `z`, music notes, scruff drag | Semua state emosi KuroCat + **Heart particles (`💛`)** & cozy post-typing smile _(SkinSwap dihilangkan karena hanya 1 kucing)_                                       |
| **Audio**            | Feedback ketukan ritmis                                                                                           | 4 switch mekanikal + PurrSynth (zero-asset DSP)                                              | Semua switch KuroCat + **Mouse Click micro-switch** + **Scroll Wheel detent tick** + `PurrSynth` via lock-free ring buffer                                           |

---

## 3. Arsitektur Sistem & Rust Workspace Blueprint

### 3.1 Diagram Aliran Data & Subsistem

```mermaid
flowchart LR
    subgraph WIN["Windows Host (NOW — 100% Rust)"]
        W_IN["Win32 Input<br/>RawInput + LLHook + Async<br/>UIA Password + SMTC Music"]
        W_WND["Win32 Overlay & Tray<br/>Layered DIB / OBS Green<br/>Per-Monitor DPI v2"]
        W_UI["cat-ui (egui on-demand)<br/>Recolor Studio + Settings"]
    end

    subgraph CORE["Pure Rust Core (100% Shared, Zero OS Deps)"]
        KST["cat-input-state<br/>Multi-Source Dedupe + NKRO<br/>Scroll + 2D Cursor + KPM"]
        RIG["cat-rig<br/>rig.json (360x320)<br/>2.5D Dome + Handedness"]
        CHAR["cat-character<br/>1 Custom Cat (dari Foto)<br/>DeskTheme Live Recolor"]
        PHY["cat-physics<br/>Springs + State Machine<br/>4-Limb IK + Adaptive FPS"]
        REN["cat-renderer<br/>tiny-skia 2.5D Vector<br/>Static KB Cache + Dirty-Skip"]
        AUD["cat-audio<br/>Lock-Free DSP (48 kHz)<br/>Keys + Mouse + Scroll + Purr"]
    end

    subgraph MAC["macOS Apple Silicon Host (Phase 6 — Thin Swift + SwiftUI)"]
        FFI["cat-ffi (.a + C header)"]
        M_SHELL["Swift Shell<br/>NSPanel + IOHID + CGEventTap<br/>SwiftUI Settings & ColorPicker"]
    end

    W_IN --> KST
    W_IN --> PHY
    KST --> PHY
    KST --> AUD
    RIG --> PHY
    RIG --> REN
    CHAR --> REN
    PHY --> REN
    PHY --> AUD
    REN -->|"Premultiplied BGRA Pixmap"| W_WND
    W_UI --> CHAR
    W_UI --> PHY
    CORE -.-> FFI
    FFI -.-> M_SHELL
```

### 3.2 Struktur Cargo Workspace (Windows-First + Siap `cat-ffi` untuk SwiftUI)

```text
rust-cat-desktop/
├── Cargo.toml                      # Workspace root (profile.release: lto=fat, opt-level=3, panic=abort, strip=true)
├── assets/
│   ├── rig.json                    # Single source of truth koordinat (di-embed via include_str!)
│   ├── music-players.json          # Fallback daftar media player (di-embed)
│   └── reference/                  # Foto asli kucing pengguna (referensi desain karakter, tidak di-bundle)
├── crates/
│   ├── cat-rig/                    # [Core] Konstanta rig, proyeksi 2.5D dome/plane, jaw clip, DeskLayout (Right/Left-handed)
│   ├── cat-character/              # [Core] 1 kucing custom (palette, markings, proporsi dari foto) + DeskTheme Recolor
│   ├── cat-input-state/            # [Core] Pure logic: KeyboardState dedupe, ScrollState, MousepadMapper, Gamepad, KPM
│   ├── cat-physics/                # [Core] Spring1D/2D, Behavioral State Machine, 4-limb & tuck-paw, Adaptive FPS, DirtyPose
│   ├── cat-renderer/               # [Core] tiny-skia 2.5D vector renderer, static keyboard cache, single bespoke cat pipeline
│   ├── cat-audio/                  # [Core] Zero-asset 48 kHz DSP (Linear/Tactile/Clicky/Mahjong, MouseClick, ScrollTick, Purr) + cpal
│   ├── cat-platform-win/           # [Windows — NOW] Win32 layered overlay, OBS green screen, 3-layer input, UIA, SMTC, autostart
│   ├── cat-ui-win/                 # [Windows — NOW] On-demand Settings + Live Recolor Studio (egui/softbuffer) + Tray/Hotkey
│   ├── cat-updater/                # [Opsional] SHA-256 verified GitHub Release updater (ureq/rustls + sha2 + subtle)
│   ├── cat-app-win/                # [Windows — NOW] Binary .exe utama: anti-starvation loop, single-instance, crash log
│   └── cat-ffi/                    # [Phase 6] C-ABI staticlib (.a) + cbindgen header membungkus Rust Core untuk macOS SwiftUI
├── macos/                          # [Phase 6] Thin Swift + SwiftUI app shell khusus Apple Silicon (aarch64-apple-darwin)
└── tests/
    ├── rig_golden.rs               # Validasi numerik identik terhadap tests/rig/golden.tsv milik KuroCat
    ├── input_dedupe.rs             # Unit test skenario Raw+Hook+Async+Colemak+Scroll+Disconnect
    └── render_regression.rs        # Snapshot PNG 6-pose (Idle, Typing, Scroll, LeftHanded, Hunt, Pet/Hearts, Drag, Sleep)
```

### 3.3 Pemilihan Stack Teknologi & Rasionalisasi Teknis

| Lapisan                                 | Pilihan Utama (Recommended)                                                              | Alternatif                      | Rasionalisasi Arsitektural                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| --------------------------------------- | ---------------------------------------------------------------------------------------- | ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **2D Vector Renderer (Shared Core)**    | **`tiny-skia`** + **`fontdue`** (atau `ab_glyph`)                                        | `vello` + `wgpu` / `skia-safe`  | **Mengapa `tiny-skia`**: (1) 100% pure Rust (kompilasi cepat, tanpa C++/LLVM Skia), (2) RAM ~3–5 MB vs `wgpu` 40–80 MB VRAM, (3) **anti-aliased clip mask bawaan** (menghilangkan hack 80×80 supersampling GDI+), (4) langsung menulis buffer `Pixmap` premultiplied untuk Win32 `UpdateLayeredWindow` maupun macOS `CGImage`/`CALayer` tanpa GPU readback, (5) aman di game DX12/Vulkan/RDP/VM, (6) `~1.5–2.5 ms` per frame @ `720×640` dengan SIMD AVX2/NEON. |
| **Windows Native Shell (NOW)**          | Crate resmi Microsoft **`windows`** (Win32 + WinRT SMTC + UIA + WASAPI + XInput)         | `winit` untuk overlay           | Kontrol absolut atas `WS_EX_LAYERED` + `UpdateLayeredWindow`, `WS_EX_NOACTIVATE`, recreate HWND non-layered untuk OBS Green Screen, `WM_INPUT`, `WM_DPICHANGED` drag guard, dan loop drain cap 10 ms.                                                                                                                                                                                                                                                           |
| **Windows Tray & Settings UI (NOW)**    | **`tray-icon`** + **`muda`** + **`global-hotkey`** + **`egui` on-demand** (`softbuffer`) | Native Win32 owner-draw         | `egui` memberi HSV/RGB color picker live (_Recolor Everything_), slider, dan preview kucing di Settings. Karena di-**spawn hanya saat user membuka Settings** dan di-drop saat ditutup, **biaya RAM/CPU saat idle adalah 0**!                                                                                                                                                                                                                                   |
| **macOS Apple Silicon Shell (Phase 6)** | **Thin Swift + SwiftUI** memanggil **`cat-ffi`** (`staticlib` `.a` + `cbindgen`)         | 100% Rust `objc2`               | Mendapat jendela Settings & `ColorPicker` **SwiftUI 100% native Apple**, `NSPanel`, `IOHIDManager`, `CGEventTap`, Trackpad `LocationID`, dan `GameController` yang super ergonomis, sementara 100% fisika/render/audio tetap berbagi Rust Core yang sama!                                                                                                                                                                                                       |
| **Real-Time Audio (Shared Core)**       | **`cpal`** + **`rtrb`** (lock-free SPSC ring buffer)                                     | Native WASAPI / `AVAudioEngine` | `cpal` membungkus WASAPI (Windows) dan CoreAudio (macOS). **`rtrb`** memastikan komunikasi bebas mutex di audio callback; stream di-drop otomatis setelah 1.5–2.0s silent!                                                                                                                                                                                                                                                                                      |
| **Serialisasi & Persistensi**           | **`serde`** + **`toml`** + **`directories`**                                             | `serde_json`                    | `toml` (atomic write `.tmp` → rename) untuk `config.toml` & `stats.toml` lintas-OS; bersih dan manusiawi dibaca.                                                                                                                                                                                                                                                                                                                                                |
| **HTTP & Verified Updater**             | **`ureq`** (dengan `rustls`) + **`sha2`** + **`subtle`**                                 | `reqwest` (tokio)               | Opsional & super kecil (tanpa runtime async `tokio` raksasa!) — 1 background thread untuk cek GitHub Releases API & verifikasi digest SHA-256 _constant-time_.                                                                                                                                                                                                                                                                                                  |

---

## 3.4 Spesifikasi Karakter Custom: **Maru** (`cat-character`)

Seluruh atribut visual **Maru** diekstrak langsung dari 4 foto referensi asli (_Chonky Grey-Brown Mackerel Tabby_) dan dikodekan sebagai satu struktur vektor 2.5D statis yang konsisten di semua pose:

```rust
pub struct CatCharacterSpec {
    pub name: &'static str,          // "Maru"
    pub proportions: CatProportions, // body_width: 1.20, head_scale: 1.02, cheek_fullness: 1.10, ear_size: 1.05, ear_pointiness: 1.15, tail_length: 1.05, tail_thickness: 1.18
    pub palette: CatPalette,         // Lihat tabel palet Maru di bawah
    pub eyes: EyeAppearance,         // Olive-chartreuse (#C5C97B -> #D8DC93) + eyeliner hitam (#242220)
    pub coat_regions: &'static [CoatRegion], // Perut krem-pasir hangat (#D5C1A0), moncong & dagu putih-krem (#EBE6DC), ujung ekor hitam pekat (#1E1D1C)
    pub coat_marks: &'static [CoatMark],     // Huruf M dahi, garis eyeliner pipi, 2 garis kalung dada, belang mackerel tubuh/lengan/ekor
    pub show_neutral_mouth: bool,    // false = gaya minimalis cozy (hidung pink-terracotta menonjol), true = tambah mulut ω kecil
    pub cozy_tuck_paw: bool,         // true = cakar menganggur melipat manis ke dada saat 1-hand typing
}
```

### Tabel Palet & Corak Eksak **Maru**

| Elemen                                             | Nilai / Hex                                                           | Detail Visual Asli Maru                                                                                  |
| -------------------------------------------------- | --------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| **Proporsi Tubuh**                                 | `body_width = 1.20`, `cheek_fullness = 1.10`, `tail_thickness = 1.18` | Gembul/bulat (_chonky loaf_), pipi lembut penuh, ekor tebal empuk                                        |
| **Bulu Dasar (`body` / `body_shade`)**             | `#8B8376` → `#696258`                                                 | Abu-cokelat taupe hangat (lebih gelap di punggung & sisi bahu, `#9F9688` di pipi atas)                   |
| **Belang Mackerel (`stripes` / `stripes_soft`)**   | `#262422` / `#554F47`                                                 | Belang hitam-charcoal tegas di sisi badan, paha, lengan, dan punggung                                    |
| **Perut (`belly`)**                                | `#D5C1A0` → `#C7B08C`                                                 | Bercak krem-pasir hangat lembut di bagian perut bawah                                                    |
| **Kalung Dada (_Chest Necklaces_)**                | `#282522`                                                             | 1–2 garis gelap melengkung khas melintang di dada atas di bawah dagu                                     |
| **Lengan & Cakar (`legs` / `paws`)**               | `#80786B` → `#4A4640` / `#3E3B36`                                     | Cincin belang gelap di lengan menuju **cakar abu-charcoal gelap tanpa kaus kaki putih**                  |
| **Ekor (`tail` / `tail_tip`)**                     | `#8A8275` + cincin `#262422` → ujung `#1E1D1C`                        | Belang cincin tebal dengan **ujung ekor (22% terakhir) hitam pekat**                                     |
| **Telinga (`ear_outer` / `ear_inner` / lynx tip)** | `#6E6960` / `#D8B2B3` / ujung `#2B2825`                               | Telinga lancip dengan bagian dalam merah muda dusty + sedikit bulu ujung gelap (_lynx tip_)              |
| **Dahi & Pipi**                                    | `#262422`                                                             | Tanda **`M` tegas** di dahi + garis _eyeliner_ menyapu dari sudut luar mata ke pipi                      |
| **Mata (`iris` / rim / pupil)**                    | `#C5C97B` → `#D8DC93` + rim `#242220`                                 | Iris kuning-hijau / olive-chartreuse berbingkai eyeliner gelap; pupil vertikal → boba bulat saat hunting |
| **Moncong, Hidung & Kumis**                        | Muzzle `#EBE6DC`, Hidung `#D28A7C` (rim `#4A3B36`), Kumis `#ECEAE4`   | Pad kumis & dagu putih-krem, hidung segitiga pink-terracotta, 3 kumis putih terang per sisi              |

**Verifikasi Visual Phase 1 (6-Pose Preview Sheet)**: segera setelah `cat-rig`, `cat-character`, dan `cat-renderer` berdiri, kita render lembar uji 6 pose PNG **Maru** (`Idle`, `Typing + Key Glow`, `Mouse + Scroll`, `Hunting Boba Eyes`, `Petting Happy 💛`, `Scruff Drag`) untuk review kemiripan langsung sebelum integrasi penuh OS.

---

## 4. Sistem Koordinat, Rig 2.5D & Handedness Engine (`cat-rig`)

### 4.1 Kanvas Logis `360 × 320` & Proyeksi 2.5D

Pertahankan kompatibilitas matematis 100% dengan [`shared/rig.json`](https://github.com/chanke17/KuroCat/blob/main/shared/rig.json) agar seluruh komunitas skin `.kurocat` langsung pas tanpa distorsi:

```rust
pub const CANVAS_W: f32 = 360.0;
pub const CANVAS_H: f32 = 320.0;
pub const SEAT_ANCHOR: Vec2 = Vec2::new(184.0, 226.0);

pub const YAW_PER_UNIT: f32 = 0.50;       // ±28.65°
pub const PITCH_PER_UNIT: f32 = 0.36;     // ±20.63°
pub const HEAD_SHIFT_PER_YAW: f32 = 7.5;
pub const DOME_RADIUS_X: f32 = 46.0;
pub const DOME_RADIUS_Y: f32 = 40.0;
pub const DOME_DEPTH: f32 = 29.6;
pub const PLANE_DEPTH: f32 = 27.5;

pub fn head_depth(x: f32, y: f32, dome: bool, white_surface: bool) -> f32 {
    if !dome { return PLANE_DEPTH; }
    let r = (1.0 - (x * x) / (DOME_RADIUS_X * DOME_RADIUS_X)
                 - (y * y) / (DOME_RADIUS_Y * DOME_RADIUS_Y)).max(0.0);
    let surface = if white_surface { r * r * (3.0 - 2.0 * r) } else { r.sqrt() };
    DOME_DEPTH * surface
}

pub fn project_head_3d(x: f32, y: f32, z: f32, yaw_rad: f32, pitch_rad: f32) -> Vec2 {
    let (sy, cy) = yaw_rad.sin_cos();
    let x1 = x * cy + z * sy;
    let z1 = -x * sy + z * cy;
    let (sp, cp) = pitch_rad.sin_cos();
    let y2 = y * cp + z1 * sp;
    Vec2::new(x1, y2)
}
```

### 4.2 True Left-Handed Desk Rig (Fitur Kunci dari Video)

Berbeda dari `flipHorizontal` KuroCat (yang membalik seluruh kanvas termasuk orientasi tombol fisik QWERTY), aplikasi Rust memisahkan **`DeskHandedness`** dari **`CanvasFlip`**:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeskHandedness {
    /// Default (video 00:00–00:08 & KuroCat): Kucing menghadap penonton;
    /// mouse di kiri penonton (tangan kanan kucing), keyboard di kanan penonton.
    RightHanded,
    /// Video 00:09 ("Left-handed? switch the mouse to the other side"):
    /// mouse di kanan penonton (tangan kiri kucing), keyboard bergeser ke kiri penonton,
    /// legenda QWERTY tetap berorientasi benar menghadap kucing!
    LeftHanded,
}
```

| Komponen Meja                           | `RightHanded` (Default)                                  | `LeftHanded` (Kidal)                                                                |
| --------------------------------------- | -------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Keyboard Quad (`level = true`)**      | `TL=(109,242), TR=(281,242), BL=(103,287), BR=(287,287)` | `TL=(79,242), TR=(251,242), BL=(73,287), BR=(257,287)` _(bergeser `-30px` ke kiri)_ |
| **Mousepad Center (`MouseBaseCenter`)** | `(72.0, 260.0)`, rotasi `+0.22 rad`                      | `(288.0, 260.0)`, rotasi `-0.22 rad` _(simetris terhadap pusat kanvas `x = 180`)_   |
| **Mouse Arm (Cakar Pemegang Mouse)**    | Viewer-Left Arm (`left_paw`)                             | Viewer-Right Arm (`right_paw`)                                                      |
| **Hind Foot (Tombol ke-3)**             | Sisi kanan bawah (`x = seatX + 26*bw`)                   | Sisi kiri bawah (`x = seatX - 26*bw`)                                               |
| **Seat Anchor (`seatX`)**               | `184.0` (berimbang di tengah keyboard+mouse)             | `176.0` (berimbang di tengah keyboard+mouse)                                        |
| **Orientasi Huruf Keycap**              | QWERTY menghadap kucing (`180°`), **tidak dicerminkan**  | QWERTY menghadap kucing (`180°`), **tidak dicerminkan**                             |

### 4.3 Upgraded 2D Sliding Mousepad & Scroll Wheel Rig (Fitur Kunci dari Video)

Di KuroCat, `mouseOffset` hanya bereaksi kecil terhadap kecepatan (`±5.5 × ±4.5 px`) lalu kembali ke tengah, dan scroll wheel tidak menggerakkan cakar. Untuk merealisasikan video (`00:06–00:08`):

1. **Pemetaan Posisi Kursor 2D → Mousepad**:
   - Monitor aktif tempat kursor berada dinormalisasi menjadi `nx ∈ [0.0, 1.0]` (kiri→kanan layar) dan `ny ∈ [0.0, 1.0]` (atas→bawah layar).
   - Karena meja menghadap kucing (berlawanan sudut pandang penonton), sumbu dipetakan cermin terhadap kucing:
     ```rust
     // Center mouse di mousepad_center; jangkauan slide: ±15px X, ±10px Y
     let mapped_x = (0.5 - nx) * 30.0 * hand_sign; // geser kiri-kanan alami
     let mapped_y = (0.5 - ny) * 20.0;             // maju-mundur di meja
     let vel_kick_x = (mouse_vel.x * 0.0025).clamp(-4.0, 4.0);
     let vel_kick_y = (mouse_vel.y * 0.0025).clamp(-3.0, 3.0);
     mouse_slide.target = Vec2::new(
         (mapped_x + vel_kick_x).clamp(-17.0, 17.0),
         (mapped_y + vel_kick_y).clamp(-11.0, 11.0),
     );
     // Spring halus (k = 160, c = 18) agar meluncur mulus tanpa jitter!
     ```
   - Saat mouse berpindah di mousepad, **target cakar mouse** mengikuti `live_mouse_center + Vec2::new(paw_dx, paw_dy + scroll_paw_offset)` dan **`body_shift_x` + `body_tilt`** ikut condong dinamis ke arah mouse seperti pada `00:05–00:08`!
2. **Fisika Scroll Wheel & Paw Follow**:
   - Setiap tick scroll (`delta_notches`, mis. `±1.0` untuk `±120` Win32 `WHEEL_DELTA`, mendukung smooth precision scroll):
     - `scroll_wheel_phase` bertambah `delta_notches * 0.65` (memutar garis/notch tekstur roda gulir).
     - `scroll_paw_offset.target = (scroll_paw_offset.target - delta_notches * 3.8).clamp(-5.5, 5.5)` (kembali ke `0.0` setelah `0.18s` tanpa scroll, spring `k = 320, c = 20`) → cakar secara kasat mata menggesek naik-turun di atas mouse mengikuti arah scroll!
     - `scroll_glow = 1.0` (meluruh `-4.5/s`) → roda gulir menyala terang saat digulir.
     - Memicu **opsional** efek suara `ScrollTick` lembut dan menyegarkan `last_mouse_move_time`.

---

## 5. Mesin Fisika, State Machine & Limb Allocation (`cat-physics`)

### 5.1 Integrator Pegas & Substepping

Gunakan struktur `Spring1D` dan `Spring2D` dengan _equilibrium snapping_ (dari `CatPhysics.swift`) + _substepping_ `max 4` langkah saat `dt > 1/28s`:

```rust
#[derive(Debug, Clone, Copy)]
pub struct Spring1D {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
}

impl Spring1D {
    pub fn step(&mut self, dt: f32, stiffness: f32, damping: f32) -> bool {
        if self.value == self.target && self.velocity == 0.0 { return false; }
        let accel = (self.target - self.value) * stiffness - self.velocity * damping;
        self.velocity += accel * dt;
        self.value += self.velocity * dt;
        if (self.target - self.value).abs() < 1e-5 && self.velocity.abs() < 1e-4 {
            self.value = self.target;
            self.velocity = 0.0;
        }
        true
    }
}
```

### 5.2 Tabel Lengkap Konstanta Pegas (Tervalidasi dari KuroCat + Ekstensi Video)

| Variabel Pegas                                     |             `k` (Stiffness) |                `c` (Damping) | Fungsi & Formula Target                                                                                            |
| -------------------------------------------------- | --------------------------: | ---------------------------: | ------------------------------------------------------------------------------------------------------------------ |
| `head_yaw`, `head_pitch`                           |              `88 + 75*hunt` |            `14.5 + 4.5*hunt` | Pelacakan kursor/ketikan/gamepad; `pitch` + `music_nod`; tidur → `0` / `0.45*sleep`                                |
| `head_tilt`                                        |                       `130` |                         `16` | Kemiringan kepala ke sisi tombol/elusan/musik (`±0.18 rad`), kick `±1.4` saat keyDown                              |
| `head_offset_y`                                    |                       `180` |                         `19` | Turun `+3.5` saat mengetik, `+10.5*hunt` saat mengendap, `-10*scruff`, kick `+18` pet / `+78` drop                 |
| `eye_gaze` (`2D`)                                  |             `210 + 80*hunt` |                         `21` | `{look_x * 0.88, look_y * 0.85}` (mendahului putaran kepala agar terasa hidup)                                     |
| `pupil_scale`                                      |                       `150` |                         `18` | `1.16` keyDown, `1.12` click, `1.24` hind-foot, kembali `1.0` setelah `0.45s`                                      |
| `ear_fold` / `ear_twitch`                          |               `120` / `320` |                  `16` / `16` | Lipat telinga saat elus (`+0.7`), marah (`+0.45`), pusing (`+0.35`), tegak saat buru (`-0.18`); twitch kick `±3.8` |
| `body_shift_x` / `body_tilt`                       |               `140` / `140` |                  `18` / `18` | Condong ke mouse (`-12` atau `+12` kidal) & rata-rata posisi cakar ketik (`[-16, 16]` / `[-0.12, 0.12]`)           |
| `body_squash`                                      |                       `280` |                         `18` | `1.0 - 0.11*hunt + 0.16*scruff`, kick `-1.3` saat keyDown, `-2.4` saat mendarat dari drag                          |
| `left_paw`, `right_paw` (`2D`)                     |                       `360` |                         `24` | Cakar depan ke tombol / mouse / tuck-chest; kick `vy -= 180` saat keyDown, `vy += 120` saat click                  |
| `tuck_paw_blend` _(NEW)_                           |                       `220` |                         `20` | `0..1`: melengkungkan cakar yang menganggur manis di depan dada saat 1 tangan mengetik (gaya video `00:01–00:03`)  |
| `hind_foot` / `hind_foot_active`                   |               `320` / `260` |                  `22` / `22` | Tombol ke-3 (NKRO Easter Egg)                                                                                      |
| `tail_tip` / `tail_typing`                         |               `280` / `180` |                  `26` / `24` | Tombol ke-4 (NKRO Easter Egg) + pantulan `18 rad/s`                                                                |
| `tail_flick` / `tail_curl` / `tail_agility`        |        `150` / `135` / `40` |         `12` / `10.5` / `10` | Menghindar saat kursor mendekati ekor (`< 24px`), hold `0.30s`                                                     |
| `mouse_slide` (`2D`) _(UPGRADED)_                  |                       `160` |                         `18` | Meluncur 2D pada zona mousepad (`±17 × ±11 px`) mengikuti posisi layar + velocity anticipation                     |
| `mouse_press_l/r/m`                                |                       `400` |                         `24` | Target `1.0` saat ditekan (jump min `0.35`), `0.0` saat dilepas                                                    |
| `scroll_paw_offset` _(NEW)_                        |                       `320` |                         `20` | Pergeseran vertikal `±5.5px` cakar di atas mouse mengikuti arah scroll wheel                                       |
| `hunt` / `anger` / `dizzy` / `lie`                 |   `85` / `70` / `75` / `55` |    `16` / `14` / `14` / `14` | Intensitas state perilaku utama `[0..1]`                                                                           |
| `scruff_drag` / `swing` / `swing_y` / `tail_swing` | `190` / `92` / `108` / `58` | `17` / `7.4` / `8.4` / `5.2` | Fisika pendulum _underdamped_ saat diangkat tengkuknya (_long-cat_)                                                |
| `marquee_boost`                                    |                        `90` |                         `20` | Mempercepat sapuan RGB keyboard `0.42 → 0.82 Hz` seiring 3–7 tombol ditahan                                        |

### 5.3 Behavioral State Machine & Prioritas Override

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Typing: KeyDown (any)
    Idle --> Mousing: MouseMove / Click / Scroll
    Typing --> Combo: Mouse Active + KeyDown
    Mousing --> Combo: KeyDown while Mousing
    Mousing --> Hunting: MouseSpeed > 1500 px/s (or AlwaysHunt)
    Hunting --> DizzyCollapse: Continuous Hunt >= 10s (Warning @ 6.8s)
    Typing --> AngerBurst: KPM >= 260 for 3.2s (Cooldown 24-32s)
    Idle --> Petting: Head Stroke > 1.2px
    Petting --> Idle: Stroke idle > 0.28s (Hearts + Happy Eyes)
    Idle --> Yawning: Idle > 42s
    Yawning --> Sleeping: Idle > 45s -> Lie @ 65%..95%
    Sleeping --> Idle: Any Key/Mouse/Gamepad/Pet

    state "High-Priority Overrides" as OVR {
        PasswordPrivacy: Eyes Closed 100%, Suppress Keys/Sound/Stats
        ScruffDrag: Long-Cat Pendulum Carry (0.74x Desk)
        GamepadMode: Floating Controller + 3-Coil Tail
        MusicOverlay: Additive Headphones + 112 BPM Head Nod
    }
```

#### Aturan Kunci State Machine:

1. **Password Focus (Prioritas Privasi Tertinggi)**: Saat kolom password aktif, paksa `eye_closure = 1.0`, tampilkan garis mata tertutup rapat, hapus `floating_keycaps` & `key_glow`, kosongkan `active_keys` di renderer, blokir suara keyboard, dan hentikan inkremen `today_keys`/`KPM`.
2. **Limb Assignment & Tuck-Paw Pose**:
   - Tombol dipartisi ke tangan kiri/kanan sesuai `DeskHandedness` (mencegah lengan bersilangan saat WASD + Mouse).
   - **Tuck-Paw Pose (dari Video)**: Pada mode estetika Cozy (bisa di-toggle), ketika tepat 1 tangan sedang mengetik dan mouse tidak aktif (`!mouse_recent`), tangan satunya mengangkat cakarnya sedikit melengkung di depan dada (`tuck_paw_blend → 1.0`), memberikan siluet ekspresif persis seperti video `00:01–00:03`.
   - **3+ Keys NKRO**: Saat 2 tombol di sisi sama & mouse tidak aktif → _cross-side borrow_; tombol ke-3 → **kaki belakang** (`foot_easter_egg`); tombol ke-4 → **ekor** (`tail_easter_egg`).
   - **Quick-tap linger**: Ketukan ultra-cepat tetap terlihat minimal `0.14s` (`tap_hold_window`).
3. **Cozy Affective Feedback (Hearts `💛` ala Video)**:
   - Saat dielus (`pet_head > 0.45`), selain _shimmer stars_, spawn **partikel hati kuning pastel (`💛`)** lembut yang naik ke atas kepala (`vy = -22`, sinusoidal sway, durasi `1.2s`).
   - Opsi _Cozy Appreciation_: saat berhenti mengetik setelah sesi panjang atau mencapai kelipatan milestone (mis. tiap 500 ketikan, bisa dimatikan), kucing memejamkan mata tersenyum singkat (`1.6s`) dengan 2 hati `💛` melayang seperti adegan penutup video (`00:12`).
4. **Hunting, Dizzy, Anger, Sleep, Music & Scruff Drag**:
   - Pertahankan seluruh threshold teruji dari KuroCat: Hunting `> 1500 px/s`, Pre-dizzy `6.8s`, Full dizzy `10.0s` (`6.0s` jatuh `-83.7°`), Anger `>= 260 KPM` selama `3.2s` (`4.2s` burst, `2.6×` lebih cepat reda saat dielus), Yawn `42s` (`2.35s`), Sleep `45s..80s`, Music `0.8s` sustain / `1.8s` grace (`musicPhase += 5.86*dt`), dan Scruff Drag pendulum membawa meja (`0.74×`). _(Animasi Skin Swap tidak diperlukan karena hanya 1 karakter kucing.)_

---

## 6. Pipeline Rendering Prosedural 2.5D (`cat-renderer` dengan `tiny-skia`)

### 6.1 Urutan Layer (Z-Order) — Seated Mode

1. **Periferal Meja — Pointer** (kecuali saat `GamepadMode` aktif):
   - Prioritas: Pen Tablet (+ Parked Stylus) → Trackpad (macOS) → **Sliding 2D Mouse** (bayangan → bodi → **highlight tombol L/R independen** → garis pemisah tombol → **scroll wheel dengan glow & animasi notch** → outline).
2. **65% Mechanical Keyboard**:
   - Bayangan chassis → slab dasar (`depth = 6.0px`) → deck atas → _(opsional)_ **RGB Marquee Comet** (gradient 24-stop + lampu kepala putih + bloom) → 65% keycaps 3D (`skirt` gelap + `top` inset + `1.44px` sink saat ditekan + garis highlight belakang `0.55px`) → **Per-Key Solid Emissive Glow** (blending ke `desk_theme.key_glow` sesuai gaya video + radial halo lembut) → _(jika `show_keycap_legends == true`)_ **Huruf QWERTY berorientasi 180° menghadap kucing** (Enter sebagai panah vektor L, `space` bergeser agar tidak tertutup cakar).
3. **Pass 1 — Unified White Sticker Outline** (opsional, lebar `3.6px` di belakang seluruh bentuk agar rapi di desktop gelap).
4. **Ekor Belakang** (atau pangkal `[0..splitT]` bila ekor melingkar ke depan saat tidur/4-key typing).
5. **Telinga 3D Kiri & Kanan** (proyeksi 3-titik `project_head_3d` + `ear_inner` + corak telinga dari `CatCharacterSpec`).
6. **Siluet Terpadu Kepala + Badan (`Unified Silhouette`)**:
   - Base fill / `body_shade` → `head_base` (clip atas rahang) → `body` `coat_regions` & `coat_marks` (clip bawah rahang) → `head` `coat_regions` & `coat_marks` (clip atas rahang, diproyeksikan 3D ke permukaan `dome`) → `outline` siluet hangat → **cakar belakang duduk** (cakar bawah + `paw_pads`, atau 4 cakar penuh pada pose idle Cozy).
7. **Kaki Belakang Ketik (`HindFoot`)** (jika `hind_foot_active > 0.03`).
8. **Lengan & Cakar Depan (`FrontPaws`)**:
   - Idle legs (`draw_idle_front_leg` dengan **shoulder alpha fade `0.04 → 0.32`** + corak lengan custom + **paw sock fade `0.58 → 0.78`**), ATAU Tuck-paw di dada, ATAU Active IK Arm (`draw_limb` 14-segmen Bézier + belly-to-leg fade + corak lengan custom + **smooth paw sock `0.70 → 0.86`**).
   - _(Jika Pen Tablet aktif & stylus dipegang)_: `draw_held_stylus` di atas cakar.
9. **Fitur Wajah (`HeadFeatures`)**:
   - **Mata 2.5D** (tanpa butuh hack supersampling 80×80 karena `tiny-skia` memakai _antialiased clip mask_!): prioritas Dizzy Spiral (`@ @`) → Happy Closed / Password (`— —`) → Light-fur Sleep Arc → Blissful Half-Squint → Open Eye (iris gradasi sesuai foto asli, pupil slit→boba morph, specular catchlights, tirai kelopak atas, V-brow marah).
   - Hidung & mulut (opsional sesuai foto & gaya cozy), mulut menguap (`yawn > 0.03`), kumis 3D (3 helai/sisi), urat marah (`anger > 0.25`).
10. **Headphone Musik 2.5D + Not Balok Melayang** (`music_intensity > 0.01`).
11. **Ekor Depan** (`tail_in_front`).
12. **Bintang Pusing Berputar** (tegak di luar rotasi jatuh dizzy).
13. **Floating Keycap & Mouse Pills**:
    - Tombol keyboard (`3`, `2`, `E`, `space`, `B`) dengan bevel 3D bawah `2.5px`, animasi _pop overshoot_ (`0.72 → 1.10 → 1.00`), kapasitas maks 16, durasi `1.25s`, dan mode _hold_ tetap menyala selama tombol ditahan.
    - Opsional indikator klik mouse (`Left` / `Right` pill bergaya video `00:05–00:07`, bisa diaktifkan/dimatikan di Settings).
14. **Partikel**: **Hati Kuning (`💛`)**, Bintang Shimmer, dan `z` Tidur.
15. **Edit-Mode Resize & Rotate Overlay** (di ruang unflipped/unrotated).

_(Z-order **Scruff-Drag Mode** dan **Gamepad Mode** mengikuti urutan presisi KuroCat di §2.2, termasuk mempertahankan headphone saat diangkat dan menyamakan rendering lengan depan `draw_drag_limb` dengan duduk.)_

### 6.2 Live "Recolor Everything" Studio (Periferal Meja)

Pengguna dapat mengganti warna seluruh perangkat meja secara real-time langsung dari Settings seperti di video (`00:10`):

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeskTheme {
    pub name: String,
    pub kb_base: Rgba8,          // Casing bawah/sisi keyboard (mis. dark charcoal / mint green / navy)
    pub kb_deck: Rgba8,          // Pelat atas keyboard
    pub key_fill: Rgba8,         // Warna tombol reguler
    pub key_border: Rgba8,       // Garis/skirt tombol
    pub key_accent: Rgba8,       // Tombol aksen (Esc, Enter, dll.)
    pub mouse_body: Rgba8,       // Bodi mouse
    pub mouse_border: Rgba8,     // Outline mouse
    pub scroll_wheel: Rgba8,     // Warna roda gulir default
    // Ekstensi Video ("Recolor everything — keyboard, key glow, mouse")
    pub key_press_glow: Rgba8,   // Warna nyala tombol saat ditekan (mis. hijau terang #58D66C)
    pub mouse_click_glow: Rgba8, // Warna nyala klik kiri/kanan mouse (mis. oranye #F5A623)
    pub scroll_glow: Rgba8,      // Warna nyala roda gulir saat di-scroll
    pub show_keycap_legends: bool, // 1-switch toggle di Settings
    pub dark_legend_text: Option<bool>, // None = otomatis dari luminance key_fill >= 0.45
}
```

- **Preset Bawaan**: `Cozy Cream & Lime` (video default), `Pastel Mint` (video `00:10`), `Midnight Navy` (video `00:11`), `KuroCat Classic Milk`, `Midnight Hacker`, `Retro Cream`, ditambah slot **Custom** yang langsung tersimpan ke `config.toml`.

### 6.3 Strategi Caching & Adaptive FPS (Target 0% Idle CPU)

Karena karakter kucing murni vektor prosedural (tanpa `partTextures` PNG atau `airbrush` 1024-mark acak dari luar), caching jadi jauh lebih ringan dan deterministik:

1. **Caches di `cat-renderer`**:
   - `static_keyboard_cache`: `Pixmap` chassis + keycap diam + opsional legenda, hanya di-rebuild saat `(desk_theme, handedness, show_legends, level_kb, scale)` berubah → **frame mengetik hanya menggambar ulang tombol yang sedang aktif/glowing + marquee!**
   - `static_mouse_base_cache` _(opsional)_: bodi mouse dasar di-cache per `(desk_theme, scale)`.
   - `sleeping_cat_layer`: saat `sleepiness >= 0.95` dan marquee aktif, cache siluet kucing tidur sehingga frame hanya mem-blit kucing + menggambar marquee keyboard.
   - _(Jika pola bulu kucing asli dari foto ternyata punya tekstur lembut / banyak guratan halus, kita tetap bisa mengaktifkan `baked_coat_cache` ringan yang dikuantisasi per `1/16` yaw/pitch.)_
2. **Adaptive Frame Pacing**:
   - **60 Hz (`16.67 ms`)**: ada tombol/mouse/gamepad ditekan, scroll aktif, `< 1.5s` sejak input terakhir, dragging/editing, petting, hunting, dizzy, atau partikel aktif.
   - **30 Hz (`33.33 ms`)**: musik sedang diputar (`music_intensity > 0.01`).
   - **20 Hz (`50 ms`)**: diam terjaga (bernapas & kibas ekor lembut).
   - **10 Hz (`100 ms`)**: mengantuk / tertidur (`sleepiness > 0.5`).
   - **4 Hz (`250 ms`)**: tersembunyi atau tertutup aplikasi fullscreen.
   - **Pose Dirty-Skip**: kuantisasi seluruh pose ke struct `RenderedPoseKey` (`PartialEq`); jika identik dengan frame terakhir dan tidak ada `force_redraw`, lewati seluruh rasterisasi `tiny-skia` dan presentasi jendela!

---

## 7. Integrasi OS, Input Engine, Privasi & Streaming (`cat-platform`)

### 7.1 Input Capture per OS & Deduplikasi (`cat-input-state`)

- **Windows (3-Layer Anti-Miss + Anti-Duplicate)**:
  1. **Raw Input (`RIDEV_INPUTSINK | RIDEV_DEVNOTIFY`)**: Keyboard (`0x01/0x06`), Mouse (`0x01/0x02` termasuk **`RI_MOUSE_WHEEL`** & `RI_MOUSE_HWHEEL`), Pen (`0x0D/0x02`), Gamepad HID (`0x01/0x04,0x05`). Buffer stack `#[repr(C, align(8))] [u8; 256]` (zero heap alloc di 8000 Hz!). Hormati `Scancode Map` kernel & `SM_SWAPBUTTON`.
  2. **Thread `WH_KEYBOARD_LL` (`THREAD_PRIORITY_ABOVE_NORMAL`)**: menahan event `40 ms` agar Raw Input menang lebih dulu; menangani game/cloud-desktop yang memblokir Raw Input.
  3. **Polling `GetAsyncKeyState` sadar `HKL`**: membaca `GetKeyboardLayout` thread foreground + `MapVirtualKeyExW(MAPVK_VSC_TO_VK_EX)` untuk scan `0x01..0x35` (aman di Colemak/Dvorak/AZERTY!).
  4. **Deduplikasi (`KeyboardState<PhysicalKey>`)**: pelacakan per-`hDevice`, normalisasi scan E0/E1 (`(scan & 0xff) | (e1 ? 0xe100 : e0 ? 0xe000 : 0)`), korelasi lintas-sumber `±30 ms` tick, guard `80 ms` agar async tidak menghidupkan tombol yang baru dilepas, perbaikan tombol nyangkut setelah `200 ms`, dan auto-recovery setiap `5 s`.
  5. **UIPI Detection**: cek `TokenElevation` proses foreground; bila game berjalan sebagai Administrator, tampilkan peringatan tray + opsi relaunch elevated (`runas`).
- **macOS Apple Silicon (`aarch64-apple-darwin`)**:
  - Satu `IOHIDManager` persisten (mencegah kebocoran handle Karabiner-Elements; terima `openResult != kIOReturnNotPermitted`) + listen-only `CGEventTap` (tangkap juga `scrollWheel` precision delta, filter auto-repeat & sintetik IME) + `reconcileStuckKeys()` tiap `160 ms` + deteksi **Built-in / Magic Trackpad** vs Standalone Mouse via `LocationID` tanpa `IOHIDManagerOpen`.
  - Presentasi pixel `tiny-skia` via `CGImage` → `CALayer.contents` di Apple Silicon Unified Memory (super cepat dengan NEON SIMD pada layar Retina `@2x`).

### 7.2 Windowing Transparan, Click-Through, DPI & OBS Streaming

- **Windows (`x86_64`)**:
  - **Mode Normal (`obs = 0`)**: `WS_POPUP`, `WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`. Presentasi via `CreateDIBSection` (top-down 32bpp premultiplied BGRA) + `UpdateLayeredWindow(..., ULW_ALPHA)`.
  - **Hit-Testing Geometris**: hitung `CatHitZone` di ruang kanvas (membalikkan rotasi, `fitScale`, flip) tiap tick; set `WS_EX_TRANSPARENT` otomatis saat kursor di area kosong transparan.
  - **4 Jalur Unlock Full Click-Through**: tahan `Alt` (tunda context menu `50 ms` pasca-lepas `Alt` + telan `SC_KEYMENU`), hotkey global `Ctrl+Alt+Shift+P`, klik ikon System Tray, atau luncurkan ulang exe kedua (Named Mutex mengirim sinyal wake).
  - **Per-Monitor DPI v2 (`WM_DPICHANGED`)**: JANGAN membaca ulang `config.pos_x/pos_y` saat drag menyeberangi monitor beda DPI! Hanya hitung ulang bingkai non-client jika di mode Green Screen.
  - **Anti-Starvation Loop**: `MsgWaitForMultipleObjectsEx` + batas drain `PeekMessageW` maksimal **`10 ms`** per iterasi agar mouse gaming 8000 Hz tidak membekukan render!
  - **OBS Capture**:
    - _Transparent (`obs = 1`)_: hapus `WS_EX_TOOLWINDOW` agar terdeteksi Windows Graphics Capture (WGC); opsi _Hide on Desktop_ memindahkan jendela ke pojok off-screen `HWND_BOTTOM` sambil mengunci posisi gaze ke koordinat asli.
    - _Green Screen (`obs = 2`)_: **hancurkan dan buat ulang HWND non-layered** (`WS_OVERLAPPEDWINDOW & ~(WS_MAXIMIZEBOX | WS_THICKFRAME)` + `WS_EX_APPWINDOW`), isi `#00FF00`, presentasi via `WM_PAINT` `BitBlt` + `WM_PRINTCLIENT`, matikan marquee & click-through (solusi teruji untuk OBS & Bilibili Live!).
- **macOS Apple Silicon (`aarch64`)**:
  - `NSPanel` (`[.borderless, .nonactivatingPanel]`, `isOpaque = false`, `backgroundColor = .clear`, `sharingType = .readOnly`, `LSUIElement = true` tanpa ikon Dock).
  - Window level: `CGWindowLevelForKey(.popUpMenuWindow)` (level 101) + `[.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]` untuk overlay di atas fullscreen Space; _modal alert yielding_ saat membuka jendela Settings/dialog.
  - Unlock Full Click-Through via tahan **`⌥ Option`** atau ikon Menu Bar; OBS Green Screen via `isOpaque = true` + `#00FF00` background; OBS Hide Desktop via level `.desktopIconWindow - 1`.

### 7.3 Privasi Kolom Password & Deteksi Musik

- **Password Privacy**:
  - **Windows**: cek cepat `GetGUIThreadInfo` (`ES_PASSWORD`) + worker thread MTA `IUIAutomation` (`CurrentIsPassword`, timeout `200 ms`, poll `140 ms`, verifikasi `foreground == GetForegroundWindow()`).
  - **macOS**: `IsSecureEventInputEnabled()` + `AXSecureTextFieldSubrole` (`40 ms` timeout, throttle `50 ms` pada stats / `150 ms` pada render).
- **Now-Playing Music Detection**:
  - **Windows**: WinRT SMTC (`GlobalSystemMediaTransportControlsSessionManager`, non-blocking async) + verifikasi puncak volume WASAPI (`IAudioMeterInformation::GetPeakValue > 0.0001`, kecualikan PID sendiri & suara sistem) + fallback `music-players.json` (`0.8s` sustain / `1.8s` grace).
  - **macOS**: `mediaremote-adapter` / Now Playing (`playing && playbackRate > 0`) + **CoreAudio Process Object API (`prs#`/`piro`, macOS 14.2+, zero permission dialog)** fallback dengan daftar bundle ID `music-players.json` (`0.8s` sustain / `1.8s` grace).

---

## 8. Sintesis Audio Prosedural Real-Time (`cat-audio`)

100% kode Rust tanpa file `.wav`/`.ogg` — hemat ukuran biner dan respons latensi < 10 ms:

1. **Mechanical Switch Synthesizer (48 kHz, 6 varian per `down/up × normal/wide`)**:
   - Port eksak model _damped modal cavity resonance_ + _micro-impact_ (`0.3–0.8 ms`) dari [`shared/KeySound.hpp`](https://github.com/chanke17/KuroCat/blob/main/shared/KeySound.hpp):
     - **`Linear` (Red)**: `190 / 420 / 900 Hz` thud hangat lembut.
     - **`Tactile` (Brown)**: dua tahap — bump kayu `720 / 1250 Hz` di `t=0`, bottom-out `310 / 950 Hz` di `t=6 ms`.
     - **`Clicky` (Blue)**: klik metalik renyah `2900 / 4700 Hz` di `t=0`, bottom-out `260 / 760 Hz` di `t=8 ms`.
     - **`Mahjong`**: resonansi PBT/POM bulat `780 / 320 / 1450 Hz` dengan noise mendekati nol.
   - Stabilizer (`Space`, `Enter`, `Shift`, `Backspace`, `CapsLock`): `pitch *= 0.88`, durasi `85 ms`.
   - Ceiling-only gain (`0.36` down / `0.18` up) + fade-out `4 ms`, tidak pernah mengulang varian yang sama dua kali berturut-turut.
2. **Mouse & Scroll Synthesizer _(Ekstensi Baru untuk Video)_** (opsional di Settings, default Off):
   - **`MouseClick`**: mikro-switch Omron/Kailh super singkat (`duration = 32 ms`, mode `3400 Hz` τ=`1.2 ms` + `680 Hz` τ=`4 ms`, release `0.55×` sedikit lebih tinggi `1.12×` pitch).
   - **`ScrollTick`**: detent roda gulir sangat halus (`duration = 18 ms`, mode `1450 Hz` + `520 Hz`, ceiling rendah `0.16`, rate-limited minimal `22 ms` antar tick agar free-scroll tidak berisik).
3. **Cat Purr Synthesizer (`PurrSynth`)**:
   - Siklus napas asimetris `2.45s` (inhale `0..0.46` @ `26.2 Hz`, jeda `0.46..0.52`, exhale `0.52..0.95` @ `23.6 Hz`) + LFO `0.37 Hz` + 2-stage low-pass/high-pass noise tenggorokan lembut.
   - Mode: `Off` / `PetOrSleep` (default, 55% volume, kurva perseptual `v²`) / `Ambient`.
   - **Hard Veto**: langsung fade-out ke `0.0` saat `anger > 0.08`, `dizzy > 0.08`, atau jendela disembunyikan.
4. **Arsitektur Audio Thread**:
   - Komunikasi via **lock-free SPSC ring buffer (`rtrb`)** (event trigger suara + atomic target purr) — zero mutex contention di real-time audio callback.
   - Polyphony maks 24 suara + soft limiter `x.tanh()`.
   - **Idle Device Auto-Release**: bila `voices.is_empty() && !purr.is_active()` selama `1.5–2.0 detik` berturut-turut, tutup stream `cpal` sepenuhnya agar tidak menahan perangkat audio/headset Bluetooth; buka kembali secara malas (_lazy open_) saat ada input berikutnya dengan backoff `500–1500 ms` bila perangkat sibuk.

---

## 9. Keamanan, Persistensi & 11 Red-Line Invariants

### 9.1 Persistensi & Keamanan

- **Config & Stats**: simpan di direktori standar OS (`directories::ProjectDirs` → `%APPDATA%\RustCat\` di Windows & `~/Library/Application Support/RustCat/` di macOS):
  - `config.toml`: semua preferensi, `DeskHandedness`, `DeskTheme` kustom (hasil Live Recolor Studio), posisi per-monitor, skala, rotasi, bahasa (`id` / `en`).
  - `stats.toml`: `stats_day` (`YYYY-MM-DD`), `today_keys` (reset otomatis saat pergantian tengah malam), `total_pet_sessions` (kumulatif). Flush atomic tiap 10 ketikan & saat exit.
- **Privasi Absolut**: 0 pencatatan karakter ketikan ke disk/jaringan; seluruh pemrosesan tombol hidup hanya di RAM lokal.
- **Verified Auto-Updater (Opsional)**: hanya memercayai digest `"sha256:<hex>"` dari GitHub Releases API, URL unduhan dirakit dari template konstan + tag versi tervalidasi (`^[0-9.]+$`), komparasi digest _constant-time_ (`subtle`), tanpa eskalasi UAC/admin paksa.

### 9.2 10 Product & Engineering Red-Lines (Pelajaran Kritis dari KuroCat `PRODUCT_PROGRESS.md`)

> Daftar aturan keras berikut **wajib dijaga sejak baris kode pertama** agar tidak mengulang bug regresi berat yang pernah dialami KuroCat:

1. **Konsistensi Visual Lengan Depan**: Lengan duduk (`draw_idle_front_leg`), lengan terangkat (`draw_limb`), dan lengan saat diangkat (`draw_drag_limb`) WAJIB berbagi urutan layer identik: shoulder alpha fade (`0.04 → 0.32`) → corak lengan karakter → smooth paw-sock fade (`0.70 → 0.86`). Jangan pernah memakai batas potong keras (_hard seam_).
2. **Drag di Tempat + Pertahankan Headphone**: Menyeret jendela harus selalu _in-place_ dari titik klik (jangan melompatkan tengkuk kucing ke kursor), menggunakan pose _front-facing long-cat_, dan tetap menggambar headphone musik yang menempel di `head_center`.
3. **Static Keyboard & Sleeping Layer Caching**: Chassis keyboard + keycap diam + legenda WAJIB di-cache ke `Pixmap` (rebuild hanya saat tema/legends/handedness/skala berubah), bukan di-raster ulang penuh 60× per detik.
4. **Hindari Starvation Mouse 8000 Hz**: Di Windows, batasi loop `PeekMessageW` maksimal `10 ms` per frame sebelum mengecek jadwal render.
5. **Lindungi Drag Lintas-DPI (`WM_DPICHANGED`)**: Jangan pernah memanggil reload posisi tersimpan saat `WM_DPICHANGED` diterima di tengah drag monitor.
6. **OBS Green Screen Wajib HWND Baru**: Jangan sekadar mencopot `WS_EX_LAYERED` in-place; buat ulang HWND native non-layered dengan `WM_PAINT` + `WM_PRINTCLIENT`.
7. **Hormati Layout Non-QWERTY & Scancode Map**: Jangan memetakan ulang `Scancode Map` dua kali; di fallback `GetAsyncKeyState`, selalu pakai `HKL` thread foreground agar Colemak/Dvorak tidak memicu tombol ganda atau putus tahan.
8. **Zero Sound Burst saat Stuck-Key Reset**: Reset tombol nyangkut / lock screen / ganti sesi tidak boleh memicu suara `on_key_up`.
9. **Password Privacy Guard**: Verifikasi ulang `GetForegroundWindow()` pada UIA Windows dan jalankan `IsSecureEventInputEnabled()` + throttle `50 ms` pada macOS agar karakter password tidak pernah bocor ke badge/stats/suara.
10. **Idle Audio Release & Clamping Startup**: Selalu lepas perangkat audio setelah 1.5–2.0s sunyi (dengan backoff retry, tanpa permanent mute latch), dan selalu clamp koordinat tersimpan ke dalam _work area_ monitor terdekat saat startup (hindari bug hilang di luar layar seperti Edge-Peek v1.7.2).

---

## 10. Roadmap Implementasi Bertahap & Target Verifikasi

### Phase 1 — Rust Core Foundation & Desain Kucing dari Foto (Minggu 1)

- Inisialisasi Cargo workspace (`cat-rig`, `cat-character`, `cat-renderer`, `cat-app-win`).
- Implementasi `cat-rig` (`rig.json`, proyeksi 2.5D dome/plane, `DeskHandedness` Right/Left-handed, jaw-line clip).
- **Ekstraksi & Implementasi `cat-character` dari foto kucing asli pengguna** (palet bulu, pola wajah/badan/telinga/ekor, warna mata, kaus kaki cakar, proporsi tubuh).
- Implementasi `cat-renderer` dengan `tiny-skia`: 65% mechanical keyboard (3D keycaps, solid emissive glow, 1-switch legends), 2D sliding mouse (L/R split highlight + scroll wheel), dan karakter kucing custom.
- **Verifikasi**: `cargo test` golden test terhadap [`tests/rig/golden.tsv`](https://github.com/chanke17/KuroCat/blob/main/tests/rig/golden.tsv) (error `< 1e-4`), plus **render 6-Pose Preview Sheet PNG** untuk review kemiripan visual langsung dengan foto kucing pengguna!

### Phase 2 — Windows Transparent Overlay & 3-Layer Global Input (Minggu 2)

- Implementasi `cat-platform-win`: `WS_EX_LAYERED` + `UpdateLayeredWindow` premultiplied BGRA DIB, geometric click-through, `Alt` / `Ctrl+Alt+Shift+P` unlock, tray icon, `WM_DPICHANGED` guard, anti-starvation loop 10 ms.
- Implementasi `cat-input-state` + Windows 3-layer input (Raw Input + `WH_KEYBOARD_LL` + `HKL` Async + **`RI_MOUSE_WHEEL`** + 2D screen cursor mapping).
- **Verifikasi**: Unit test `input_dedupe.rs` (30 ms correlation, 40 ms hook delay, 80 ms guard, Colemak, unplug device); uji manual mengetik + hold `space` + klik L/R + scroll + geser mouse di dalam game borderless fullscreen.

### Phase 3 — Full Physics, Emotions & Interactive Polish (Minggu 3)

- Implementasi `cat-physics`: seluruh spring orde-2, 4-limb NKRO (hind paw + tail) + **Tuck-Paw Pose**, **Scroll Wheel paw-scrub**, Hunting (boba eyes + Always Hunt), Dizzy, Anger, Petting (+ **Heart Particles `💛`**), Yawn/Sleep, Scruff Drag (long-cat), Floating Keycap + `Left`/`Right` pills, RGB Marquee, Adaptive FPS (`60/30/20/10/4 Hz` + dirty-skip), KPM & Daily Stats.
- **Verifikasi**: Profil CPU idle (< 0.2%), RAM (≤ 15 MB), frame render time (≤ 2.5 ms @ 2× DPI).

### Phase 4 — Windows Live "Recolor Everything" Studio & Audio DSP (Minggu 4)

- Implementasi `cat-ui-win` (`egui` on-demand): Settings tabbed UI, **Live Recolor Studio** (color pickers untuk keyboard, key glow, mouse, scroll, preset cepat tersimpan di `config.toml`), 1-click toggle **Legends** & **Left-Handed**.
- Implementasi `cat-audio`: 4 switch mekanikal + Mouse Click + Scroll Tick + `PurrSynth` via `cpal` + `rtrb` + 1.5s idle release.
- **Verifikasi**: Uji audio tanpa glitch saat mengetik cepat & release device otomatis saat diam.

### Phase 5 — Windows Privacy, Music, Streaming OBS & Peripherals (Minggu 5)

- Password-box auto-close eyes (Windows `ES_PASSWORD` + UIA MTA thread).
- Music Headphones (Windows SMTC + WASAPI peak + `music-players.json`).
- OBS Transparent (`obs=1`) & Non-Layered Green Screen HWND (`obs=2`).
- Pen Tablet (ink trail + stylus) & Gamepad Mode (XInput + HID + 3-coil tail).
- _(Opsional)_ Verified SHA-256 Auto-Updater (`cat-updater`).

### Phase 6 — macOS Apple Silicon (`aarch64`) Thin Swift + SwiftUI Shell (Setelah Windows Stabil)

- Tambah crate `cat-ffi` (`staticlib` `.a` + header C via `cbindgen`) yang mengekspos `cat-rig`, `cat-character`, `cat-input-state`, `cat-physics`, `cat-renderer`, dan `cat-audio` (API C tipis ~15 fungsi).
- Bangun shell native `macos/` dengan **Swift + SwiftUI**: `NSPanel` overlay + `CALayer.contents` (menerima buffer RGBA langsung dari Rust `tiny-skia`), `IOHIDManager` persisten + `CGEventTap` (termasuk `scrollWheel`), **Trackpad Mode** (`LocationID`), `IsSecureEventInputEnabled` + AX password focus, NowPlaying/CoreAudio music headphones, `GameController`, serta jendela **SwiftUI Settings + `ColorPicker`** native Apple! Packaging `.app` / `.dmg` khusus `aarch64-apple-darwin`.

### Target Metrik Kualitas Rilis

| Metrik                                                                | Target                                                      |
| --------------------------------------------------------------------- | ----------------------------------------------------------- |
| Ukuran binary release (Windows x64 & macOS `aarch64`, stripped + LTO) | **≤ 3 MB** (single binary, tanpa DLL/framework eksternal)   |
| Konsumsi RAM (idle / saat Settings tertutup)                          | **≤ 15 MB**                                                 |
| Penggunaan CPU saat idle / tidur                                      | **≤ 0.2%** (0 redraw via dirty-skip)                        |
| Latensi render per frame (`720×640`, 2× DPI)                          | **≤ 2.5 ms** (budget 16.6 ms @ 60 FPS)                      |
| Latensi input-ke-visual & input-ke-suara                              | **≤ 16 ms** (wakeup instan dari Raw Input)                  |
| Privasi jaringan                                                      | **0 request** selain pengecekan update manual/terverifikasi |
