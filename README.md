# Drive Deck

Cliente de escritorio **nativo GTK4 + libadwaita** para Proton Drive en Linux, escrito en
Rust y construido sobre el **CLI oficial** de Proton Drive.

> Proyecto independiente: no está afiliado ni respaldado por Proton AG. «Proton» y
> «Proton Drive» son marcas de Proton AG.

## Qué hace

| Función | Cómo |
| --- | --- |
| Explorar Mis archivos, Dispositivos, Fotos, Compartido, Compartido conmigo y Papelera | Barra lateral + tabla Nombre · Modificado · Tamaño, ordenable con un clic |
| Subir archivos y carpetas | Botón **Nuevo**, `Ctrl+U` o **arrastrar y soltar** desde el gestor de archivos |
| Subir archivos **protegidos** (de root u otros usuarios) | La app lo detecta y pide la contraseña del equipo con la ventana del sistema (polkit); también «Subir desde una ruta protegida…» |
| Panel de transferencias | En curso, hechas o con error; **Compartir** al terminar una subida |
| Espacio usado | En la barra lateral («Mis archivos ocupan …») |
| Repetidos al subir | Pregunta: nueva versión (no se pierde nada), conservar ambos u omitir |
| Descargar | Elige carpeta; nunca pisa archivos locales (renombra) |
| Abrir | Doble clic: descarga temporal y abre con la app predeterminada |
| Nueva carpeta, renombrar, mover (cortar/pegar) | `Ctrl+Shift+N`, `F2`, `Ctrl+X`/`Ctrl+V` |
| Papelera | `Supr` envía a la papelera con **Deshacer**; restaurar, borrar para siempre, vaciar |
| Enlace público | Crea y copia el enlace; si ya existe, copiar o quitar |
| Filtrar y ordenar | `Ctrl+F` (ignora mayúsculas y tildes); por nombre, tamaño o fecha |
| Motor | Instalación y actualización del CLI desde proton.me, verificada con SHA-512 |

## Seguridad

- **Sin contraseñas en la app.** El inicio de sesión se hace en el navegador. El CLI
  oficial guarda la sesión en el llavero del sistema (libsecret).
- **Motor verificado.** El CLI se descarga solo por HTTPS desde `proton.me`, también tras
  redirecciones. Se comprueba su SHA-512 contra el `version.json` oficial y se instala de
  forma atómica en `~/.local/share/drive-deck/bin`, sin sudo.
- **Sin shell.** Cada operación ejecuta el CLI con argumentos separados, nunca con una
  línea de comandos interpretada. Los nombres se validan antes de llegar al motor.
- **Archivos protegidos sin ejecutar la app como root.** Un ayudante mínimo
  (`/usr/libexec/drive-deck/drive-deck-read-helper`, sin dependencias) se lanza con `pkexec`
  bajo la acción polkit `io.github.hades0413.DriveDeck.read-protected` y **solo lee**:
  valida las rutas (absolutas, sin `..`, sin comodines ni opciones) y entrega un flujo `tar`
  por stdout. La app lo extrae como tu usuario en una carpeta privada (0700), sube desde ahí
  y la borra siempre, también si hay error.
- **Contraseñas de enlace.** No se ofrecen: el CLI solo las admite como argumento,
  visible para otros procesos del equipo.
- `unsafe_code = "forbid"` en todo el workspace.

## Arquitectura

```
crates/
├── deck-core   Dominio y puertos (sin GTK, sin procesos, sin red)
│   ├── node, path, transfer   Modelo: Node, RemotePath, Section, ConflictPolicy…
│   ├── ports                  Traits segregados: AuthService, Browser, Editor, Transfers, Sharing
│   ├── actions                Casos de uso como valores (patrón Command) → Outcome
│   ├── listing, cache         Orden natural, filtro sin tildes, caché LRU de carpetas
│   └── format                 Tamaños y fechas en español
├── deck-cli    Adaptador: implementa los puertos con `proton-drive … --json`
│   ├── session                Shell interactivo del CLI siempre abierto para lo rápido (se cierra tras 2 min sin uso)
│   ├── runner                 Procesos sin shell, tiempo máximo (transferencias, cuenta y respaldo)
│   ├── args                   Argumentos de cada operación (un solo sitio que cambiar)
│   ├── json                   Formato JSON del CLI → dominio (tolerante a campos nuevos)
│   ├── engine                 ProtonCli: los puertos
│   └── installer              Descarga e instalación verificadas del CLI
├── deck-helper Ayudante privilegiado de solo lectura (solo `std`, validación probada)
└── deck-app    Binario `drive-deck` (relm4 + libadwaita)
    ├── services               Raíz de composición: único sitio que conoce ProtonCli
    ├── local                  Qué se puede leer y copia temporal de lo protegido (pkexec + tar)
    ├── presentation           Iconos y columnas (puro, probado)
    └── ui/                    layout (estructura), window (orquesta), file_row, transfers,
                               info_page y dialogs (componentes reutilizables)
```

Principios:

- **Dependencias hacia dentro.** La interfaz depende de los puertos, no del CLI. Cambiar
  el CLI por el SDK oficial solo tocaría `deck-cli` y `services.rs`.
- **Interfaces pequeñas.** Cada componente pide solo el trait que necesita.
- **Casos de uso como datos.** Para añadir una operación basta una variante de `Action`.
  La interfaz ya sabe ejecutarla, notificarla, refrescar y deshacer.
- **Pruebas sin red ni pantalla.** Hay un motor falso en `deck-core` y un CLI falso en
  `tests/fixtures`.

## Rendimiento

Medido con la cuenta real (CLI 0.9.0):

| Operación | Un proceso por operación (0.1) | Sesión abierta (0.2) |
| --- | --- | --- |
| Listar una carpeta | 2,2 – 4,4 s | ~0,5 s |
| Abrir un archivo de 1,1 MB | ~8 s | sin el arranque de ~3 s, y al instante si ya se abrió en esta sesión |

- **Sesión del CLI.** Cada `proton-drive` nuevo tarda ~3 s en arrancar (Node, sesión, claves).
  Drive Deck mantiene abierto su shell interactivo para las operaciones rápidas. Se cierra
  solo tras 2 minutos sin uso: mientras está abierto ocupa ~99 MB de RSS (40 MB propios) y
  cerrado no ocupa nada.
- Las subidas y descargas usan un proceso aparte: la navegación nunca espera a una transferencia.
- `GtkListView` recicla filas; caché LRU de 48 carpetas; las respuestas viejas se descartan.
- Memoria de la interfaz: ~17 MB propios sin aceleración gráfica. En un escritorio Wayland con
  NVIDIA, el renderizador GL de GTK y el driver suben el total (medido: 251 MB de RSS y 98 MB
  propios).
- Binario de 2,7 MB (LTO, `strip`, `panic=abort`).

## Compilar

Requisitos en Ubuntu 24.04: `build-essential pkg-config libgtk-4-dev libadwaita-1-dev libssl-dev`
y Rust ≥ 1.93.

```sh
cargo run -p drive-deck              # desarrollo
cargo test --workspace               # pruebas
cargo deb -p drive-deck              # paquete .deb (requiere cargo-deb)
```

Pruebas manuales sin cuenta: `DRIVE_DECK_CLI=tests/fixtures/fake-proton-drive cargo run -p drive-deck`.
Para ver más registro: `DRIVE_DECK_LOG=debug`.

## Limitaciones conocidas

El CLI oficial (0.9.x) no ofrece todavía:

- progreso en vivo de las transferencias (solo un resumen al terminar);
- cuota de almacenamiento;
- búsqueda global.

Por eso la barra del panel de transferencias se mueve sin porcentaje y el espacio usado no
muestra el total del plan. Drive Deck lo incorporará cuando el motor lo exponga. Fotos y
álbumes se listan en su sección; la gestión de álbumes llegará más adelante.

## Licencia

GPL-3.0-or-later. Ver [LICENSE](LICENSE).
