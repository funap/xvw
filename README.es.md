<div align="center">
<img src="assets/icons/xvw.svg" alt="xvw" width="200"/>

# xvw

### A hex editor for reverse engineering and binary analysis.

Un editor hexadecimal multiplataforma impulsado por el GPUI de Zed.

[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Português (Brasil)](README.pt-BR.md) | [Italiano](README.it.md)

<br />

Construido sobre **[GPUI](https://gpui.rs/)** (el framework de interfaz gráfica por GPU de alto rendimiento que impulsa a [Zed](https://zed.dev/)).  
Diseñado para ser ágil, intuitivo y versátil para ingeniería inversa, inspección de firmware y depuración de formatos binarios.

[![GitHub License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust Edition](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](https://www.rust-lang.org/)
[![GPUI Powered](https://img.shields.io/badge/powered%20by-GPUI-blueviolet.svg)](https://gpui.rs/)

<br />

<p align="center">
  <img src="docs/images/main.png" alt="Ventana principal de xvw" width="900" style="border-radius: 8px; box-shadow: 0 8px 30px rgba(0,0,0,0.3);" />
</p>

</div>

---

> [!NOTE]
> **En desarrollo activo**  
> `xvw` está en desarrollo activo, por lo que las funciones, especificaciones, interfaz, atajos de teclado y ajustes pueden cambiar significativamente sin previo aviso.  
> ¡Agradecemos tus comentarios, reportes de errores y contribuciones! No dudes en [abrir un issue](https://github.com/funap/xvw/issues) o enviar un pull request.

---

## ✨ Características principales

- ⚡ **Apertura instantánea de archivos de varios GB**  
  Abre al instante archivos de varios gigabytes e imágenes de disco con un consumo mínimo de memoria y un desplazamiento fluido y sin retrasos.
- 🧬 **Análisis interactivo con Kaitai Struct**  
  Carga definiciones de formato `.ksy` para explorar formatos binarios complejos (ZIP, ELF, Mach-O, PNG y más) con vista en árbol estructurada, resaltado por colores y valores decodificados.
- 📡 **Análisis de estructuras Protocol Buffers (Protobuf)**  
  Decodifica datos de Protocol Buffers desde cualquier desplazamiento o selección —incluso sin un esquema— eligiendo cómo interpretar cada campo. Carga archivos `.proto` para mostrar automáticamente nombres de campos, tipos, mensajes anidados y etiquetas de enumeraciones.
- 🛡️ **Escaneo con reglas YARA**  
  Escanea un archivo completo o un rango seleccionado con archivos y carpetas de reglas `.yar` / `.yara` para detectar firmas y patrones personalizados. Activa o desactiva reglas, filtra y ordena resultados, inspecciona etiquetas y metadatos y salta directamente a cada coincidencia en el editor.
- ✂️ **Saltos de línea lógicos personalizados**  
  Divide líneas libremente en los límites naturales de paquetes o registros en lugar de quedar atrapado en una cuadrícula fija de 16 bytes, y une líneas o restablece saltos personalizados cuando lo necesites.
- 🔍 **Inspector de datos en tiempo real**  
  Consulta los bytes seleccionados decodificados al instante como enteros (Little/Big Endian), números de punto flotante, marcas de tiempo Unix, bits binarios y caracteres de texto a la vez.
- 📊 **Mapa visual 2D y vista de entropía**  
  Visualiza un archivo completo como un mapa 2D con modos de escala de grises, categoría de bytes y arcoíris para identificar de un vistazo segmentos de código, secciones comprimidas y datos cifrados.
- 📦 **Búsqueda de flujos comprimidos y extracción de selección**  
  Encuentra automáticamente flujos Zlib, Gzip y Zstd incrustados, salta directamente a cada uno y abre el contenido descomprimido en una nueva pestaña editable, o descomprime cualquier rango seleccionado (Zlib, Gzip, Raw Deflate, Zstd o Base64) directamente en una nueva pestaña.
- ⚖️ **Comparación binaria lado a lado sincronizada (Diff) y exportación a informe HTML**  
  Compara dos archivos binarios lado a lado con desplazamiento sincronizado, contadores de diferencias y resaltado claro, y exporta informes HTML independientes listos para compartir con diseños, temas, sumas de verificación y controles interactivos de inspección personalizables.
- 📝 **Bloc de notas integrado**  
  Anota ideas, registra hallazgos y toma apuntes directamente junto a los datos binarios sin salir de tu espacio de trabajo.
- 🌐 **Más de 40 codificaciones de texto**  
  Decodifica y busca cadenas en UTF-8, UTF-16, Shift-JIS, EUC-JP, GB18030, Big5, variantes ISO-8859, páginas de códigos de Windows y conjuntos de caracteres heredados.
- 📋 **Exportaciones avanzadas con «Copiar como»**  
  Exporta selecciones rápidamente como arreglos de C/C++, arreglos de Rust, arreglos JSON, cadenas Base64, flujos hexadecimales, texto imprimible o volcados hexadecimales formateados.
- 🎯 **Ir a dirección y selección de rango**  
  Salta a cualquier desplazamiento (hexadecimal, decimal, relativo o porcentaje) o selecciona rangos de direcciones (p. ej., `0x20..0x1ff`).
- ⌨️ **Atajos de teclado inspirados en Vim**  
  Navega sin esfuerzo con `h`/`j`/`k`/`l`, amplía selecciones con `Shift` y busca patrones hexadecimales, texto y expresiones regulares con `/`.

---

## 📸 Muestra de funciones

### 🧬 Análisis binario con Kaitai Struct y Protocol Buffers
Carga definiciones Kaitai Struct (`.ksy`) sobre la marcha o decodifica flujos wire de Protocol Buffers (con esquemas `.proto` opcionales) para inspeccionar campos, desplazamientos, etiquetas de enumeraciones y estructuras anidadas directamente sobre los bytes sin procesar.

<p align="center">
  <img src="docs/images/structure.png" alt="Análisis con Kaitai Struct" width="850" style="border-radius: 6px;" />
</p>

### 📊 Mapa visual 2D / Inspección de entropía
Detecta patrones de bytes, límites de compresión y bloques cifrados mediante mapas de calor 2D y modos de paleta personalizados.

<p align="center">
  <img src="docs/images/visual_map.png" alt="Mapa visual 2D" width="850" style="border-radius: 6px;" />
</p>

### ⚖️ Comparación binaria lado a lado (Diff) y exportación HTML
Verifica parches de firmware, inspecciona mutaciones de archivos y rastrea diferencias binarias con comparación sincronizada de doble panel, o genera informes HTML independientes fáciles de compartir (mediante modal GUI o CLI sin interfaz) con plegado de contexto configurable, diseños, tema vinculado a la app o personalizado de `xvw`, sumas de verificación y controles interactivos opcionales.

<p align="center">
  <img src="docs/images/diff.png" alt="Vista de diferencias binarias" width="850" style="border-radius: 6px;" />
</p>

### 🔍 Inspector de datos y decodificadores en tiempo real
Decodifica valores al instante en múltiples representaciones numéricas y de texto con orden de bytes (endianness) configurable.

<p align="center">
  <img src="docs/images/inspector.png" alt="Inspector de datos" width="850" style="border-radius: 6px;" />
</p>

---

## 🚀 Primeros pasos

### Instalación

#### Binarios precompilados (Recomendado)

Descarga la última versión para tu sistema operativo desde la página de [Releases](https://github.com/funap/xvw/releases):

- **macOS** (`.dmg`):
  1. Descarga `xvw-<version>-aarch64-apple-darwin.dmg`.
  2. Abre la imagen de disco y arrastra **`xvw.app`** a la carpeta **Aplicaciones (Applications)**.
  
> [!TIP]
> **macOS: «“xvw” está dañado y no se puede abrir»**  
> Si macOS Gatekeeper bloquea la aplicación con una advertencia de que está «dañada», se debe a que las versiones de código abierto no están notarizadas a través del programa de desarrolladores de pago de Apple. El binario es completamente seguro e íntegro.  
> Para permitir que `xvw` se ejecute, abre **Terminal** y ejecuta:
> ```bash
> xattr -cr /Applications/xvw.app
> ```
> *(También puedes hacer **Control-clic** (clic derecho) en `xvw.app` en Finder, seleccionar **Abrir** y hacer clic en **Abrir** en el cuadro de confirmación).*

- **Linux** (`.deb` / `.rpm`):
  - **Debian / Ubuntu**: `sudo dpkg -i xvw_<version>_linux_amd64.deb`
  - **Fedora / RHEL**: `sudo rpm -i xvw-<version>-1.linux.x86_64.rpm`
- **Windows** (`.zip`):
  - Descarga y extrae `xvw-<version>-x86_64-pc-windows-msvc.zip` y ejecuta `xvw.exe`.

#### Compilar desde el código fuente

##### Requisitos previos

- **Rust** (edición 2024 / última versión estable)  
  Instálalo mediante [rustup.rs](https://rustup.rs/):
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```

##### Compilar y ejecutar

```bash
# Clonar el repositorio
git clone https://github.com/funap/xvw.git
cd xvw

# Compilar y ejecutar
cargo run --release
```

### Uso desde la línea de comandos

`xvw` incluye una potente interfaz CLI que te permite iniciar directamente tu flujo de análisis o generar informes de diferencias sin abrir la interfaz gráfica:

```bash
# Abrir un archivo binario específico
xvw path/to/binary_file.bin

# Abrir una carpeta de proyecto / espacio de trabajo
xvw --folder path/to/folder

# Abrir un archivo y aplicar automáticamente una definición Kaitai Struct
xvw firmware.bin --ksy specs/firmware.ksy

# Comparar dos archivos binarios lado a lado
xvw --diff original.bin patched.bin

# Exportar un informe HTML independiente de diferencias en modo sin interfaz (hereda los valores predeterminados de Ajustes)
xvw --diff original.bin patched.bin --export-html diff-report.html

# Exportar un informe HTML estático unificado con tema Tokyo Night sin JavaScript incrustado
xvw --diff a.bin b.bin --export-html report.html \
  --diff-layout unified --diff-theme "Tokyo Night" --diff-no-interactive

# Abrir un archivo directamente con un panel lateral específico
# (Opciones: files, strings, compression (o zlib/gzip/zstd), structure, inspector, map, checksum, bookmarks, yara)
xvw binary.bin --panel map

# Mostrar todas las opciones CLI y las banderas de exportación HTML sin interfaz
xvw --help
```

Banderas comunes para exportación HTML de diferencias sin interfaz (usan por defecto **Ajustes → EXPORTACIÓN HTML DE DIFERENCIAS**):
- `--export-html <OUT.html>` / `--diff-html <OUT.html>`: genera el informe sin iniciar la interfaz gráfica
- `--diff-scope context|all`, `--diff-context <N>`, `--diff-max-rows <N>` (`0` = sin límite)
- `--diff-layout side-by-side|unified`, `--diff-theme follow-app|<THEME_NAME>` (cualquier tema integrado de `xvw`, p. ej. `"Tokyo Night"`, `"Catppuccin Mocha"`, o `light`/`dark`)
- `--diff-interactive` / `--diff-no-interactive`, `--diff-navigation` / `--diff-no-navigation`, `--diff-view-toggles` / `--diff-no-view-toggles` (selector de diseño), `--diff-inspector` / `--diff-no-inspector`
- `--diff-checksums` / `--diff-no-checksums`, `--diff-text` / `--diff-no-text`, `--diff-full-paths` / `--diff-no-full-paths`, `--diff-inherit-display` / `--diff-standard-hex`, `--diff-encoding <NAME>`, `--diff-bytes-per-row <N>`, `--diff-open` / `--diff-no-open`

---

## ⌨️ Hoja de referencia de atajos de teclado

### Navegación y edición

| Acción | macOS | Linux / Windows |
|---|---|---|
| **Mover cursor** | `h` / `j` / `k` / `l` o Flechas | `h` / `j` / `k` / `l` o Flechas |
| **Ampliar selección** | `Shift + h/j/k/l` | `Shift + h/j/k/l` |
| **Ir al inicio del archivo** | `Cmd + Home` / `Home` | `Ctrl + Home` / `Home` |
| **Ir al final del archivo** | `Cmd + End` / `End` | `Ctrl + End` / `End` |
| **Ir a dirección / rango** | `Cmd + L` / `Ctrl + G` | `Ctrl + L` / `Ctrl + G` |
| **Alternar / Insertar salto personalizado** | `Enter` | `Enter` |
| **Restablecer saltos en el rango** | `Shift + Enter` | `Shift + Enter` |
| **Unir líneas** | `Cmd + J` | `Ctrl + J` |
| **Restablecer saltos personalizados** | `Cmd + Shift + Backspace` | `Ctrl + Shift + Backspace` |
| **Alternar modo Insertar / Sobrescribir** | `Option + Cmd + I` / `Insert` | `Insert` |

### Búsqueda y espacio de trabajo

| Acción | macOS | Linux / Windows |
|---|---|---|
| **Búsqueda (en línea)** | `/` o `Cmd + F` | `/` o `Ctrl + F` |
| **Panel de búsqueda (escanear todo)** | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| **Coincidencia siguiente / anterior** | `Cmd + G` / `Cmd + Shift + G` | `F3` / `Shift + F3` |
| **Diálogo de abrir archivo** | `Cmd + O` | `Ctrl + O` |
| **Abrir carpeta** | `Cmd + Shift + O` | `Ctrl + Shift + O` |
| **Guardar / Guardar como** | `Cmd + S` / `Cmd + Shift + S` | `Ctrl + S` / `Ctrl + Shift + S` |
| **Alternar barra lateral izquierda** | `Cmd + B` | `Ctrl + B` |
| **Dividir editor (Derecha / Abajo)** | `Cmd + \` / `Cmd + Shift + D` | `Ctrl + \` / `Ctrl + Shift + D` |
| **Cambiar pestañas** | `Cmd + 1` .. `Cmd + 9` | `Ctrl + 1` .. `Ctrl + 9` |
| **Cargar Kaitai Struct (`.ksy`)** | `Cmd + Shift + K` | `Ctrl + Shift + K` |
| **Alternar estructura en línea** | `Cmd + Shift + V` | `Ctrl + Shift + V` |
| **Copiar como volcado Hex** | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| **Ajustes** | `Cmd + ,` | `Ctrl + ,` |

---

## 🌐 Codificaciones de texto compatibles

Decodifica y busca datos binarios con soporte integrado para más de 40 codificaciones de texto:

- **Unicode y ASCII**: UTF-8, UTF-16 LE, UTF-16 BE, ASCII
- **Japonés**: Shift-JIS (CP932 / Windows-31J), EUC-JP, ISO-2022-JP
- **Chino y coreano**: GBK, GB18030, Big5, EUC-KR
- **Familia ISO-8859**: ISO-8859-1 a ISO-8859-16 (Latin 1–10, cirílico, árabe, griego, hebreo, celta, etc.)
- **Páginas de códigos de Windows**: Windows-1250 a Windows-1258
- **Heredadas y Mac**: KOI8-R, KOI8-U, Mac OS Roman, IBM866

---

## 🤝 Contribuciones

¡Las contribuciones, reportes de errores y solicitudes de funciones son muy bienvenidos!

- 🐛 **¿Encontraste un error o tienes una sugerencia?** Por favor, [abre un issue](https://github.com/funap/xvw/issues) en GitHub.
- 💡 **¿Quieres contribuir?** ¡Los pull requests siempre se agradecen! Revisa los issues existentes o inicia una discusión antes de realizar cambios arquitectónicos importantes.

---

## 📄 Licencia

Este proyecto está licenciado bajo la [Licencia MIT](LICENSE).

- Temas de [gpui-kit](https://github.com/longbridge/gpui-kit).
- Iconos de [Lucide](https://lucide.dev).
