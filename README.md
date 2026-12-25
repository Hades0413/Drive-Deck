# Drive Deck

Cliente de escritorio **nativo GTK4 + libadwaita** para Proton Drive en Linux, escrito en
Rust y construido sobre el **CLI oficial** de Proton Drive.

> Proyecto independiente: no está afiliado ni respaldado por Proton AG. «Proton» y
> «Proton Drive» son marcas de Proton AG.

## Qué hace

| Función | Cómo |
| --- | --- |
| Explorar Mis archivos, Dispositivos, Fotos, Álbumes, Compartido, Compartido conmigo y Papelera | Barra lateral + tabla Nombre · Modificado · Tamaño, ordenable con un clic |
| Subir archivos y carpetas | Botón **Nuevo**, `Ctrl+U` o **arrastrar y soltar** desde el gestor de archivos |
| Subir archivos **protegidos** (de root u otros usuarios) | La app lo detecta y pide la contraseña del equipo con la ventana del sistema (polkit); también «Subir desde una ruta protegida…» |
| Panel de transferencias | **Progreso real**, velocidad y tiempo restante; **cancelar**; dos a la vez; reintento automático si se corta la red; **Compartir** al terminar una subida |
| Desde el gestor de archivos | «Abrir con → Drive Deck» o `drive-deck archivo…` sube a la carpeta abierta; con `python3-nautilus`, «Subir a Proton Drive» en el clic derecho |
| Arranque instantáneo | Muestra la última copia de cada carpeta mientras conecta y precarga las subcarpetas |
| Vista previa | `Espacio` sobre imágenes y texto, sin abrir otro programa |
| Miniaturas | De las imágenes visibles, guardadas en disco (desactivables en Preferencias) |
| Segundo plano y avisos | Al cerrar con transferencias en curso, terminan antes de salir; aviso del sistema al acabar |
| Espacio usado | En la barra lateral («Mis archivos ocupan …») |
| Repetidos al subir | Pregunta: nueva versión (no se pierde nada), conservar ambos u omitir |
| Descargar | Elige carpeta; nunca pisa archivos locales (renombra) |
| Abrir | Doble clic: descarga temporal y abre con la app predeterminada (los grandes, con progreso y cancelables) |
| Nueva carpeta, renombrar, mover y copiar | `Ctrl+Shift+N`, `F2`, `Ctrl+X`/`Ctrl+C` y `Ctrl+V` en la carpeta de destino |
| Papelera | `Supr` envía a la papelera con **Deshacer**; restaurar, borrar para siempre, vaciar |
| Compartir | Enlace público de **lector o editor**, con **contraseña** y **caducidad** opcionales; invitar por correo, ver quién tiene acceso (e invitaciones pendientes) y quitarlo |
| Invitaciones recibidas | Aviso en «Compartido conmigo» para aceptarlas o rechazarlas |
| Álbumes | Verlos, crear (Nuevo › Álbum nuevo), borrar y añadir fotos desde «Fotos» |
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
- **Contraseñas de enlace sin exponer.** El CLI solo las admite como argumento, que
  cualquier proceso del equipo podría leer con `ps`. Drive Deck las envía **únicamente por
  la entrada** de su sesión del CLI (un proceso ya abierto, sin argumentos); si la sesión no
  está disponible, falla en vez de lanzar un proceso aparte. Los registros las tapan y el
  tipo que las guarda nunca se imprime.
- `unsafe_code = "forbid"` en todo el workspace.

## Arquitectura

```
crates/
├── deck-core   Dominio y puertos (sin GTK, sin procesos, sin red)
│   ├── node, path, transfer   Modelo: Node, RemotePath, ConflictPolicy, progreso, reintentos…
│   ├── ports                  Traits segregados: AuthService, Browser, Editor, Transfers, Sharing
│   ├── actions                Casos de uso como valores (patrón Command) → Outcome
│   ├── listing, cache         Orden natural, filtro sin tildes, caché LRU de carpetas
│   └── format                 Tamaños y fechas en español
├── deck-cli    Adaptador: implementa los puertos con `proton-drive … --json`
│   ├── session                Shell interactivo del CLI siempre abierto para lo rápido (se cierra tras 2 min sin uso)
│   ├── runner                 Procesos sin shell, tiempo máximo, cola con paralelismo acotado
│   ├── proc_io                Progreso de transferencias leído de /proc/<pid>/io
│   ├── args                   Argumentos de cada operación (un solo sitio que cambiar)
│   ├── json                   Formato JSON del CLI → dominio (tolerante a campos nuevos)
│   ├── engine                 ProtonCli: los puertos
│   └── installer              Descarga e instalación verificadas del CLI
├── deck-helper Ayudante privilegiado de solo lectura (solo `std`, validación probada)
└── deck-app    Binario `drive-deck` (relm4 + libadwaita)
    ├── services               Raíz de composición: único sitio que conoce ProtonCli
    ├── local                  Qué se puede leer, cuánto ocupa y copia de lo protegido (pkexec + tar)
    ├── store, settings        Última copia de las carpetas y preferencias (escritura atómica, 0600)
    ├── thumbs                 Miniaturas: solo filas visibles, LIFO, motor propio, caché en disco
    ├── presentation           Iconos y columnas (puro, probado)
    └── ui/                    layout (estructura), window (orquesta), file_row, transfers,
                               preview, info_page y dialogs (componentes reutilizables)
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

| Operación | 0.1 (un proceso por operación) | 0.2 (sesión abierta) | 0.3 |
| --- | --- | --- | --- |
| Abrir la app con sesión | 4–7 s hasta ver archivos | ~4 s | **al instante** (última copia) |
| Listar una carpeta | 2,2 – 4,4 s | ~0,5 s | **al instante** si se precargó |
| Abrir un archivo de 1,1 MB | ~8 s | sin los ~3 s de arranque | igual, y al instante si ya se abrió |

- **Sesión del CLI.** Cada `proton-drive` nuevo tarda ~3 s en arrancar (Node, sesión, claves).
  Drive Deck mantiene abierto su shell interactivo para las operaciones rápidas. Se cierra
  solo tras 2 minutos sin uso: mientras está abierto ocupa ~99 MB de RSS (40 MB propios) y
  cerrado no ocupa nada.
- Las subidas y descargas usan un proceso aparte (dos a la vez como mucho): la navegación nunca
  espera a una transferencia.
- **Progreso sin coste.** El CLI no informa del avance; Drive Deck lee del kernel los bytes que
  escribe el proceso (`/proc/<pid>/io`) cada medio segundo. Probado con la cuenta real: 1,18 MB
  contados para un archivo de 1,15 MB.
- **Precarga prudente.** Tras abrir una carpeta y 0,7 s sin actividad, lista hasta 8 subcarpetas
  de una en una; lo que pida el usuario va siempre primero.
- **Miniaturas por su carril.** Usan otra sesión del CLI (que también se cierra sola), solo para
  filas visibles, de una en una; un scroll rápido descarta lo que ya no se ve.
- `GtkListView` recicla filas; caché LRU de 48 carpetas; las respuestas viejas se descartan.
- Memoria de la interfaz medida en un escritorio Wayland con NVIDIA según el renderizador de
  GTK: **ngl (el predeterminado) 192 MB de RSS / 40 MB propios**; gl 244 / 94; vulkan 319 / 99;
  cairo 179 / 49 (pero más CPU). La mayor parte del RSS son bibliotecas compartidas del driver.
  Sin aceleración gráfica, ~17 MB propios.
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

- cuota de almacenamiento (por eso se muestra lo que ocupan tus archivos, no el total del plan);
- búsqueda en el servidor;
- miniaturas ya generadas (Drive Deck descarga la imagen una vez para hacer la suya).

El progreso de una carpeta descargada se muestra sin porcentaje (no se sabe su tamaño de
antemano). Arrastrar desde la app al escritorio no es posible en GTK4 sin descargar antes.

## Licencia

GPL-3.0-or-later. Ver [LICENSE](LICENSE).
