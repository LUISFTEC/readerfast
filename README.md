# ReaderFast (Rust)

Lector ultrarrápido escrito en **Rust** para leer texto, documentos **PDF** e imágenes (**OCR**) en voz alta con voces neuronales locales **Piper TTS**, disponible de forma nativa para **Windows** y **Linux**.

## Características

- **100% nativo en Rust**: arranque instantáneo, consumo mínimo de memoria y síntesis neuronal local hasta ~17× más rápida que el tiempo real con proceso Piper residente.
- **Multiplataforma real**: binarios nativos e instaladores para **Windows x64** y **Linux x86_64**.
- **Lectura inteligente**:
  - Segmentación por frases respetando abreviaturas en español (`Dr.`, `Av.`, `pág.`, `etc.`).
  - Resaltado en tiempo real sincronizado por muestra de audio y desplazamiento automático.
  - Clic en cualquier frase para saltar directamente a ese punto.
  - Control de velocidad (`0.75×` a `1.50×`), pausa/reanudación, frase anterior/siguiente y control de volumen.
- **PDF, imágenes (OCR) y portapapeles inteligente**:
  - Extracción nativa de PDF en Rust (sin dependencias externas para PDFs de texto) con soporte OCR automático para PDFs escaneados y fotos (si Tesseract está instalado).
  - Arrastrar y soltar archivos directamente en la ventana.
  - Pegado inteligente desde el portapapeles (detecta imágenes para OCR o limpia texto copiado).
  - Limpieza automática de guiones de salto de línea, ligaduras, números de página y expansión de símbolos (`%`, `°C`, `°F`, URLs).
- **Voces y diseño**:
  - Descarga automática en un clic del motor Piper y voces neuronales en español (`Español México · Claude Alta`, `Español España · Davefx Media`, `English US · Lessac`) desde la propia aplicación.
  - Temas **Claro**, **Oscuro** y **Sepia**, además de tamaño de letra ajustable (`A−` / `Normal` / `A+`).

---

## Descarga e instalación

Ve a la página de **[Releases de ReaderFast](https://github.com/LUISFTEC/readerfast/releases/latest)** y elige tu sistema operativo:

### Windows (64-bit)

1. **Instalador automático (recomendado):**
   - Descarga `ReaderFast-Setup-v1.0.0-windows-x64.exe` y ejecútalo.
   - Instala ReaderFast y el motor Piper (no requiere permisos de administrador) y crea los accesos directos en el Escritorio y el Menú Inicio.
2. **Versión portable (ZIP):**
   - Descarga `readerfast-v1.0.0-windows-x86_64.zip`, descomprímelo y abre `readerfast.exe`.
3. **Instalación rápida por PowerShell:**
   ```powershell
   irm https://raw.githubusercontent.com/LUISFTEC/readerfast/main/packaging/windows/install-windows.ps1 | iex
   ```

*(Opcional en Windows para OCR de fotos/PDFs escaneados: instala [Tesseract OCR para Windows](https://github.com/UB-Mannheim/tesseract/wiki).)*

### Linux (64-bit)

1. **Ubuntu / Debian / Linux Mint (`.deb`):**
   ```bash
   sudo apt install ./readerfast_1.0.0_amd64.deb
   ```
2. **Cualquier distribución Linux (`.tar.gz`, sin `sudo`):**
   ```bash
   tar -xzf readerfast-v1.0.0-linux-x86_64.tar.gz
   cd readerfast
   ./install.sh
   ```
3. **Instalación en un comando:**
   ```bash
   curl -fsSL https://raw.githubusercontent.com/LUISFTEC/readerfast/main/packaging/linux/install-linux.sh | bash
   ```

*(Opcional en Linux para OCR de fotos/PDFs escaneados: `sudo apt install tesseract-ocr tesseract-ocr-spa poppler-utils`.)*

---

## Compilar desde código fuente

Requisitos: [Rust](https://rustup.rs/) (stable). En Linux instala además `libasound2-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev pkg-config`.

```bash
git clone https://github.com/LUISFTEC/readerfast.git
cd readerfast
cargo build --release
./target/release/readerfast
```

## Atajos de teclado

- `Ctrl + O`: Abrir PDF, foto o archivo de texto
- `Espacio`: Pausar / reanudar durante la lectura
- `←` / `→`: Frase anterior / siguiente
- `Esc`: Detener lectura
