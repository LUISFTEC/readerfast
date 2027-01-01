# ReaderFast (Rust)

Lector ultrarrápido escrito en **Rust** para leer texto, documentos **PDF** e imágenes (**OCR**) en voz alta con voces neuronales locales **Piper TTS**, disponible de forma nativa para **Windows** y **Linux**.

## Características principales (v1.1.0)

- **100% nativo en Rust**: arranque instantáneo, consumo mínimo de memoria y síntesis neuronal local hasta ~17× más rápida que el tiempo real con proceso Piper residente.
- **13 voces neuronales descargables en un clic** (sin conexión tras la descarga):
  - **Español (6):** México (Claude Alta, Ald Media), Argentina (Daniela Alta), España (Davefx, Sharvard, Carlfm).
  - **Inglés (5):** US (Lessac High/Fast, Ryan High, Amy), UK (Alba).
  - **Portugués y Francés (2):** Brasil (Faber), Francia (Siwis).
- **Tema automático del sistema**: sigue el modo **Claro u Oscuro** de Windows y Linux (KDE/GNOME) automáticamente, más modos manuales **Claro**, **Oscuro** y **Sepia** con preferencias persistentes.
- **Integración con cualquier documento y app**:
  - **Atajo global `Ctrl+Alt+R`**: selecciona texto en cualquier programa (Word, PDF, navegador, VS Code…) y pulsa `Ctrl+Alt+R` para escucharlo al instante (`Ctrl+Alt+S` pausa/reanuda).
  - **Modo «Auto-leer Ctrl+C»**: actívalo y cualquier texto que copies en cualquier programa se leerá automáticamente.
  - **Mini reproductor flotante** siempre encima de otras ventanas.
  - **Extensión para navegadores** (`browser-extension/` para Vivaldi, Chrome, Edge, Brave): añade **«Leer con ReaderFast»** al clic derecho sobre cualquier texto web.
  - **Clic derecho en archivos**: los instaladores añaden **«Leer con ReaderFast»** para PDFs, fotos y archivos de texto en Windows Explorer y KDE Dolphin.
- **PDF, OCR y lectura sincronizada**:
  - Extracción nativa de PDF en Rust + soporte OCR para fotos y PDFs escaneados.
  - Resaltado en tiempo real sincronizado por muestra, clic en cualquier frase o en la barra de progreso para saltar, velocidad de `0.75×` a `1.75×`.

---

## Descarga e instalación

Ve a **[Releases de ReaderFast](https://github.com/LUISFTEC/readerfast/releases/latest)** y elige tu sistema operativo:

### Windows (64-bit)
- **Instalador automático (recomendado):** descarga `ReaderFast-Setup-v1.1.0-windows-x64.exe` (incluye Piper, menú contextual en Explorer y extensión del navegador; no requiere administrador).
- **Versión portable:** descarga `readerfast-v1.1.0-windows-x86_64.zip`, descomprímelo y abre `readerfast.exe`.
- **PowerShell en un comando:**
  ```powershell
  irm https://raw.githubusercontent.com/LUISFTEC/readerfast/main/packaging/windows/install-windows.ps1 | iex
  ```

### Linux (64-bit)
- **Ubuntu / Debian / Mint (`.deb`):**
  ```bash
  sudo apt install ./readerfast_1.1.0_amd64.deb
  ```
- **Cualquier distribución Linux (`.tar.gz`, sin `sudo`):**
  ```bash
  tar -xzf readerfast-v1.1.0-linux-x86_64.tar.gz && cd readerfast && ./install.sh
  ```
- **Instalación en un comando:**
  ```bash
  curl -fsSL https://raw.githubusercontent.com/LUISFTEC/readerfast/main/packaging/linux/install-linux.sh | bash
  ```

### Extensión de clic derecho en Vivaldi / Chrome / Edge / Brave
1. Abre `chrome://extensions` (o `vivaldi://extensions`).
2. Activa **Modo desarrollador**.
3. Pulsa **Cargar descomprimida** y selecciona la carpeta `browser-extension` incluida en la instalación.
4. Selecciona cualquier texto en una página web → clic derecho → **Leer con ReaderFast**.
