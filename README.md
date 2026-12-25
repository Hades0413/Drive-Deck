# Drive Deck

Cliente de escritorio **nativo GTK4 + libadwaita** para Proton Drive en Linux, escrito en
Rust y construido sobre el **CLI oficial** de Proton Drive.

> Proyecto independiente: no está afiliado ni respaldado por Proton AG. «Proton» y
> «Proton Drive» son marcas de Proton AG.

## Qué hace

| Función | Cómo |
| --- | --- |
| Explorar Mis archivos, Equipos, Compartido conmigo, Fotos y Papelera | Barra lateral + lista con reciclado de filas |
| Subir archivos y carpetas | Botón, `Ctrl+U` o **arrastrar y soltar** desde el gestor de archivos |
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
│   ├── runner                 Procesos sin shell, tiempo máximo, dos colas (rápidas / transferencias)
│   ├── args                   Argumentos de cada operación (un solo sitio que cambiar)
│   ├── json                   Formato JSON del CLI → dominio (tolerante a campos nuevos)
│   ├── engine                 ProtonCli: los puertos
│   └── installer              Descarga e instalación verificadas del CLI
└── deck-app    Binario `drive-deck` (relm4 + libadwaita)
    ├── services               Raíz de composición: único sitio que conoce ProtonCli
    ├── presentation           Iconos y subtítulos (puro, probado)
    └── ui/                    layout (estructura), window (orquesta), file_row,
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

- Un solo proceso GTK. El CLI se lanza por operación y termina; nada queda residente.
- `GtkListView` recicla las filas: una carpeta con miles de archivos solo crea widgets
  para lo visible.
- Caché LRU de 48 carpetas: volver atrás es instantáneo. Solo se invalida lo que cambia.
- Las respuestas de carpetas que ya no se ven se descartan (número de secuencia).
- Medido con el CLI falso en 1040×700: unos 65 MB de RSS, de los que unos 17 MB son
  memoria anónima. El binario de release pesa 2,7 MB (LTO, `strip`, `panic=abort`).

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

Drive Deck las incorporará cuando el motor las exponga. Fotos y álbumes se listan en su
sección; la gestión avanzada de álbumes llegará en próximas versiones.

## Licencia

GPL-3.0-or-later. Ver [LICENSE](LICENSE).
