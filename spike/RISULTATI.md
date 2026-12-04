# Risultati dello spike M0

Ultimo aggiornamento: 4 dicembre 2026

> Nota sulle unità: tutti i numeri riportati di seguito provengono direttamente dalle esecuzioni su hardware reale in questa sessione (`cargo test`, `--bench-audio-idle`, `--bench-offscreen`, `measure.py`, `VK_LAYER_KHRONOS_validation`). In linea con [`CLAUDE.md`](../CLAUDE.md), questo documento registra dati oggettivi e quesiti aperti senza pronunciare giudizi di gate.

---

## Fetta 1 — Ponte (`Slint` + `wgpu` + `Vello`)

### Versioni confermate (`spike/Cargo.lock`)

- **Slint**: `slint` `1.19.1`, `slint-build` `1.19.1`, `i-slint-core` `1.19.1`, `i-slint-renderer-skia` `1.19.1`, `i-slint-renderer-femtovg` `1.19.1`, `i-slint-renderer-software` `1.19.1`, `i-slint-backend-winit` `1.19.1`, `i-slint-backend-selector` `1.19.1` (`skia-safe` / `skia-bindings` `0.157.0`, `femtovg` `0.28.0`)
- **wgpu / winit / Wayland**: `wgpu` `30.0.2`, `winit` `0.30.13`, `wayland-client` `0.31.15`, `wayland-protocols` `0.32.13`
- **Vello**: `vello` `0.12.0`, `vello_cpu` `0.4.0` (con feature `multithreading`), `vello_gpu` `0.4.0`, `vello_common` `0.4.0`, `glifo` `0.5.0`, `peniko` `0.6.1`, `kurbo` `0.13.1`
- **Testo**: `parley` `0.13.0`, `fontique` `0.13.0`, `skrifa` `0.49.0`, `harfrust` `0.15.0`
- **Audio**: `kira` `0.12.6`, `cpal` `0.18.2`
- **Toolchain**: `rustc 1.100.1`, `cargo 1.100.1` (MSRV configurato nel manifest: `1.95`)

### Verifica build, test, lint e albero delle dipendenze (Fetta 1–6)

- `cargo fmt --manifest-path spike/Cargo.toml --all -- --check`: **ok**
- `cargo clippy --manifest-path spike/Cargo.toml --release --all-targets --offline -- -D warnings`: **ok** (`0` warning)
- `cargo test --manifest-path spike/Cargo.toml --release --offline`: **25/25** test unitari passati (`audio`, `clock`, `frame`, `record`, `stage`, `wheel`, `cpu_backend`, `main::tests`)
- `cargo build --release --manifest-path spike/Cargo.toml --offline`: **ok**, binario `spike/target/release/sorte-spike` = **67.636.616 B** (~64,5 MiB con `cjk-jp` + `skia-software` + `vello_cpu` + `vello_gpu` + `kira`)
- `cargo check --manifest-path spike/Cargo.toml --release --no-default-features --offline`: **ok** (eseguito con successo anche senza `cjk-jp`)
- **`skia-bindings` 0.157.0**: binari precompilati (`DOWNLOAD AND INSTALL SUCCEEDED`); le build `--release --offline` evitano il mismatch di fingerprint del profilo dev
- `cargo tree --manifest-path spike/Cargo.toml --offline -i vello`: **unico** (`vello v0.12.0`)
- `cargo tree --manifest-path spike/Cargo.toml --offline -i wgpu`: **unico** (`wgpu v30.0.2`, condiviso da `slint`, `femtovg`, `vello`, `vello_gpu` e `sorte-spike`)
- `cargo tree --manifest-path spike/Cargo.toml --offline -i winit`: **unico** (`winit v0.30.13`)
- `cargo tree --manifest-path spike/Cargo.toml --offline -d` (stack testo): 8 coppie attese tra lo stack interno di Slint (`parley 0.12` / `fontique 0.12` / `harfrust 0.4` / `skrifa`) e quello della scena (`parley 0.13` / `fontique 0.13` / `skrifa 0.49` / `harfrust 0.15`)

### Misure hardware fetta 1 (Wayland, `--frames 90`, `scene=1750x1400`, scala `1,75`)

| Configurazione | `gpu_init_ms` | `select_ms` | `window_new_ms` | `timing_setup_ms` | `first_frame_ms` | Present mode (`wgpu_core` trace) |
| --- | --- | --- | --- | --- | --- | --- |
| 780M + Skia | 70,82 | 19,25 | 0,25 | 80,44 | 207,64 | `AutoVsync -> Fifo` (`Srgb`) |
| 780M + FemtoVG | 1896,90* | 19,20 | 1,70 | 5,15 | 1950,12* | iniziale `Srgb`, poi `AutoVsync -> Fifo` |
| 4060 + Skia | 171,34 | 20,07 | 0,31 | 417,78 | 658,49 | `AutoVsync -> Fifo` (`Srgb`) |
| 4060 + FemtoVG | 168,40 | 20,63 | 2,64 | 7,34 | 274,08 | iniziale `Srgb`, poi `AutoVsync -> Fifo` |

\* Eseguito in parallelo ad altri test GPU di fetta 1 (contesa iniziale su Vulkan/device init).

### Vulkan Validation Layers (`VK_LAYER_KHRONOS_validation` `1.4.363.1`, `VK_KHRONOS_VALIDATION_VALIDATE_SYNC=true`)

Con `vulkan-validation-layers 1.4.363.1` estratto nello scratch di sessione e `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation`:

| Prova | Transizione `RESOURCE` | Errori layout/sync `VkImage` | Note |
| --- | --- | --- | --- |
| `780M + Skia --scene bridge --frames 120` | ON | **0** | `RC=0`, nessuna violazione layout/sync su `tex_B` condivisa tra `Stage` e Slint |
| `780M + Skia --scene bridge --no-transition --frames 30` | OFF (`#15033`) | **10× `VUID-vkCmdDraw-None-09600`** | `VkImage` ancora in `VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL` invece di `SHADER_READ_ONLY_OPTIMAL` al campionamento Skia |
| `4060 + Skia --scene bridge --frames 60` | ON | **0** | `RC=0` |
| `780M + FemtoVG --scene bridge --frames 60` (con `VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT`) | ON | **0** | `RC=0`, 0 errori `SYNC-HAZARD` |
| `780M + Skia --scene wheel --entries 12 --speed 10 --blur design --spin-auto --spin-seconds 1.5` | ON | **0** (`blur_active_frames=28`) | `RC=0`, `dt_presented_p50=6.073 ms`, `gpu_total_p50=1.896 ms`, nessuna barriera mancante fra Vello -> Blur -> Skia |

- **Nota upstream Vello / Naga**: su tutti i run (inclusi `bridge`, `wheel` e con transizione attiva) i compute shader interni di `vello 0.12.0` emettono `10× Validation Error: [ VUID-StandaloneSpirv-None-10684 ]` (generato da Naga per `ArrayStride` su `OpVariable` in storage class `Workgroup`). È un comportamento noto degli shader Vello e non riguarda barriere o layout tra Vello, passata di blur e Slint.

---

## Fetta 2 — Clock e misure

### Condizioni della prova
- **Macchina**: pannello portatile `165,002 Hz` (periodo `6,06 ms`), Wayland (KWin), kernel `7.3.7-2-cachyos`, alimentazione `AC`, profilo `performance`.
- **Feedback compositor (`wp_presentation`)**: attivo su tutti i run GPU Wayland (`wp_presentation v2`, `clock_id=Some(1)` `CLOCK_MONOTONIC`, probe `v1_vrr_probe=true`, `period_source=wp_presentation`, `vrr_detected=false`, `fb_discarded=0`).
- **Scena sostitutiva (`stress`)**: ruota da 1.000 spicchi con decelerazione `E(x) = 1 - (1 - x)^4` (18 giri in `10,0 s`), più passaggio full-screen WGSL di blur fittizio calibrato a `--dummy-taps 24` (`gpu_blur_p50 = 1,478 ms`, `p99 = 1,491 ms` su Radeon 780M a `2070×1498`).

### Matrice di misure Fetta 2 (5 ripetizioni da 10 s ciascuna)

| Configurazione | GPU / Renderer | Ris. scena | Present mode | Persi fb (tot / max) | Scartati | Persi CPU | `dt_pres` p50 / p99 / max (ms) | `dt_cpu` p50 / p99 / max (ms) | GPU Vello+Blur p50 / p99 (ms) | CPU p50 / p99 (ms) | Latenza luce p50 / p99 (ms) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `ref_780m_skia` | 780M / `skia-wgpu` | 2070×1498 | `AutoVsync` | 3791 / 826 | 0 | 3789 | 12,14 / 12,15 / 18,21 | 12,07 / 12,63 / 17,52 | 4,72 / 6,37 (V 3,23 + B 1,49) | 0,70 / 1,43 | 18,79 / 23,34 |
| `var_780m_femtovg` | 780M / `femtovg-wgpu` | 2070×1498 | `AutoVsync` | 3721 / 759 | 0 | 3717 | 12,14 / 12,15 / 18,21 | 12,07 / 12,70 / 15,38 | 4,62 / 6,26 (V 3,12 + B 1,49) | 0,77 / 4,18 | 19,86 / 23,30 |
| `var_4060_skia` | RTX 4060 / `skia-wgpu` | 2070×1498 | `AutoVsync` | 571 / 141 | 0 | 574 | 6,07 / 12,14 / 12,16 | 6,07 / 12,35 / 13,60 | 3,24 / 3,79 (V 2,54 + B 0,70) | 0,87 / 1,57 | 17,35 / 23,17 |
| `var_780m_noblur` | 780M / `skia-wgpu` | 2070×1498 | `AutoVsync` | 822 / 195 | 0 | 821 | 6,07 / 12,14 / 12,15 | 6,08 / 12,53 / 13,09 | 2,99 / 4,32 (V 2,99 + B 0,00) | 0,75 / 1,09 | 13,25 / 23,22 |
| `ctrl_noslint_fifo` | 780M / wgpu `TextureBlitter` | 2560×1498 | `Fifo` | 3932 / 809 | 0 | 3931 | 12,14 / 12,15 / 18,21 | 12,13 / 12,54 / 15,08 | 5,59 / 7,53 (V 3,54 + B 2,06) | 0,91 / 1,91 | n/d |
| `ctrl_noslint_mailbox` | 780M / wgpu `TextureBlitter` | 2560×1498 | `Mailbox` | 3813 / 792 | 0 | 3811 | 12,14 / 12,15 / 18,21 | 12,12 / 12,51 / 13,31 | 5,65 / 7,59 (V 3,55 + B 2,09) | 0,92 / 1,54 | n/d |
| `mesa_force_fifo` | 780M / `skia-wgpu` | 2070×1498 | `env:fifo` | 3771 / 779 | 0 | 3771 | 12,14 / 12,15 / 18,22 | 12,07 / 12,70 / 15,85 | 4,72 / 5,72 | 0,69 / 1,07 | 18,67 / 21,86 |
| `mesa_force_mailbox` | 780M / `skia-wgpu` | 2070×1498 | `env:mailbox` | 3729 / 758 | 0 | 3724 | 12,14 / 12,15 / 18,21 | 12,06 / 12,63 / 16,43 | 4,71 / 6,28 | 0,70 / 1,40 | 19,02 / 23,27 |

- Il confronto fra Slint e il controllo senza Slint (`ctrl_noslint_*`) conferma che a `165 Hz` (`6,06 ms`) la discesa a `12,14 ms` con 1.000 spicchi + blur fittizio non dipende da Slint ma dal budget GPU; in tutti i 40 run `cpu_dropped_frames` segue `fb_dropped_vblanks` entro ±2 frame.

---

## Fetta 3 — Ruota, testo `parley 0.13` e 1.000 voci

### Font OFL incorporati (`spike/assets/fonts/`)

La ricerca dei font di sistema è disabilitata a runtime (`system_fonts: false`, unico `Collection` + `SourceCache` condivisi).

| File font | Script coperti | Dimensione grezza |
| --- | --- | --- |
| [`NotoSans-Bold.ttf`](assets/fonts/NotoSans-Bold.ttf) | Latino, diacr., ligature | 631.484 B |
| [`NotoSansArabic-Bold.ttf`](assets/fonts/NotoSansArabic-Bold.ttf) | Arabo (RTL, legature) | 261.460 B |
| [`NotoSansHebrew-Bold.ttf`](assets/fonts/NotoSansHebrew-Bold.ttf) | Ebraico (RTL, niqqud) | 26.860 B |
| [`NotoSansDevanagari-Bold.ttf`](assets/fonts/NotoSansDevanagari-Bold.ttf) | Devanagari (cluster) | 250.176 B |
| [`NotoSansThai-Bold.ttf`](assets/fonts/NotoSansThai-Bold.ttf) | Thai (toni sovrapposti) | 37.824 B |
| [`Noto-COLRv1.ttf`](assets/fonts/Noto-COLRv1.ttf) | Emoji vettoriali `COLR`+`CPAL` + bandiere (`CBDT=False`) | 5.038.236 B |
| [`NotoSansJP-Bold.otf`](assets/fonts/NotoSansJP-Bold.otf) | CJK/Giapponese (feature Cargo `cjk-jp`) | 4.656.448 B |
| **Totale directory font + licenze OFL** | `OFL-NotoSans.txt`, `OFL-NotoEmoji.txt`, `OFL-NotoCJK.txt` | **10.918.431 B** (~10,4 MiB) |

- Impatto della feature `cjk-jp`: prima di Fetta 5/6 il binario misurato era `64.476.144 B` con `cjk-jp` e `~58 MiB` con `--no-default-features` (il font `.otf` da ~4,44 MiB incide direttamente sul binario).

### Riscontri implementativi su Parley `0.13` e resa testo

- **Allineamento Parley `0.13` (`Alignment::Middle`)**: la chiamata `set_alignment` prima di `break_all_lines` da sola non centra le righe a `max_advance` finito; impostando `layout.align(Some(max_w), Alignment::Middle, AlignmentOptions::default())` esplicitamente dopo `break_all_lines` l'allineamento radiale risulta centrato lungo il raggio dello spicchio (cfr. [`wheel.rs`](src/wheel.rs)).
- **Troncamento graphemicamente sicuro (anche RTL)**: l'overflow oltre l'arco disponibile viene troncato sui confini grafema logici con prefisso/suffisso `...`, verificato via unit test su latino, arabo RTL (`مرحبا بالعالم • القائمة`) ed emoji multi-codepoint senza mai superare `max_w`.
- **Colore emoji `U+26A0` / `U+26A0\u{FE0E}`**: `NotoSans-Bold.ttf` non mappa `U+26A0` (⚠), quindi sia la variante nuda sia `U+26A0\u{FE0E}` (VS15 testuale) ricadono visivamente su `Noto-COLRv1.ttf` rendendo il simbolo giallo a colori nei PNG `wheel_12_rest.png`.
- **Contrasto WCAG**: tutte le combinazioni bordo/sfondo e testo (`#F7F8FA` / `#141519`) dei 12 colori palette rispettano il rapporto minimo `>= 4.5:1` (verificato dal test unitario `palette_contrast_and_edge_colors_meet_wcag`).
- **Tempo di preparazione (`WheelLayout::prepare` a `2070×1498`)**:
  - `12` voci (`12/12` visibili, `1` troncata): **1,27–1,41 ms** mediani (`prepare` solo al cambio dimensione/preset).
  - `100` voci (`100/100` visibili, leggibili lungo i raggi): **2,46 ms** mediani.
  - `1000` voci (tutte le geometrie in un `RecordedGroup` statico cacheato su `Scene`, etichette radiali sotto soglia angolare nascoste): **0,41–0,53 ms** mediani.
- **Ispezione PNG statici**: `spike/results/fetta34/wheel_12_rest.png`, `wheel_20_rest.png`, `wheel_100_rest.png` mostrano caratteri nitidi per Latino, emoji COLRv1/ZWJ, bandiere Italia e Scozia, Arabo RTL con ellissi, Ebraico con niqqud, Devanagari, Thai e Giapponese.

---

## Fetta 4 — Motion blur

### Architettura a due layer (`A`/`C` -> `B`)

- **Layer `A` (`motion`)**: contiene `RecordedGroup` statico (ruota) trasformato da `M_rot(theta(t))` in GPU tramite `Scene::append`.
- **Layer `C` (`overlay`)**: perno centrale e puntatore fermo con deflessione elastica (`pointer_deflection_rad`). Una chiave `overlay_key` evita il re-render di `C` quando il puntatore è fermo.
- **Passata `spin_blur.wgsl`**:
  - Campionamento centrato sullo shutter `dtheta = omega * P * shutter(rule)`.
  - Decode sRGB->lineare tramite vista dedicata `Rgba8UnormSrgb` su `tex_a`, accumulo in luce lineare, encode lineare->sRGB verso `tex_b` (`Rgba8Unorm`), compositing finale del layer nitido `C` sopra il blur.
  - Pass-through rapido nel fragment shader (`abs(dtheta) <= 1e-6` o pixel esterni `r > u.r_max`): esce con un singolo fetch di `A`+`C` senza ciclo multi-tap sul fondale scuro esterno alla ruota.
- **Verifica identità 1 LSB (`--verify-blur-identity`, 780M, `2070×1498`)**:
  `BLUR_IDENTITY scene=2070x1498 max_diff=1 over_1lsb=0` (differenza massima fra `tex_B` con `dtheta=0` e render nitido diretto ≤ 1 LSB).

### Matrice GUI Fetta 3+4 (Wayland, `2070×1498`, scala `1,75`, `165 Hz`, `spin=10 s`, 5 ripetizioni/config)

Le run del secondo blocco (`fetta34_part2` e `fetta56`) includono l'ottimizzazione `r > u.r_max` dello shader WGSL e il blocco idle `systemd-inhibit --what=idle`.

| Configurazione | GPU / Renderer | Voci / vel / blur | Prep (ms) | Blur frames | Persi fb (tot/max) | Scartati | Persi CPU | `dt_pres` p50/p99/max (ms) | `dt_cpu` p50/p99/max (ms) | GPU V / B / Tot p50 (ms) | GPU Tot p99 (ms) | CPU p50/p99 (ms) | Latenza p50/p99 (ms) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `ref_12_780m_skia_design` | 780M / `skia-wgpu` | 12/5/`design` | 1,32 | 110/1648 | 27/19 | 0 | 31 | 6,072/6,074/12,146 | 6,071/6,515/13,337 | 1,280 / 1,188 / 1,291 | 2,555 | 0,731/1,018 | 12,67/16,28 |
| `var_12_780m_skia_ramp` | 780M / `skia-wgpu` | 12/5/`ramp` | 1,27 | 381/1644 | 72/37 | 0 | 75 | 6,072/6,077/12,152 | 6,071/6,697/12,890 | 1,262 / 0,941 / 1,278 | 2,648 | 0,778/1,121 | 12,11/15,05 |
| `var_12_780m_skia_noblur` | 780M / `skia-wgpu` | 12/5/`off` | 1,37 | 0/1651 | 0/0 | 0 | 0 | 6,072/6,074/6,091 | 6,071/6,450/7,416 | 1,263 / 0,000 / 1,263 | 1,696 | 0,744/0,900 | 12,16/15,33 |
| `var_12_780m_femtovg_design` | 780M / `femtovg-wgpu` | 12/5/`design` | 1,41 | 112/1650 | 12/8 | 0 | 14 | 6,072/6,075/12,145 | 6,072/6,585/12,929 | 1,063 / 1,124 / 1,134 | 2,246 | 0,828/1,000 | 14,37/17,70 |
| `var_12_4060_skia_design` | 4060 / `skia-wgpu` | 12/5/`design` | 1,29 | 113/1651 | **0/0** | 0 | **0** | 6,072/6,074/6,092 | 6,071/6,729/7,740 | 1,210 / 0,380 / 1,223 | 2,117 | 0,872/1,757 | 17,21/17,80 |
| `var_12_speed10_780m_design` | 780M / `skia-wgpu` | 12/10/`design` | 1,31 | 451/1646 | 41/22 | 0 | 46 | 6,072/6,074/12,153 | 6,072/6,662/13,385 | 1,265 / 1,334 / 1,361 | 2,780 | 0,730/0,996 | 12,46/16,34 |
| `var_12_speed10_780m_ramp` | 780M / `skia-wgpu` | 12/10/`ramp` | 1,31 | 660/1649 | 36/30 | 0 | 38 | 6,072/6,074/12,145 | 6,071/6,533/13,196 | 1,248 / 1,145 / 1,380 | 2,776 | 0,753/1,099 | 12,80/16,57 |
| `var_100_780m_skia_design` | 780M / `skia-wgpu` | 100/5/`design` | 2,46 | 868/1649 | 11/4 | 0 | 11 | 6,072/6,074/12,146 | 6,070/6,522/12,193 | 2,303 / 0,491 / 2,599 | 3,223 | 1,137/1,614 | 12,18/15,78 |
| `var_1000_780m_skia_design` | 780M / `skia-wgpu` | 1000/5/`design` | 0,47 | 1169/1558 | 526/176 | 0 | 531 | 6,072/12,145/12,153 | 6,073/12,312/13,225 | 3,013 / 0,377 / 3,334 | 4,773 | 0,713/0,867 | 12,87/22,86 |
| `var_1000_780m_skia_noblur` | 780M / `skia-wgpu` | 1000/5/`off` | 0,41 | 0/1640 | 73/32 | 0 | 73 | 6,072/6,075/12,146 | 6,073/6,674/12,804 | 2,993 / 0,000 / 2,993 | 3,382 | 0,701/0,852 | 11,83/14,21 |
| `var_1000_4060_skia_design` | 4060 / `skia-wgpu` | 1000/5/`design` | 0,53 | 1252/1640 | 70/33 | 0 | 70 | 6,072/6,087/12,146 | 6,073/6,702/12,963 | 2,565 / 0,124 / 2,674 | 3,217 | 0,784/1,459 | 17,29/17,81 |

Confronto aggiuntivo passo di campionamento blur (`f5_12_780m_step15`, 3 rip., `--blur-step-px 1.5` su 780M, 12/5/`design`): `113/1651` blur frames, `fb_drop = 1/1` (`0, 1, 0`), `gpu = 1,284 + 0,851 = 1,298 ms` (`gpu_tot_p99 = 2,008 ms`).

- **Osservazione oggettiva su `Design` vs `Ramp`**: con `R = 674 px` a `165 Hz`, a `speed=5` la regola `Design` (`v_bordo >= 1/4 R`) attiva il blur per ~`110/1648` frame (~0,67 s iniziali, poi stacco netto), mentre `Ramp` (`>= 1 px/frame`) lo estende a `381/1644` frame (~2,3 s); a `speed=10` rispettivamente `451` vs `660` frame. Con `1000` spicchi la soglia `min_slice_rad` ridotta porta l'attivazione a `1169–1252` frame e la somma `Vello (3,01 ms) + Blur (0,38 ms) + KWin/Skia` causa i picchi di mancato vblank sulla 780M (`526/176` vs `73/32` senza blur).

---

## Fetta 5 — Audio (`kira 0.12.6` + backend `cpal 0.18.2` custom)

### Architettura implementata ([`src/audio.rs`](src/audio.rs))

- **`TelemetryCpalBackend`**: avvolge direttamente `cpal::Stream` al posto del backend `CpalBackend` standard di Kira (evitando il polling di riapertura ogni 500 ms su ALSA Linux), espone un seqlock atomico `AudioAnchor` con `Instant` di callback, tempo del `ClockHandle` Kira (`ticks + fraction`), latenza hardware stimata da `OutputCallbackInfo::timestamp()` (`playback - callback`), contatore warmup di `3` callback, contatore `ErrorKind::Xrun`, e supporta `pause()` / `resume()` su richiesta.
- **Sintesi procedurale e schedulazione**: suoni statici generati in memoria a 48 kHz (`tick`, `ratchet`, `arrive`, `metronome`), pre-roll `PreRoll` calcolato come `min(max(3*cb_period + L_cpal - D_ui + margin, 0), 120 ms)` mantenendo la ruota ferma a `t=0` prima di avviare `Spinning`, aggiornamento continuo dell'ancora temporale `W0` dal feedback `Presented` reale, coda a finestra look-ahead (`200 ms`, chunk interni `64` campioni = `1,333 ms`), isteresi ratchet (`dt <= 40 ms` entra / `>= 48 ms` esce), e cancellazione futura + re-schedulazione su `Stop` manuale (`replan_stop`).

### Misure headless (`--bench-audio-idle` su PipeWire/ALSA reale, `AUDIO_BENCH_JSON`)

| Metrica | Valore misurato | Note |
| --- | --- | --- |
| `sample_rate` / `buffer_frames` | `48000` Hz / `512` (`cb_period_ms = 10,667 ms`) | Periodo reale callback |
| `l_cpal_p50_ms` / `l_cpal_p99_ms` | `31,938 ms` / `31,979 ms` | Latenza playback-callback da `cpal` timestamp |
| `offset_jitter_ms` | `0,267 ms` | Stabilità finestra sliding `min_offset` (`2 s`) |
| `idle_cpu_pct` (`idle_callbacks_3s`) | `0,33 %` (`281` callback in 3 s) | Consumo thread audio a riposo |
| `preroll_12_ms` | `67,27 ms` | Pre-roll calcolato per `D_ui ~ 12 ms` |
| `spin12_ticks` (`late` / `limit_err`) | `18` (`0` / `0`) | Tutti i tick schedulati entro il budget look-ahead |
| `spin1000_ratchet_seen` (`ticks` / `late`) | `true` (`5` / `0`) | Attivazione ratchet e passaggio ai tick discreti finali |
| `pause_supported` / `resume_warmup_ms` | `true` / `30,47 ms` | Stop/ripresa reale stream con ri-aggancio post-warmup |
| `xruns` / `errors` | `0` / `0` | Nessun XRUN o errore durante `852` step |

### Misure audio in finestra GUI durante la matrice (52 run attivi su 780M/4060)

- Su tutti i run di `fetta34_part2` (40/40) e `f5_12_780m_audio` / `f5_12_780m_step15` / `f6_*_vellogpu` (12/12):
  - `audio_cb_period_ms`: `10,667 ms`
  - `audio_latency_ms` mediano: `31,896–31,958 ms`
  - `audio_xruns`: **`0`** totali
  - `audio_late_ticks`: **`0`** totali
  - `audio_limit_errors`: **`0`** totali
- Su `f5_12_780m_audio` (3 rip., `12/5/design` 780M con audio attivo): `dt_pres = 6,072/6,075/12,146 ms`, `gpu = 1,311+1,457 = 1,332 ms`, `cpu = 0,736/0,905 ms`, `fb_drop = 41, 6, 0` (tot 47).
- Nota percettiva: `sorte-spike --metronome` (flash giallo angolo superiore destro + click audio ogni 500 ms con correzione `D_ui` e `--audio-trim-ms X`) e la prova interattiva di `Stop` manuale restano disponibili per calibrazione e verifica percettiva dell'autore.

---

## Fetta 6 — Ripieghi e backend alternativi

Oltre al percorso predefinito `vello 0.12.0` (compute shader), la stessa IR [`Frame`](src/frame.rs) alimenta due backend alternativi: [`VelloGpuStage`](src/vello_gpu_backend.rs) (`vello_gpu 0.4`, rendering senza compute shader) e [`CpuStage`](src/cpu_backend.rs) (`vello_cpu 0.4` SIMD CPU dentro `SharedPixelBuffer<Rgba8Pixel>` con renderer Slint `skia-software` o `software`).

### Benchmark offscreen (`--bench-offscreen`, `2070×1498`, `t = 0.20..0.60 s` @ speed 10 `BlurRule::Design`)

Il costo CPU di generazione strip di `vello_gpu` (`strip_gen_p50_ms`) è riportato separatamente dai timestamp GPU (`Depth24Plus` + compositor blur `SpinBlurPass` con `overlay_premul = 1`).

| Adapter | Backend | Voci | Thread / SIMD | CPU submit / prep (`strip_gen`) p50 (ms) | CPU total p50 / p99 (ms) | GPU scena + blur = tot p50 (ms) | GPU tot p99 / max (ms) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| AMD 780M | `vello` | 12 | GPU compute | submit `0,468` | — | `1,071 + 1,820 = 2,961` | `4,204 / 4,574` |
| AMD 780M | `vello_gpu` | 12 | GPU fragment | `submit 1,994` (`strip_gen 1,751`) | — | `0,636 + 2,914 = 3,550` | `3,667 / 3,743` |
| AMD 780M | `vello` | 1000 | GPU compute | submit `0,475` | — | `3,569 + 1,197 = 4,699` | `7,605 / 8,364` |
| AMD 780M | `vello_gpu` | 1000 | GPU fragment | `submit 9,613` (`strip_gen 9,383`) | — | `1,876 + 2,951 = 4,817` | `5,061 / 5,164` |
| RTX 4060 | `vello` | 12 | GPU compute | submit `0,264` | — | `0,597 + 0,483 = 1,086` | `1,201 / 1,349` |
| RTX 4060 | `vello_gpu` | 12 | GPU fragment | `submit 1,715` (`strip_gen 1,545`) | — | `0,165 + 0,485 = 0,652` | `0,694 / 0,739` |
| RTX 4060 | `vello` | 1000 | GPU compute | submit `0,449` | — | `2,354 + 0,483 = 2,838` | `2,997 / 3,003` |
| RTX 4060 | `vello_gpu` | 1000 | GPU fragment | `submit 10,081` (`strip_gen 9,812`) | — | `0,283 + 0,488 = 0,771` | `0,782 / 0,786` |
| Lavapipe (`llvmpipe`) | `vello` | 12 | Vulkan CPU (6f) | submit `6,474` | — | `6,194 + 42,414 = 48,608` | `49,098 / 49,176` |
| Lavapipe (`llvmpipe`) | `vello_gpu` | 12 | Vulkan CPU (6f) | `submit 1,970` (`strip_gen 1,816`) | — | `7,848 + 41,916 = 49,696` | `50,008 / 50,324` |
| Lavapipe (`llvmpipe`) | `vello` | 1000 | Vulkan CPU (6f) | submit `20,913` | — | `20,585 + 42,456 = 63,040` | `64,002 / 64,089` |
| Lavapipe (`llvmpipe`) | `vello_gpu` | 1000 | Vulkan CPU (6f) | `submit 9,973` (`strip_gen 9,848`) | — | `38,675 + 44,193 = 83,535` | `84,312 / 85,967` |
| CPU (`vello_cpu`) | `vello_cpu` | 12 | `0` (single) / AVX-512 | `rec 1,357 + rend 1,076` | **`2,442` / `2,905`** | blur assente su CPU | — |
| CPU (`vello_cpu`) | `vello_cpu` | 12 | `1` thr / AVX-512 | `rec 0,415 + fl 0,680 + rend 1,152` | **`2,263` / `2,639`** | — | — |
| CPU (`vello_cpu`) | `vello_cpu` | 12 | `4` thr / AVX-512 | `rec 0,543 + fl 0,030 + rend 0,402` | **`0,973` / `1,202`** | — | — |
| CPU (`vello_cpu`) | `vello_cpu` | 12 | `8` thr / AVX-512 | `rec 0,664 + fl 0,033 + rend 0,334` | **`1,018` / `1,147`** | — | — |
| CPU (`vello_cpu`) | `vello_cpu` | 1000 | `0` (single) / AVX-512 | `rec 8,357 + rend 4,116` | **`12,447` / `14,611`** | — | — |
| CPU (`vello_cpu`) | `vello_cpu` | 1000 | `4` thr / AVX-512 | `rec 0,128 + fl 2,100 + rend 1,931` | **`4,256` / `4,968`** | — | — |
| CPU (`vello_cpu`) | `vello_cpu` | 1000 | `8` thr / AVX-512 | `rec 0,162 + fl 1,160 + rend 1,525` | **`2,841` / `3,418`** | — | — |

Tutte le run `vello_cpu` hanno riportato `skipped_glyph_runs = 0` (inclusi tutti i glifi COLRv1 e script complessi).

### Parità pixel cross-backend (`2070×1498`, confronto con `vello`)

| Coppia | Voci | `max_diff` | `mean_abs` | `% > 2 LSB` | `% > 8 LSB` | Esito visivo PNG |
| --- | --- | --- | --- | --- | --- | --- |
| `vello` vs `vello_gpu` (riposo nitido) | 12 | 75 | 0,0725 | 0,5479% | 0,3089% | Bandiere, COLRv1, RTL, bordi e contrasti equivalenti |
| `vello` vs `vello_gpu` (blur `design`) | 12 | 59 | 0,0556 | 0,6850% | 0,2233% | Blur lineare e overlay perno/puntatore nitido coerenti |
| `vello` vs `vello_cpu` (riposo nitido) | 12 | 75 | 0,0754 | 0,5545% | 0,3097% | Bandiere, COLRv1, RTL e testata identici a vista |
| `vello` vs `vello_gpu` (riposo nitido) | 1000 | 74 | 0,0975 | 0,4664% | 0,2694% | Nessuna fessura visibile fra spicchi |
| `vello` vs `vello_cpu` (riposo nitido) | 1000 | 75 | 0,1227 | 0,4720% | 0,2703% | Nessuna fessura visibile fra spicchi |

Le piccole differenze locali `pct_over_8lsb ≈ 0,2–0,31%` ricadono sui bordi sub-pixel di antialiasing tra il rasterizzatore fine compute di `vello` e quello sparse-strip di `vello_cpu` / `vello_gpu`.

### Matrice GUI Fetta 5+6 & Isolamento Lavapipe (`2070×1498`, Wayland)

| Configurazione (`fetta56`, 3 rip. × 10 s) | Backend / Renderer | Voci | Frames | Persi fb (tot/max) | Persi CPU | `dt_pres` p50/p99 (ms) | `dt_cpu` p50/p99 (ms) | CPU p50/p99 (ms) | `strip_gen` p50/p99 (ms) | GPU Tot p50/p99 (ms) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `f6_12_780m_vellogpu` | `vello-gpu` / `skia-wgpu` | 12 | 1593 | 173/59 | 175 | 6,072/12,145 | 6,074/12,200 | 2,110/2,530 | 1,752/2,053 | 0,638/3,103 |
| `f6_1000_780m_vellogpu` | `vello-gpu` / `skia-wgpu` | 1000 | 562 | 3272/1093 | 3275 | **18,215/18,218** | 18,201/18,817 | **9,881/10,953** | 9,564/10,579 | 2,596/4,500 |
| `f6_12_cpu_skia_sw` | `vello-cpu` (`4t`) / `skia-software` | 12 | 600 (`60 Hz`) | n/d (timer) | **0** | n/d | 16,692/16,877 | **1,631/2,571** | — | — |
| `f6_1000_cpu_skia_sw` | `vello-cpu` (`4t`) / `skia-software` | 1000 | 600 (`60 Hz`) | n/d (timer) | **0** | n/d | 16,685/16,763 | **5,057/5,996** | — | — |
| `f6_12_cpu_software` | `vello-cpu` (`4t`) / `software` | 12 | 600 (`60 Hz`) | n/d (timer) | **0** | n/d | 16,692/16,971 | **1,633/2,494** | — | — |

### Comportamento catena di fallback su Lavapipe isolato (`VK_DRIVER_FILES=.../lvp_icd.x86_64.json`)

1. **Senza `SLINT_WGPU_CPU=1` (`--backend vello --allow-cpu-adapter`)**:
   Slint rifiuta l'adapter CPU prima ancora della creazione finestra:
   `BackendSelector::select() fallito: WGPU 30.x rendering was required but no GPU-backed WGPU adapter is available for the requested backends. Set SLINT_WGPU_CPU=1 to allow CPU adapters.`
2. **Con `SLINT_WGPU_CPU=1` (`--backend vello --allow-cpu-adapter --spin-seconds 2`)**:
   Si apre e completa, ma a `2070×1498` l'emulazione GPU scende a `dt_presented_p50 = 18,216 ms` (`p99 = 24,293 ms`, `max = 54,645 ms`, `220` vblank persi in 2 s, `gpu_blur_p50 = 35,586 ms`).
3. **Catena `--backend auto` senza `SLINT_WGPU_CPU=1` (ripiego automatico a `vello_cpu`)**:
   Intercetta il fallimento di `select()` e ripiega automaticamente su `vello_cpu (4t AVX-512) + skia-software` (`first_frame_ms = 58,39 ms`, `cpu_p50 = 1,684 ms`, `dt_cpu_p50 = 16,694 ms`, **`0` frame persi** su 120 frame in 2 s).

---

## Contratto `Frame` IR proposto per M1 ([`spike/src/frame.rs`](src/frame.rs))

Lo spike ha dimostrato che un'unica IR priva di dipendenze `wgpu` è sufficiente per alimentare senza duplicazione logica `vello 0.12.0`, `vello_gpu 0.4.0` e `vello_cpu 0.4.0`:

- **`Frame`**: `{ width: u32, height: u32, background: Color, motion: Layer, overlay: Layer, overlay_key: u64, blur: Option<MotionBlurRequest>, groups: Vec<Arc<RecordedGroup>> }`
- **`MotionBlurRequest`**: `{ center: (f32, f32), radius: f32, omega: f32, min_slice_rad: f32 }` (il backend moltiplica `omega` per il periodo reale `P` del monitor per rendere il blur indipendente dal refresh rate)
- **`RecordedGroup`**: `{ id: GroupId, revision: u64, cmds: Vec<DrawCmd> }` per mantenere ferma la geometria/glifi della ruota statica e ruotarla via `DrawCmd::DrawGroup { id, transform }`
- **`DrawCmd`**: `FillPath`, `StrokePath`, `GlyphRun(GlyphRunCmd)` (con `hint: bool` esplicito e `normalized_coords`), `PushLayer`, `PopLayer`, `DrawGroup`

---

## Verifiche residue a discrezione dell'autore

1. **Giudizio sui gate di M0 e scelte di prodotto** (`CLAUDE.md:25`): valutare in base alle misure sopra se mantenere `vello` su GPU come predefinito con ripiego `vello_cpu + skia-software` (rispetto a `vello_gpu`, dove la `strip_gen` CPU da `9,4–9,8 ms` penalizza le 1.000 voci), e decidere fra soglia blur `design` vs `ramp` (e `--blur-step-px`).
2. **Verifica percettiva visiva e audio interattiva**:
   ```bash
   ./spike/target/release/sorte-spike --scene wheel --entries 12 --maximize --overlay
   ./spike/target/release/sorte-spike --metronome --audio-trim-ms 0.0
   ```
   - Controllare a occhio la scacchiera `1×1 px` (`--scene bridge`), l'identità `#E65C3A`, la fluidità percepita di spin + motion blur (`Spazio`) e l'interruzione anticipata (`Stop`), più l'allineamento percettivo audio/flash in modalità `--metronome`.
