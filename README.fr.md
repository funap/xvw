<div align="center">
<img src="assets/icons/xvw.svg" alt="xvw" width="200"/>

# xvw

### A hex editor for reverse engineering and binary analysis.

Un éditeur hexadécimal multiplateforme propulsé par le GPUI de Zed.

[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Português (Brasil)](README.pt-BR.md) | [Italiano](README.it.md)

<br />

Construit sur **[GPUI](https://gpui.rs/)** (le framework d'interface graphique GPU haute performance qui propulse [Zed](https://zed.dev/)).  
Conçu pour être réactif, intuitif et polyvalent pour la rétro-ingénierie, l'inspection de firmware et le débogage de formats binaires.

[![GitHub License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust Edition](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](https://www.rust-lang.org/)
[![GPUI Powered](https://img.shields.io/badge/powered%20by-GPUI-blueviolet.svg)](https://gpui.rs/)

<br />

<p align="center">
  <img src="docs/images/main.png" alt="Fenêtre principale de xvw" width="900" style="border-radius: 8px; box-shadow: 0 8px 30px rgba(0,0,0,0.3);" />
</p>

</div>

---

> [!NOTE]
> **En développement actif**  
> `xvw` est en développement actif ; les fonctionnalités, spécifications, l'interface, les raccourcis clavier et les paramètres peuvent évoluer de manière importante sans préavis.  
> Vos retours, signalements de bugs et contributions sont chaleureusement bienvenus ! N'hésitez pas à [ouvrir une issue](https://github.com/funap/xvw/issues) ou à soumettre une pull request.

---

## ✨ Aperçu des fonctionnalités

- ⚡ **Chargement instantané de fichiers de plusieurs Go**  
  Ouvrez immédiatement des fichiers de plusieurs gigaoctets et des images disque avec une empreinte mémoire minimale et un défilement fluide sans latence.
- 🧬 **Analyse interactive Kaitai Struct**  
  Chargez des définitions de formats `.ksy` pour explorer des formats binaires complexes (ZIP, ELF, Mach-O, PNG, etc.) grâce à une vue arborescente structurée, une coloration adaptée et des valeurs décodées.
- 📡 **Analyse de structures Protocol Buffers (Protobuf)**  
  Décodez des données Protocol Buffers depuis n'importe quel décalage ou sélection — même sans schéma — en choisissant comment interpréter chaque champ. Chargez des fichiers `.proto` pour afficher automatiquement les noms de champs, les types, les messages imbriqués et les libellés d'énumérations.
- 🛡️ **Analyse par règles YARA**  
  Analysez un fichier entier ou une plage sélectionnée avec des fichiers et dossiers de règles `.yar` / `.yara` pour détecter des signatures et motifs personnalisés. Activez ou désactivez les règles, filtrez et triez les résultats, consultez les balises et métadonnées et sautez directement à chaque correspondance dans l'éditeur.
- ✂️ **Sauts de ligne logiques personnalisés**  
  Coupez les lignes librement aux frontières naturelles des paquets ou enregistrements au lieu d'être figé dans une grille fixe de 16 octets, et joignez ou réinitialisez facilement vos sauts personnalisés à tout moment.
- 🔍 **Inspecteur de données en temps réel**  
  Consultez instantanément les octets sélectionnés décodés en entiers (petit/grand boutiste), nombres à virgule flottante, horodatages Unix, bits binaires et caractères texte.
- 📊 **Carte visuelle 2D et vue d'entropie**  
  Visualisez un fichier entier sous forme de carte 2D avec des modes niveaux de gris, catégories d'octets et arc-en-ciel pour repérer en un coup d'œil segments de code, sections compressées et données chiffrées.
- 📦 **Recherche de flux compressés et extraction de sélection**  
  Trouvez automatiquement les flux Zlib, Gzip et Zstd intégrés, sautez directement vers chacun d'eux et ouvrez le contenu décompressé dans un nouvel onglet modifiable — ou décompressez toute plage sélectionnée (Zlib, Gzip, Raw Deflate, Zstd ou Base64) directement dans un nouvel onglet.
- ⚖️ **Diff binaire côte à côte synchronisé et export de rapport HTML**  
  Comparez deux fichiers binaires côte à côte avec défilement synchronisé, compteurs de différences et mise en évidence claire, et exportez des rapports HTML autonomes faciles à partager avec mises en page, thèmes, sommes de contrôle et contrôles interactifs personnalisables.
- 📝 **Bloc-notes intégré**  
  Notez vos idées, consignez vos découvertes et prenez des notes directement à côté des données binaires sans quitter votre espace d'analyse.
- 🌐 **Plus de 40 encodages de texte**  
  Décodez et recherchez des chaînes en UTF-8, UTF-16, Shift-JIS, EUC-JP, GB18030, Big5, variantes ISO-8859, pages de code Windows et jeux de caractères hérités.
- 📋 **Exports riches « Copier en tant que »**  
  Exportez rapidement vos sélections en tableaux C/C++, tableaux Rust, tableaux JSON, chaînes Base64, flux hexadécimaux, texte imprimable ou dumps hexadécimaux formatés.
- 🎯 **Aller à l'adresse et sélection de plage**  
  Sautez à n'importe quel décalage (hexadécimal, décimal, relatif ou pourcentage) ou sélectionnez des plages d'adresses (par ex. `0x20..0x1ff`).
- ⌨️ **Raccourcis inspirés de Vim**  
  Naviguez sans effort avec `h`/`j`/`k`/`l`, étendez les sélections avec `Shift` et recherchez des motifs hexadécimaux, du texte et des expressions régulières avec `/`.

---

## 📸 Présentation des fonctionnalités

### 🧬 Analyse binaire Kaitai Struct et Protocol Buffers
Chargez des définitions Kaitai Struct (`.ksy`) à la volée ou décodez des flux wire Protocol Buffers (avec schémas `.proto` facultatifs) pour inspecter les champs, décalages, libellés d'énumérations et structures imbriquées directement mappés sur les octets bruts.

<p align="center">
  <img src="docs/images/structure.png" alt="Analyse Kaitai Struct" width="850" style="border-radius: 6px;" />
</p>

### 📊 Carte visuelle 2D / Inspection d'entropie
Repérez les motifs d'octets, les frontières de compression et les blocs chiffrés grâce aux cartes de chaleur 2D et aux palettes personnalisées.

<p align="center">
  <img src="docs/images/visual_map.png" alt="Carte visuelle 2D" width="850" style="border-radius: 6px;" />
</p>

### ⚖️ Comparaison binaire côte à côte (Diff) et export HTML
Vérifiez les correctifs de firmware, inspectez les mutations de fichiers et suivez les différences binaires grâce au diff synchronisé à double panneau, ou générez des rapports HTML autonomes partageables (via la fenêtre GUI ou la CLI headless) avec repliage de contexte configurable, dispositions, thème lié à l'application ou thème `xvw` personnalisé, sommes de contrôle et contrôles interactifs activables.

<p align="center">
  <img src="docs/images/diff.png" alt="Vue Diff binaire" width="850" style="border-radius: 6px;" />
</p>

### 🔍 Inspecteur de données et décodeurs en temps réel
Décodez les valeurs à la volée dans de multiples représentations numériques et textuelles avec boutisme configurable.

<p align="center">
  <img src="docs/images/inspector.png" alt="Inspecteur de données" width="850" style="border-radius: 6px;" />
</p>

---

## 🚀 Démarrage rapide

### Installation

#### Binaires précompilés (Recommandé)

Téléchargez la dernière version pour votre système d'exploitation sur la page [Releases](https://github.com/funap/xvw/releases) :

- **macOS** (`.dmg`) :
  1. Téléchargez `xvw-<version>-aarch64-apple-darwin.dmg`.
  2. Ouvrez l'image disque et glissez **`xvw.app`** dans votre dossier **Applications**.
  
> [!TIP]
> **macOS : « « xvw » est endommagé et ne peut pas être ouvert »**  
> Si macOS Gatekeeper bloque l'application avec un avertissement indiquant qu'elle est « endommagée », c'est parce que les versions open source ne sont pas notariées via le programme développeur payant d'Apple. Le binaire est parfaitement sûr et intact.  
> Pour autoriser l'exécution de `xvw`, ouvrez le **Terminal** et lancez :
> ```bash
> xattr -cr /Applications/xvw.app
> ```
> *(Vous pouvez également effectuer un **Contrôle-clic** (clic droit) sur `xvw.app` dans le Finder, choisir **Ouvrir**, puis cliquer sur **Ouvrir** dans la boîte de confirmation.)*

- **Linux** (`.deb` / `.rpm`) :
  - **Debian / Ubuntu** : `sudo dpkg -i xvw_<version>_linux_amd64.deb`
  - **Fedora / RHEL** : `sudo rpm -i xvw-<version>-1.linux.x86_64.rpm`
- **Windows** (`.zip`) :
  - Téléchargez et extrayez `xvw-<version>-x86_64-pc-windows-msvc.zip`, puis lancez `xvw.exe`.

#### Compiler depuis les sources

##### Prérequis

- **Rust** (édition 2024 / dernière version stable)  
  Installez via [rustup.rs](https://rustup.rs/) :
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```

##### Compilation et exécution

```bash
# Cloner le dépôt
git clone https://github.com/funap/xvw.git
cd xvw

# Compiler et exécuter
cargo run --release
```

### Utilisation en ligne de commande

`xvw` dispose d'une interface CLI puissante permettant de lancer directement votre flux d'analyse ou de générer des rapports diff en mode headless :

```bash
# Ouvrir un fichier binaire spécifique
xvw path/to/binary_file.bin

# Ouvrir un dossier de projet / espace de travail
xvw --folder path/to/folder

# Ouvrir un fichier et appliquer automatiquement une définition Kaitai Struct
xvw firmware.bin --ksy specs/firmware.ksy

# Comparer deux fichiers binaires côte à côte
xvw --diff original.bin patched.bin

# Exporter un rapport diff HTML autonome en mode headless (hérite des valeurs par défaut des Paramètres)
xvw --diff original.bin patched.bin --export-html diff-report.html

# Exporter un rapport HTML statique unifié avec le thème Tokyo Night sans JavaScript intégré
xvw --diff a.bin b.bin --export-html report.html \
  --diff-layout unified --diff-theme "Tokyo Night" --diff-no-interactive

# Ouvrir un fichier directement avec un panneau latéral précis
# (Options : files, strings, compression (ou zlib/gzip/zstd), structure, inspector, map, checksum, bookmarks, yara)
xvw binary.bin --panel map

# Afficher toutes les options CLI et les drapeaux d'export Diff HTML en mode headless
xvw --help
```

Principaux drapeaux d'export Diff HTML en mode headless (héritent par défaut de **Paramètres → EXPORT HTML DES DIFFÉRENCES**) :
- `--export-html <OUT.html>` / `--diff-html <OUT.html>` : génère le rapport sans lancer l'interface graphique
- `--diff-scope context|all`, `--diff-context <N>`, `--diff-max-rows <N>` (`0` = illimité)
- `--diff-layout side-by-side|unified`, `--diff-theme follow-app|<THEME_NAME>` (n'importe quel thème intégré `xvw`, par ex. `"Tokyo Night"`, `"Catppuccin Mocha"`, ou `light`/`dark`)
- `--diff-interactive` / `--diff-no-interactive`, `--diff-navigation` / `--diff-no-navigation`, `--diff-view-toggles` / `--diff-no-view-toggles` (sélecteur de disposition), `--diff-inspector` / `--diff-no-inspector`
- `--diff-checksums` / `--diff-no-checksums`, `--diff-text` / `--diff-no-text`, `--diff-full-paths` / `--diff-no-full-paths`, `--diff-inherit-display` / `--diff-standard-hex`, `--diff-encoding <NAME>`, `--diff-bytes-per-row <N>`, `--diff-open` / `--diff-no-open`

---

## ⌨️ Aide-mémoire des raccourcis clavier

### Navigation et édition

| Action | macOS | Linux / Windows |
|---|---|---|
| **Déplacer le curseur** | `h` / `j` / `k` / `l` ou Flèches | `h` / `j` / `k` / `l` ou Flèches |
| **Étendre la sélection** | `Shift + h/j/k/l` | `Shift + h/j/k/l` |
| **Aller au début du fichier** | `Cmd + Home` / `Home` | `Ctrl + Home` / `Home` |
| **Aller à la fin du fichier** | `Cmd + End` / `End` | `Ctrl + End` / `End` |
| **Aller à l'adresse / plage** | `Cmd + L` / `Ctrl + G` | `Ctrl + L` / `Ctrl + G` |
| **Basculer / Insérer un saut personnalisé** | `Enter` | `Enter` |
| **Réinitialiser les sauts dans la plage** | `Shift + Enter` | `Shift + Enter` |
| **Joindre les lignes** | `Cmd + J` | `Ctrl + J` |
| **Réinitialiser les sauts personnalisés** | `Cmd + Shift + Backspace` | `Ctrl + Shift + Backspace` |
| **Basculer Insertion / Écrasement** | `Option + Cmd + I` / `Insert` | `Insert` |

### Recherche et espace de travail

| Action | macOS | Linux / Windows |
|---|---|---|
| **Recherche (en ligne)** | `/` ou `Cmd + F` | `/` ou `Ctrl + F` |
| **Panneau de recherche (tout analyser)** | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| **Occurrence suivante / précédente** | `Cmd + G` / `Cmd + Shift + G` | `F3` / `Shift + F3` |
| **Boîte de dialogue d'ouverture de fichier** | `Cmd + O` | `Ctrl + O` |
| **Ouvrir un dossier** | `Cmd + Shift + O` | `Ctrl + Shift + O` |
| **Enregistrer / Enregistrer sous** | `Cmd + S` / `Cmd + Shift + S` | `Ctrl + S` / `Ctrl + Shift + S` |
| **Afficher/Masquer la barre latérale gauche** | `Cmd + B` | `Ctrl + B` |
| **Diviser l'éditeur (Droite / Bas)** | `Cmd + \` / `Cmd + Shift + D` | `Ctrl + \` / `Ctrl + Shift + D` |
| **Changer d'onglet** | `Cmd + 1` .. `Cmd + 9` | `Ctrl + 1` .. `Ctrl + 9` |
| **Charger Kaitai Struct (`.ksy`)** | `Cmd + Shift + K` | `Ctrl + Shift + K` |
| **Basculer la structure intégrée** | `Cmd + Shift + V` | `Ctrl + Shift + V` |
| **Copier en tant que dump Hex** | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| **Paramètres** | `Cmd + ,` | `Ctrl + ,` |

---

## 🌐 Encodages de texte pris en charge

Décodez et recherchez des données binaires grâce à la prise en charge intégrée de plus de 40 encodages de texte :

- **Unicode et ASCII** : UTF-8, UTF-16 LE, UTF-16 BE, ASCII
- **Japonais** : Shift-JIS (CP932 / Windows-31J), EUC-JP, ISO-2022-JP
- **Chinois et coréen** : GBK, GB18030, Big5, EUC-KR
- **Famille ISO-8859** : ISO-8859-1 à ISO-8859-16 (Latin 1–10, cyrillique, arabe, grec, hébreu, celte, etc.)
- **Pages de code Windows** : Windows-1250 à Windows-1258
- **Hérités et Mac** : KOI8-R, KOI8-U, Mac OS Roman, IBM866

---

## 🤝 Contribuer

Les contributions, signalements d'anomalies et demandes de fonctionnalités sont les bienvenus !

- 🐛 **Vous avez trouvé un bug ou une suggestion ?** Veuillez [ouvrir une issue](https://github.com/funap/xvw/issues) sur GitHub.
- 💡 **Vous souhaitez contribuer ?** Les pull requests sont toujours appréciées ! Merci de consulter les issues existantes ou de lancer une discussion avant d'entreprendre de gros changements architecturaux.

---

## 📄 Licence

Ce projet est distribué sous [Licence MIT](LICENSE).

- Thèmes issus de [gpui-kit](https://github.com/longbridge/gpui-kit).
- Icônes issues de [Lucide](https://lucide.dev).
