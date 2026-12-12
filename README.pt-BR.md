<div align="center">
<img src="assets/icons/xvw.svg" alt="xvw" width="200"/>

# xvw

### A hex editor for reverse engineering and binary analysis.

Um editor hexadecimal multiplataforma impulsionado pelo GPUI do Zed.

[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Português (Brasil)](README.pt-BR.md) | [Italiano](README.it.md)

<br />

Construído com **[GPUI](https://gpui.rs/)** (o framework de interface GPU de alto desempenho que impulsiona o [Zed](https://zed.dev/)).  
Projetado para ser ágil, intuitivo e versátil para engenharia reversa, inspeção de firmware e depuração de formatos binários.

[![GitHub License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust Edition](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](https://www.rust-lang.org/)
[![GPUI Powered](https://img.shields.io/badge/powered%20by-GPUI-blueviolet.svg)](https://gpui.rs/)

<br />

<p align="center">
  <img src="docs/images/main.png" alt="Janela principal do xvw" width="900" style="border-radius: 8px; box-shadow: 0 8px 30px rgba(0,0,0,0.3);" />
</p>

</div>

---

> [!NOTE]
> **Em desenvolvimento ativo**  
> O `xvw` está em desenvolvimento ativo, e recursos, especificações, interface, atalhos de teclado e configurações podem sofrer alterações significativas sem aviso prévio.  
> Feedbacks, relatos de bugs e contribuições são muito bem-vindos! Fique à vontade para [abrir uma issue](https://github.com/funap/xvw/issues) ou enviar um pull request.

---

## ✨ Recursos em destaque

- ⚡ **Carregamento instantâneo de arquivos de vários GB**  
  A E/S mapeada em memória (`memmap2`) permite abrir instantaneamente arquivos de gigabytes e dumps de disco com consumo mínimo de RAM e zero atrasos.
- 🧬 **Análise interativa com Kaitai Struct**  
  Carregue definições de formato `.ksy` em tempo de execução para dissecar formatos binários complexos (ZIP, ELF, Mach-O, PNG etc.) com navegação em árvore estruturada, destaques coloridos inline e valores analisados.
- 📡 **Análise de estruturas Protocol Buffers (Protobuf)**  
  Mude para o modo **Protobuf** no painel **Estrutura** para decodificar fluxos wire brutos a partir de qualquer offset inicial (ou do cursor/intervalo selecionado), com seleção interativa de tipo por campo (`int`/`sint`/`uint`/`bool`/`fixed`/`float`/`string`/`bytes`/`message`/`packed`). Carregue esquemas `.proto` (com suporte a `import` transitivo e Well-Known Types integrados) para preencher automaticamente nomes de campos, tipos, mensagens raiz e rótulos de enums.
- ✂️ **Quebras de linha lógicas personalizadas**  
  Pressione `Enter` em qualquer ponto para quebrar linhas nas fronteiras naturais de pacotes ou registros, sem ficar preso a uma grade rígida de 16 bytes. Pressione `Enter` novamente no início de uma linha para reverter a quebra, ou `Shift+Enter` para remover todas as quebras personalizadas no intervalo selecionado. Pressione `Cmd+J` / `Ctrl+J` para unir linhas novamente.
- 🔍 **Inspetor de dados em tempo real**  
  Inspecione qualquer byte ou seleção decodificados simultaneamente em `i8`–`i64`, `u8`–`u64` (Little/Big Endian), `f32`/`f64`, timestamps Unix, bits binários e representações de caracteres.
- 📊 **Mapa visual 2D e visão de entropia**  
  Renderize valores de bytes como um bitmap 2D com modos em escala de cinza, categoria de bytes e arco-íris para identificar visualmente segmentos de código, seções comprimidas e payloads criptografados.
- 📦 **Busca de fluxos comprimidos e extração de seleção (Zlib, Gzip, Raw Deflate, Zstd e Base64)**  
  Selecione **Zlib**, **Gzip** ou **Zstd** no painel **Compressão** para escanear binários em busca de fluxos comprimidos embutidos (com verificação de checksum Adler-32 / CRC-32 & ISIZE / XXH64), ordenar resultados por endereço, tamanho ou prévia, saltar diretamente para cada fluxo e abrir o payload descomprimido em uma nova aba editável — ou clique com o botão direito em qualquer intervalo de bytes selecionado (ou abra o menu **Análise**) e escolha **Descomprimir seleção** (**Zlib**, **Gzip**, **Raw Deflate**, **Zstd** ou **Base64**) para extrair diretamente em uma nova aba de buffer.
- ⚖️ **Diff lado a lado sincronizado e exportação de relatório HTML**  
  Compare dois arquivos binários lado a lado com rolagem sincronizada, contadores de diferenças e destaques claros de alterações, e exporte comparações como relatórios HTML5 autossuficientes por meio de um modal de opções (com padrões persistentes em **Configurações → EXPORTAÇÃO DE DIFF EM HTML**), com suporte a layouts Lado a lado/Unificado, Seguir tema do aplicativo ou qualquer tema integrado do `xvw`, recursos JS interativos inline opcionais (navegação, alternador de layout, inspetor de bytes), checksums SHA-256/CRC32 e folhas de estilo para impressão.
- 📝 **Bloco de notas integrado**  
  Anote ideias, registre descobertas e faça observações diretamente ao lado dos dados binários sem sair do seu espaço de análise.
- 🌐 **Mais de 40 codificações de texto**  
  Decodifique e pesquise strings em UTF-8, UTF-16, Shift-JIS, EUC-JP, GB18030, Big5, variantes ISO-8859, páginas de código do Windows e conjuntos de caracteres legados.
- 📋 **Exportações completas em «Copiar como»**  
  Exporte seleções rapidamente como arrays C/C++, arrays Rust, arrays JSON, strings Base64, fluxos Hex, texto imprimível ou dumps Hex formatados.
- 🎯 **Ir para endereço e seleção de intervalo**  
  Salte para qualquer offset (hexadecimal, decimal, relativo ou porcentagem) ou selecione intervalos de endereços (por exemplo, `0x20..0x1ff`).
- ⌨️ **Atalhos inspirados no Vim**  
  Navegue com fluidez usando `h`/`j`/`k`/`l`, expanda seleções com modificadores `Shift` e pesquise com `/` padrões hexadecimais, texto e expressões regulares.

---

## 📸 Demonstração de recursos

### 🧬 Análise binária com Kaitai Struct e Protocol Buffers
Carregue definições Kaitai Struct (`.ksy`) em tempo real ou decodifique fluxos wire de Protocol Buffers (com esquemas `.proto` opcionais) para inspecionar campos, offsets, rótulos de enums e estruturas aninhadas mapeadas diretamente sobre os bytes brutos.

<p align="center">
  <img src="docs/images/structure.png" alt="Análise com Kaitai Struct" width="850" style="border-radius: 6px;" />
</p>

### 📊 Mapa visual 2D / Inspeção de entropia
Identifique padrões de bytes, fronteiras de compressão e blocos criptografados com mapas de calor 2D e modos de paleta personalizados.

<p align="center">
  <img src="docs/images/visual_map.png" alt="Mapa visual 2D" width="850" style="border-radius: 6px;" />
</p>

### ⚖️ Comparação binária lado a lado (Diff) e exportação HTML
Verifique patches de firmware, inspecione mutações de arquivos e acompanhe diferenças binárias com diff sincronizado em painel duplo, ou gere relatórios HTML autossuficientes e compartilháveis (via modal GUI ou CLI headless) com recolhimento de contexto configurável, layouts, tema vinculado ao aplicativo ou tema `xvw` personalizado, checksums e controles interativos opcionais.

<p align="center">
  <img src="docs/images/diff.png" alt="Visualização de Diff binário" width="850" style="border-radius: 6px;" />
</p>

### 🔍 Inspetor de dados e decodificadores em tempo real
Decodifique valores instantaneamente em múltiplas representações numéricas e de texto com endianness configurável.

<p align="center">
  <img src="docs/images/inspector.png" alt="Inspetor de dados" width="850" style="border-radius: 6px;" />
</p>

---

## 🚀 Primeiros passos

### Instalação

#### Binários pré-compilados (Recomendado)

Baixe a versão mais recente para o seu sistema operacional na página de [Releases](https://github.com/funap/xvw/releases):

- **macOS** (`.dmg`):
  1. Baixe `xvw-<version>-aarch64-apple-darwin.dmg`.
  2. Abra a imagem de disco e arraste **`xvw.app`** para a pasta **Aplicativos (Applications)**.
  
> [!TIP]
> **macOS: «“xvw” está danificado e não pode ser aberto»**  
> Se o macOS Gatekeeper bloquear o aplicativo com um aviso de «danificado», isso ocorre porque lançamentos de código aberto não são notarizados pelo programa pago de desenvolvedores da Apple. O binário é totalmente seguro e íntegro.  
> Para permitir que o `xvw` seja executado, abra o **Terminal** e execute:
> ```bash
> xattr -cr /Applications/xvw.app
> ```
> *(Como alternativa, clique com **Control + clique** (botão direito) em `xvw.app` no Finder, selecione **Abrir** e clique em **Abrir** na caixa de confirmação.)*

- **Linux** (`.deb` / `.rpm`):
  - **Debian / Ubuntu**: `sudo dpkg -i xvw_<version>_linux_amd64.deb`
  - **Fedora / RHEL**: `sudo rpm -i xvw-<version>-1.linux.x86_64.rpm`
- **Windows** (`.zip`):
  - Baixe e extraia `xvw-<version>-x86_64-pc-windows-msvc.zip` e execute `xvw.exe`.

#### Compilar a partir do código-fonte

##### Pré-requisitos

- **Rust** (edição 2024 / versão estável mais recente)  
  Instale via [rustup.rs](https://rustup.rs/):
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```

##### Compilar e executar

```bash
# Clonar o repositório
git clone https://github.com/funap/xvw.git
cd xvw

# Compilar e executar
cargo run --release
```

### Uso pela linha de comando

O `xvw` conta com uma interface CLI poderosa que permite iniciar diretamente no seu fluxo de análise ou gerar relatórios de diff em modo headless:

```bash
# Abrir um arquivo binário específico
xvw path/to/binary_file.bin

# Abrir uma pasta de projeto / espaço de trabalho
xvw --folder path/to/folder

# Abrir um arquivo e aplicar automaticamente uma definição Kaitai Struct
xvw firmware.bin --ksy specs/firmware.ksy

# Comparar dois arquivos binários lado a lado
xvw --diff original.bin patched.bin

# Exportar um relatório HTML de diff autossuficiente em modo headless (herda os padrões das Configurações)
xvw --diff original.bin patched.bin --export-html diff-report.html

# Exportar um relatório HTML estático unificado no tema Tokyo Night sem JavaScript embutido
xvw --diff a.bin b.bin --export-html report.html \
  --diff-layout unified --diff-theme "Tokyo Night" --diff-no-interactive

# Abrir um arquivo diretamente com um painel lateral específico
# (Opções: files, strings, compression (ou zlib/gzip/zstd), structure, inspector, map, checksum, bookmarks)
xvw binary.bin --panel map

# Exibir todas as opções CLI e flags de exportação Diff HTML headless
xvw --help
```

Flags comuns para exportação Diff HTML headless (usam como padrão **Configurações → EXPORTAÇÃO DE DIFF EM HTML**):
- `--export-html <OUT.html>` / `--diff-html <OUT.html>`: gera o relatório em modo headless sem abrir a GUI
- `--diff-scope context|all`, `--diff-context <N>`, `--diff-max-rows <N>` (`0` = ilimitado)
- `--diff-layout side-by-side|unified`, `--diff-theme follow-app|<THEME_NAME>` (qualquer tema integrado do `xvw`, ex.: `"Tokyo Night"`, `"Catppuccin Mocha"`, ou `light`/`dark`)
- `--diff-interactive` / `--diff-no-interactive`, `--diff-navigation` / `--diff-no-navigation`, `--diff-view-toggles` / `--diff-no-view-toggles` (alternador de layout), `--diff-inspector` / `--diff-no-inspector`
- `--diff-checksums` / `--diff-no-checksums`, `--diff-text` / `--diff-no-text`, `--diff-full-paths` / `--diff-no-full-paths`, `--diff-inherit-display` / `--diff-standard-hex`, `--diff-encoding <NAME>`, `--diff-bytes-per-row <N>`, `--diff-open` / `--diff-no-open`

---

## ⌨️ Guia rápido de atalhos de teclado

### Navegação e edição

| Ação | macOS | Linux / Windows |
|---|---|---|
| **Mover cursor** | `h` / `j` / `k` / `l` ou Setas | `h` / `j` / `k` / `l` ou Setas |
| **Expandir seleção** | `Shift + h/j/k/l` | `Shift + h/j/k/l` |
| **Ir para o início do arquivo** | `Cmd + Home` / `Home` | `Ctrl + Home` / `Home` |
| **Ir para o fim do arquivo** | `Cmd + End` / `End` | `Ctrl + End` / `End` |
| **Ir para endereço / intervalo** | `Cmd + L` / `Ctrl + G` | `Ctrl + L` / `Ctrl + G` |
| **Alternar / Inserir quebra personalizada** | `Enter` | `Enter` |
| **Redefinir quebras no intervalo** | `Shift + Enter` | `Shift + Enter` |
| **Unir linhas** | `Cmd + J` | `Ctrl + J` |
| **Redefinir quebras personalizadas** | `Cmd + Shift + Backspace` | `Ctrl + Shift + Backspace` |
| **Alternar Inserir / Sobrescrever** | `Option + Cmd + I` / `Insert` | `Insert` |

### Busca e espaço de trabalho

| Ação | macOS | Linux / Windows |
|---|---|---|
| **Busca (inline)** | `/` ou `Cmd + F` | `/` ou `Ctrl + F` |
| **Painel de busca (varrer tudo)** | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| **Próxima / Anterior ocorrência** | `Cmd + G` / `Cmd + Shift + G` | `F3` / `Shift + F3` |
| **Diálogo de abrir arquivo** | `Cmd + O` | `Ctrl + O` |
| **Abrir pasta** | `Cmd + Shift + O` | `Ctrl + Shift + O` |
| **Salvar / Salvar como** | `Cmd + S` / `Cmd + Shift + S` | `Ctrl + S` / `Ctrl + Shift + S` |
| **Alternar barra lateral esquerda** | `Cmd + B` | `Ctrl + B` |
| **Dividir editor (Direita / Abaixo)** | `Cmd + \` / `Cmd + Shift + D` | `Ctrl + \` / `Ctrl + Shift + D` |
| **Alternar abas** | `Cmd + 1` .. `Cmd + 9` | `Ctrl + 1` .. `Ctrl + 9` |
| **Carregar Kaitai Struct (`.ksy`)** | `Cmd + Shift + K` | `Ctrl + Shift + K` |
| **Alternar estrutura inline** | `Cmd + Shift + V` | `Ctrl + Shift + V` |
| **Copiar como dump Hex** | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| **Configurações** | `Cmd + ,` | `Ctrl + ,` |

---

## 🌐 Codificações de texto suportadas

Decodifique e pesquise dados binários com suporte integrado a mais de 40 codificações de texto:

- **Unicode e ASCII**: UTF-8, UTF-16 LE, UTF-16 BE, ASCII
- **Japonês**: Shift-JIS (CP932 / Windows-31J), EUC-JP, ISO-2022-JP
- **Chinês e coreano**: GBK, GB18030, Big5, EUC-KR
- **Família ISO-8859**: ISO-8859-1 a ISO-8859-16 (Latin 1–10, cirílico, árabe, grego, hebraico, celta etc.)
- **Páginas de código do Windows**: Windows-1250 a Windows-1258
- **Legadas e Mac**: KOI8-R, KOI8-U, Mac OS Roman, IBM866

---

## 🤝 Contribuindo

Contribuições, relatos de bugs e pedidos de recursos são muito bem-vindos!

- 🐛 **Encontrou um bug ou tem uma sugestão?** Por favor, [abra uma issue](https://github.com/funap/xvw/issues) no GitHub.
- 💡 **Quer contribuir?** Pull requests são sempre bem-vindos! Confira as issues existentes ou inicie uma discussão antes de fazer grandes alterações arquiteturais.

---

## 📄 Licença

Este projeto é licenciado sob a [Licença MIT](LICENSE).

- Temas de [gpui-kit](https://github.com/longbridge/gpui-kit).
- Ícones de [Lucide](https://lucide.dev).
