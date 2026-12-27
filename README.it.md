<div align="center">
<img src="assets/icons/xvw.svg" alt="xvw" width="200"/>

# xvw

### A hex editor for reverse engineering and binary analysis.

Un editor esadecimale multipiattaforma basato su GPUI di Zed.

[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Português (Brasil)](README.pt-BR.md) | [Italiano](README.it.md)

<br />

Costruito su **[GPUI](https://gpui.rs/)** (il framework UI GPU ad alte prestazioni alla base di [Zed](https://zed.dev/)).  
Progettato per essere reattivo, intuitivo e versatile per il reverse engineering, l'ispezione di firmware e il debugging di formati binari.

[![GitHub License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust Edition](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](https://www.rust-lang.org/)
[![GPUI Powered](https://img.shields.io/badge/powered%20by-GPUI-blueviolet.svg)](https://gpui.rs/)

<br />

<p align="center">
  <img src="docs/images/main.png" alt="Finestra principale di xvw" width="900" style="border-radius: 8px; box-shadow: 0 8px 30px rgba(0,0,0,0.3);" />
</p>

</div>

---

> [!NOTE]
> **In sviluppo attivo**  
> `xvw` è attualmente in sviluppo attivo: funzionalità, specifiche, interfaccia, scorciatoie da tastiera e impostazioni possono subire modifiche significative senza preavviso.  
> Feedback, segnalazioni di bug e contributi sono sempre benvenuti! Sentiti libero di [aprire una issue](https://github.com/funap/xvw/issues) o inviare una pull request.

---

## ✨ Funzionalità in sintesi

- ⚡ **Caricamento istantaneo di file da molti GB**  
  Apri immediatamente file da diversi gigabyte e immagini disco con un consumo minimo di memoria e uno scorrimento fluido e senza rallentamenti.
- 🧬 **Analisi interattiva con Kaitai Struct**  
  Carica definizioni di formato `.ksy` per esplorare formati binari complessi (ZIP, ELF, Mach-O, PNG e altri) con vista ad albero strutturata, evidenziazioni colorate e valori decodificati.
- 📡 **Analisi di strutture Protocol Buffers (Protobuf)**  
  Decodifica dati Protocol Buffers da qualsiasi offset o selezione — anche senza schema — scegliendo come interpretare ogni campo. Carica file `.proto` per visualizzare automaticamente nomi dei campi, tipi, messaggi annidati ed etichette degli enum.
- 🛡️ **Scansione con regole YARA**  
  Scansiona un intero file o un intervallo selezionato con file e cartelle di regole `.yar` / `.yara` per rilevare firme e pattern personalizzati. Attiva o disattiva le regole, filtra e ordina i risultati, ispeziona tag e metadati e salta direttamente a ogni corrispondenza nell'editor.
- ✂️ **Interruzioni di riga logiche personalizzate**  
  Vai a capo liberamente sui confini naturali di pacchetti o record invece di restare vincolato a una griglia fissa da 16 byte, e unisci le righe o ripristina le interruzioni personalizzate quando serve.
- 🔍 **Ispettore dati in tempo reale**  
  Visualizza i byte selezionati decodificati in tempo reale come interi (Little/Big Endian), numeri in virgola mobile, timestamp Unix, bit binari e caratteri di testo tutti insieme.
- 📊 **Mappa visiva 2D e vista entropia**  
  Visualizza un intero file come mappa 2D con modalità scala di grigi, categoria di byte e arcobaleno per individuare a colpo d'occhio segmenti di codice, sezioni compresse e dati cifrati.
- 📦 **Ricerca di flussi compressi ed estrazione della selezione**  
  Trova automaticamente flussi Zlib, Gzip e Zstd incorporati, salta direttamente a ciascuno e apri il contenuto decompresso in una nuova scheda modificabile — oppure decomprimi qualsiasi intervallo selezionato (Zlib, Gzip, Raw Deflate, Zstd o Base64) direttamente in una nuova scheda.
- ⚖️ **Diff affiancato sincronizzato ed esportazione di report HTML**  
  Confronta due file binari fianco a fianco con scorrimento sincronizzato, contatori delle differenze ed evidenziazioni chiare, ed esporta report HTML autonomi facili da condividere con layout, temi, checksum e controlli interattivi di ispezione personalizzabili.
- 📝 **Blocco note integrato**  
  Annota idee, registra scoperte e prendi appunti direttamente accanto ai dati binari senza lasciare il tuo spazio di analisi.
- 🌐 **Oltre 40 codifiche di testo**  
  Decodifica e cerca stringhe in UTF-8, UTF-16, Shift-JIS, EUC-JP, GB18030, Big5, varianti ISO-8859, code page Windows e set di caratteri legacy.
- 📋 **Esportazioni ricche con «Copia come»**  
  Esporta rapidamente le selezioni come array C/C++, array Rust, array JSON, stringhe Base64, flussi esadecimali, testo stampabile o dump Hex formattati.
- 🎯 **Vai all'indirizzo e selezione di intervalli**  
  Salta a qualsiasi offset (esadecimale, decimale, relativo o percentuale) oppure seleziona intervalli di indirizzi (es. `0x20..0x1ff`).
- ⌨️ **Scorciatoie ispirate a Vim**  
  Naviga con agilità tramite `h`/`j`/`k`/`l`, estendi le selezioni con `Shift` e cerca pattern esadecimali, testo ed espressioni regolari con `/`.

---

## 📸 Panoramica delle funzionalità

### 🧬 Analisi binaria Kaitai Struct e Protocol Buffers
Carica definizioni Kaitai Struct (`.ksy`) al volo o decodifica flussi wire Protocol Buffers (con schemi `.proto` opzionali) per ispezionare campi, offset, etichette enum e strutture annidate mappate direttamente sui byte grezzi.

<p align="center">
  <img src="docs/images/structure.png" alt="Analisi Kaitai Struct" width="850" style="border-radius: 6px;" />
</p>

### 📊 Mappa visiva 2D / Ispezione dell'entropia
Individua pattern di byte, confini di compressione e blocchi cifrati con heatmap 2D e modalità di tavolozza personalizzate.

<p align="center">
  <img src="docs/images/visual_map.png" alt="Mappa visiva 2D" width="850" style="border-radius: 6px;" />
</p>

### ⚖️ Confronto binario affiancato (Diff) ed esportazione HTML
Verifica patch firmware, ispeziona mutazioni di file e monitora i delta binari con il diff sincronizzato a doppio pannello, oppure genera report HTML autonomi e condivisibili (da finestra GUI o CLI headless) con compressione del contesto configurabile, layout, tema collegato all'app o tema `xvw` personalizzato, checksum e controlli interattivi opzionali.

<p align="center">
  <img src="docs/images/diff.png" alt="Vista Diff binario" width="850" style="border-radius: 6px;" />
</p>

### 🔍 Ispettore dati e decoder in tempo reale
Decodifica i valori al volo in molteplici rappresentazioni numeriche e testuali con endianness configurabile.

<p align="center">
  <img src="docs/images/inspector.png" alt="Ispettore dati" width="850" style="border-radius: 6px;" />
</p>

---

## 🚀 Per iniziare

### Installazione

#### Binari precompilati (Consigliato)

Scarica l'ultima versione per il tuo sistema operativo dalla pagina [Releases](https://github.com/funap/xvw/releases):

- **macOS** (`.dmg`):
  1. Scarica `xvw-<version>-aarch64-apple-darwin.dmg`.
  2. Apri l'immagine disco e trascina **`xvw.app`** nella cartella **Applicazioni (Applications)**.
  
> [!TIP]
> **macOS: «“xvw” è danneggiato e non può essere aperto»**  
> Se macOS Gatekeeper blocca l'app con un avviso di file «danneggiato», è perché le release open source non sono notarizzate tramite il programma sviluppatori a pagamento di Apple. Il binario è completamente sicuro e integro.  
> Per consentire l'esecuzione di `xvw`, apri il **Terminale** ed esegui:
> ```bash
> xattr -cr /Applications/xvw.app
> ```
> *(In alternativa, fai **Control-clic** (clic destro) su `xvw.app` nel Finder, scegli **Apri** e fai clic su **Apri** nella finestra di conferma.)*

- **Linux** (`.deb` / `.rpm`):
  - **Debian / Ubuntu**: `sudo dpkg -i xvw_<version>_linux_amd64.deb`
  - **Fedora / RHEL**: `sudo rpm -i xvw-<version>-1.linux.x86_64.rpm`
- **Windows** (`.zip`):
  - Scarica ed estrai `xvw-<version>-x86_64-pc-windows-msvc.zip`, quindi avvia `xvw.exe`.

#### Compilazione dai sorgenti

##### Prerequisiti

- **Rust** (edizione 2024 / ultima versione stabile)  
  Installa tramite [rustup.rs](https://rustup.rs/):
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```

##### Compilazione ed esecuzione

```bash
# Clona il repository
git clone https://github.com/funap/xvw.git
cd xvw

# Compila ed esegui
cargo run --release
```

### Utilizzo da riga di comando

`xvw` include una potente interfaccia CLI che ti permette di avviare direttamente il flusso di analisi desiderato o di generare report diff in modalità headless:

```bash
# Apri un file binario specifico
xvw path/to/binary_file.bin

# Apri una cartella di progetto / spazio di lavoro
xvw --folder path/to/folder

# Apri un file e applica automaticamente una definizione Kaitai Struct
xvw firmware.bin --ksy specs/firmware.ksy

# Confronta due file binari fianco a fianco
xvw --diff original.bin patched.bin

# Esporta un report diff HTML autonomo in modalità headless (eredita i valori predefiniti delle Impostazioni)
xvw --diff original.bin patched.bin --export-html diff-report.html

# Esporta un report HTML statico unificato con tema Tokyo Night senza JavaScript incorporato
xvw --diff a.bin b.bin --export-html report.html \
  --diff-layout unified --diff-theme "Tokyo Night" --diff-no-interactive

# Apri un file direttamente con un pannello laterale specifico
# (Opzioni: files, strings, compression (o zlib/gzip/zstd), structure, inspector, map, checksum, bookmarks, yara)
xvw binary.bin --panel map

# Mostra tutte le opzioni CLI e i flag di esportazione Diff HTML headless
xvw --help
```

Flag comuni per l'esportazione Diff HTML headless (usano come valore predefinito **Impostazioni → ESPORTAZIONE DIFF HTML**):
- `--export-html <OUT.html>` / `--diff-html <OUT.html>`: genera il report in modalità headless senza avviare la GUI
- `--diff-scope context|all`, `--diff-context <N>`, `--diff-max-rows <N>` (`0` = illimitato)
- `--diff-layout side-by-side|unified`, `--diff-theme follow-app|<THEME_NAME>` (qualsiasi tema integrato di `xvw`, es. `"Tokyo Night"`, `"Catppuccin Mocha"`, oppure `light`/`dark`)
- `--diff-interactive` / `--diff-no-interactive`, `--diff-navigation` / `--diff-no-navigation`, `--diff-view-toggles` / `--diff-no-view-toggles` (selettore layout), `--diff-inspector` / `--diff-no-inspector`
- `--diff-checksums` / `--diff-no-checksums`, `--diff-text` / `--diff-no-text`, `--diff-full-paths` / `--diff-no-full-paths`, `--diff-inherit-display` / `--diff-standard-hex`, `--diff-encoding <NAME>`, `--diff-bytes-per-row <N>`, `--diff-open` / `--diff-no-open`

---

## ⌨️ Scheda rapida delle scorciatoie da tastiera

### Navigazione e modifica

| Azione | macOS | Linux / Windows |
|---|---|---|
| **Sposta cursore** | `h` / `j` / `k` / `l` o Frecce | `h` / `j` / `k` / `l` o Frecce |
| **Estendi selezione** | `Shift + h/j/k/l` | `Shift + h/j/k/l` |
| **Vai all'inizio del file** | `Cmd + Home` / `Home` | `Ctrl + Home` / `Home` |
| **Vai alla fine del file** | `Cmd + End` / `End` | `Ctrl + End` / `End` |
| **Vai a indirizzo / intervallo** | `Cmd + L` / `Ctrl + G` | `Ctrl + L` / `Ctrl + G` |
| **Attiva/Disattiva o Inserisci interruzione personalizzata** | `Enter` | `Enter` |
| **Ripristina interruzioni nell'intervallo** | `Shift + Enter` | `Shift + Enter` |
| **Unisci righe** | `Cmd + J` | `Ctrl + J` |
| **Ripristina interruzioni personalizzate** | `Cmd + Shift + Backspace` | `Ctrl + Shift + Backspace` |
| **Alterna Inserimento / Sovrascrittura** | `Option + Cmd + I` / `Insert` | `Insert` |

### Ricerca e spazio di lavoro

| Azione | macOS | Linux / Windows |
|---|---|---|
| **Ricerca (inline)** | `/` o `Cmd + F` | `/` o `Ctrl + F` |
| **Pannello di ricerca (scansiona tutto)** | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| **Corrispondenza successiva / precedente** | `Cmd + G` / `Cmd + Shift + G` | `F3` / `Shift + F3` |
| **Finestra apri file** | `Cmd + O` | `Ctrl + O` |
| **Apri cartella** | `Cmd + Shift + O` | `Ctrl + Shift + O` |
| **Salva / Salva con nome** | `Cmd + S` / `Cmd + Shift + S` | `Ctrl + S` / `Ctrl + Shift + S` |
| **Mostra/Nascondi barra laterale sinistra** | `Cmd + B` | `Ctrl + B` |
| **Dividi editor (Destra / Sotto)** | `Cmd + \` / `Cmd + Shift + D` | `Ctrl + \` / `Ctrl + Shift + D` |
| **Cambia scheda** | `Cmd + 1` .. `Cmd + 9` | `Ctrl + 1` .. `Ctrl + 9` |
| **Carica Kaitai Struct (`.ksy`)** | `Cmd + Shift + K` | `Ctrl + Shift + K` |
| **Attiva/Disattiva struttura inline** | `Cmd + Shift + V` | `Ctrl + Shift + V` |
| **Copia come dump Hex** | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| **Impostazioni** | `Cmd + ,` | `Ctrl + ,` |

---

## 🌐 Codifiche di testo supportate

Decodifica e cerca dati binari con supporto integrato per oltre 40 codifiche di testo:

- **Unicode e ASCII**: UTF-8, UTF-16 LE, UTF-16 BE, ASCII
- **Giapponese**: Shift-JIS (CP932 / Windows-31J), EUC-JP, ISO-2022-JP
- **Cinese e coreano**: GBK, GB18030, Big5, EUC-KR
- **Famiglia ISO-8859**: da ISO-8859-1 a ISO-8859-16 (Latin 1–10, cirillico, arabo, greco, ebraico, celtico, ecc.)
- **Code page Windows**: da Windows-1250 a Windows-1258
- **Legacy e Mac**: KOI8-R, KOI8-U, Mac OS Roman, IBM866

---

## 🤝 Contribuire

Contributi, segnalazioni di bug e richieste di funzionalità sono sempre benvenuti!

- 🐛 **Hai trovato un bug o hai un suggerimento?** [Apri una issue](https://github.com/funap/xvw/issues) su GitHub.
- 💡 **Vuoi contribuire?** Le pull request sono sempre apprezzate! Consulta le issue esistenti o avvia una discussione prima di apportare modifiche architetturali importanti.

---

## 📄 Licenza

Questo progetto è distribuito con [Licenza MIT](LICENSE).

- Temi da [gpui-kit](https://github.com/longbridge/gpui-kit).
- Icone da [Lucide](https://lucide.dev).
