# VG236 Driver

**Español** · [English](README.en.md)

Driver de monitor para Windows, hecho en Rust, para el **ASUS VG236H** conectado por HDMI (`MONITOR\ACI23F7`). Sustituye al genérico de Windows y consigue que las tarjetas NVIDIA le manden el color completo.

Proyecto personal, sin relación con ASUS.

## Qué cambia

| | Genérico | Este driver |
|---|---|---|
| Color que manda la gráfica (NVIDIA, HDMI) | RGB limitado (16-235) | RGB completo (0-255) |
| Resolución máxima declarada | 1600x1200 | 1920x1080 |
| Perfil de color | ninguno | calculado con los datos del monitor |
| Nombre | Generic Monitor (ASUS VG236) | ASUS VG236H |

No cambia los 60 Hz: el panel llega a 120 Hz, pero solo por DVI de doble enlace. Por HDMI el monitor declara 1080p a 60 Hz como máximo.

## Uso

Descarga `vg236.exe` de [la última versión](https://github.com/termal73/vg236-driver/releases/latest), comprueba la descarga con `SHA256SUMS` y ábrelo desde una terminal, con el monitor conectado:

```
vg236 estado            Muestra qué driver y qué señal usa el monitor
vg236 instalar          Instala el driver (pide permiso de administrador)
vg236 desinstalar       Vuelve al driver genérico de Windows
vg236 generar <carpeta> Guarda el paquete del driver sin instalarlo
```

El `.exe` no lleva firma comercial, así que Windows puede avisar de que el editor es desconocido.

## Antes de instalar

Windows solo acepta drivers firmados. Por eso `instalar` **añade un certificado a las raíces y a los editores de confianza de tu equipo**:

- Se crea en tu PC, uno distinto en cada instalación. Solo sirve para firmar código y no puede emitir otros certificados.
- Su clave privada vive en la memoria del programa y nunca se guarda, así que nadie puede firmar nada más con él.
- `desinstalar` lo quita, junto con el driver, el perfil de color y el EDID corregido.

Tras desinstalar, la gráfica puede seguir con la señal completa hasta reiniciar o reconectar el cable.

## Cómo funciona

El driver de un monitor en Windows no lleva código propio: es un INF, un perfil de color y un catálogo firmado sobre `monitor.sys`, de Microsoft. `vg236.exe` lee el EDID del monitor conectado y genera las tres cosas al instalar.

El EDID original incluye un bloque de televisor (CEA-861), y por eso NVIDIA manda color limitado. El driver declara un EDID sin ese bloque. El monitor no se modifica.

Los paquetes que crea `generar` incluyen el número de serie de tu monitor, porque forma parte del EDID. No los publiques.

## Qué está probado

Windows 11, un ASUS VG236H por HDMI y una NVIDIA RTX 3060 Ti: instalar, actualizar y desinstalar. No está probado con otras tarjetas ni con el monitor por DVI, que se identifica de otra forma.

## Compilar

```
cargo test
cargo build --release --locked
```

## Licencia

[GPL-3.0](LICENSE)
