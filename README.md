<p align="center"><img src="assets/logo.png" alt="SonoRack" width="520"></p>

<p align="center"><b>Practicá y perfeccioná tu canto.</b><br>
Rack de efectos de voz gratis para Windows: afinador visual, pistas con cambio de tono y velocidad, loop A–B,<br>
grabador y efectos en tiempo real con ~11 ms de latencia.</p>

<p align="center">
  <a href="https://github.com/javiercaliz/SonoRack/releases/latest/download/SonoRack.exe"><b>⬇ Descargar SonoRack.exe</b></a> ·
  <a href="https://javiercaliz.github.io/SonoRack/">Sitio web</a> ·
  <a href="https://github.com/javiercaliz/SonoRack/releases">Versiones</a>
</p>

<p align="center"><img src="landing/img/app.webp" alt="Ventana de SonoRack" width="760"></p>

# SonoRack

Procesador de voz en tiempo real para Windows: conectás un micrófono, te ponés auriculares y cantás
con noise gate, ecualizador, compresor, de-esser, saturación, doubler, delay y reverb, encima de una pista de fondo.
Incluye afinador y grabador a WAV.

No necesita ASIO4ALL: usa **WASAPI**, que ya viene con Windows.

## Uso

1. Descargá y abrí `SonoRack.exe` (o compilalo: `target\release\sonorack.exe`).
2. Elegí el micrófono y la salida (si no, usa los predeterminados de Windows).
3. Encendé **MONITOR** con el botón de power de arriba a la izquierda. **Usá auriculares**: con parlantes
   el micrófono capta su propio sonido y se acopla (chillido).
4. Ajustá la **GANANCIA** para que el medidor IN quede en verde/amarillo cuando cantás fuerte.

Perillas: arrastrá arriba/abajo (Shift para ajuste fino), rueda del mouse, doble clic para volver al valor inicial.
**Idioma**: las banderas arriba a la derecha cambian entre español e inglés (la primera vez usa el idioma de Windows).
Cada efecto tiene su botón de power para activarlo o dejarlo en bypass. Clic en el nombre de una unidad para
plegarla; **TAMAÑO** (fila de presets) achica o agranda toda la interfaz (también Ctrl + / Ctrl −).

- **Canal**: al lado del micrófono elegís canal 1, canal 2 o 1 + 2 (para placas con varias entradas).
- **Afinador**: muestra la nota que cantás (DO, RE, MI… y A, B, C…), un gráfico de tu altura en los últimos
  5 segundos sobre carriles de notas (verde donde estás afinado) y cuántos cents estás arriba o abajo. La aguja
  marca el centro del vibrato y la franja, cuánto oscilás. Si sostenés ±5 cents, la nota se ilumina «AFINADO».
  No corrige la voz: sólo te muestra.
- **Pista de fondo**: TONO cambia la tonalidad en semitonos (±6) sin cambiar la velocidad; VELOCIDAD va de
  50 % a 150 % sin cambiar el tono (tarda un momento en procesar: «PROCESANDO…»). **A** y **B** marcan un
  tramo en la posición actual y **LOOP** lo repite; clic derecho en LOOP borra las marcas.
- **Grabador**: con MONITOR encendido, REC graba en WAV 24 bits en Música\SonoRack. Modos: VOZ + PISTA
  (un archivo), SOLO VOZ, o SEPARADOS (voz y pista en dos archivos para mezclar después). La voz se graba con
  efectos y sin el volumen MASTER.

**Presets**: GUARDAR guarda el sonido actual con un nombre. EXPORTAR… guarda «Este sonido» o «Todos mis presets»
en un archivo `.srpreset` para compartirlo o como copia de seguridad; IMPORTAR lo suma a tus presets (si el nombre
ya existe, agrega «(2)»). La ganancia del micrófono y el MASTER no cambian al cargar un preset.

La configuración, los dispositivos y tus presets se guardan en `%APPDATA%\SonoRack`.

SonoRack es **portable**: un solo `.exe` sin instalador ni dependencias (el runtime de C va incluido). Funciona en
Windows 10/11 con cualquier placa de video con OpenGL. Para desinstalarlo, borrá el `.exe` y, si querés, la
carpeta de configuración.

## Compilar

Requiere Rust (https://rustup.rs) y las Build Tools de Visual Studio (C++).

```powershell
cargo build --release
```

```powershell
cargo test --release
```

## Latencia

SonoRack usa WASAPI en modo **exclusivo** con el período mínimo del dispositivo y prioridad "Pro Audio": con
un headset USB queda en ~11 ms. Mientras el monitor está encendido, otras apps no pueden usar ese micrófono ni
esos auriculares (por ejemplo Discord o el navegador): apagá MONITOR para liberarlos. Si el dispositivo no admite
el modo exclusivo, se usa el compartido (~35 ms) y el estado, debajo de los selectores, se muestra en amarillo.

Evitá auriculares Bluetooth: agregan 150 ms o más y eso no se puede corregir desde el programa.

Diagnóstico por consola (salida en silencio): `cargo run --release -- --probe`. Con la variable
`VS_PROBE_REC=1` además prueba el grabador y el afinador (borra los archivos de prueba).

## Estructura

- `src/audio.rs`: streams de audio, buffer micrófono→salida con corrección de deriva, cadena de efectos.
- `src/dsp.rs`: gate, EQ (biquads), compresor, de-esser, saturación, doubler, delay estéreo/ping-pong, reverb (Freeverb).
- `src/track.rs`: decodificación de la pista de fondo (MP3, WAV, FLAC, OGG, M4A).
- `src/stretch.rs`: cambio de tono y de velocidad (phase vocoder).
- `src/tuner.rs`: detección de altura (YIN) para el afinador.
- `src/recorder.rs`: grabación a WAV.
- `src/lowlat.rs`: WASAPI exclusivo de baja latencia.
- `src/ui/`: la interfaz (widgets dibujados a mano estilo rack).
- `src/params.rs`, `src/storage.rs`: parámetros, presets de fábrica y guardado.

## Publicar una versión

Las versiones se compilan solas en GitHub Actions (`.github/workflows/release.yml`):

```powershell
git tag v0.1.1
git push origin v0.1.1
```

GitHub compila, corre las pruebas y publica `SonoRack.exe` en *Releases*. La landing (`landing/`) se publica
en GitHub Pages con `.github/workflows/pages.yml` cada vez que cambia en `main`.
