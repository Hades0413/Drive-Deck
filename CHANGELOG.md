# Changelog

Formato basado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y
[versionado semántico](https://semver.org/lang/es/).

## [0.4.0] - 2026-12-25

### Añadido

- Diálogo **Compartir**: enlace público de lector o editor con contraseña y caducidad
  opcionales; invitar por correo con permiso y mensaje; ver quién tiene acceso (también las
  invitaciones pendientes) y quitarlo.
- Invitaciones recibidas: aviso en «Compartido conmigo» para aceptarlas o rechazarlas.
- **Copiar** elementos (`Ctrl+C` y `Ctrl+V` en la carpeta de destino), también entre secciones.
- Sección **Álbumes**: verlos, crear, borrar y añadir fotos desde «Fotos».

### Cambiado

- «Copiar enlace» de un elemento ya compartido ya no reconfigura el enlace (conserva su
  contraseña y caducidad).
- Las acciones secundarias de la barra (mover, copiar, renombrar) son botones de icono con
  descripción, para que quepa en ventanas estrechas.

### Seguridad

- Las contraseñas de enlace solo viajan por la entrada de la sesión del CLI, nunca como
  argumento de un proceso, y se tapan en los registros.

## [0.3.0] - 2026-12-25

### Añadido

- Progreso real de subidas y descargas (bytes, velocidad, tiempo restante) leído del kernel,
  sin ayuda del CLI. Botón para cancelar cada transferencia.
- Dos transferencias a la vez y reintento automático si se corta la red (sin duplicar nada).
- Arranque instantáneo: la última copia de cada carpeta se guarda en disco (privada) y se
  muestra mientras conecta; sin conexión, se sigue viendo con un aviso.
- Precarga de subcarpetas: entrar en ellas es inmediato.
- «Abrir con → Drive Deck» y `drive-deck archivo…`: sube a la carpeta abierta. Extensión para
  Archivos («Subir a Proton Drive») si está instalado `python3-nautilus`.
- Vista previa con `Espacio` (imágenes y texto) y miniaturas de las imágenes.
- Al cerrar con transferencias en curso, terminan en segundo plano; avisos del sistema.
- Preferencias (`Ctrl+,`): miniaturas, segundo plano y avisos.
- CI: auditoría de dependencias con cargo-deny.

### Cambiado

- Abrir archivos grandes pasa por el panel de transferencias (con progreso y cancelable).

### Corregido

- Lanzar `drive-deck` por segunda vez ya no borra las copias temporales de la instancia abierta
  (podía afectar a una subida protegida en curso).

## [0.2.0] - 2026-12-25

### Añadido

- Subida de archivos protegidos (de root u otros usuarios) desde la app: detecta lo que tu
  usuario no puede leer, lo explica y pide la contraseña del equipo con la ventana del sistema.
  Un ayudante de solo lectura (polkit + pkexec) entrega los archivos como flujo `tar`; la app
  los sube desde una copia privada que siempre se borra. También «Subir desde una ruta
  protegida…» para carpetas que el selector no puede abrir.
- Botón «Nuevo» con menú (subir archivos o carpeta, carpeta nueva, ruta protegida).
- Tabla con columnas Nombre · Modificado · Tamaño, ordenable al pulsar la cabecera.
- Panel de transferencias con estado y botón «Compartir» al terminar una subida.
- Sección «Compartido» (lo que compartes) y espacio usado en la barra lateral.

### Cambiado

- Mucho más rápida: las operaciones rápidas usan una sesión abierta del CLI en vez de un
  proceso nuevo cada vez. Listar pasa de 2–4 s a ~0,5 s. La sesión se cierra sola tras 2 min
  sin uso.
- «Abrir» reutiliza el archivo si ya se descargó en esta sesión y no ha cambiado.
- «Equipos» pasa a llamarse «Dispositivos», como en la web.

## [0.1.0] - 2026-12-25

### Añadido

- Interfaz nativa GTK4 + libadwaita con barra lateral (Mis archivos, Equipos, Compartido
  conmigo, Fotos, Papelera) y diseño adaptable a ventanas estrechas.
- Instalación y actualización del CLI oficial de Proton Drive desde proton.me, con
  verificación SHA-512 e instalación atómica en el espacio del usuario.
- Inicio de sesión en el navegador, con enlace de respaldo y cierre de sesión.
- Explorar carpetas con caché LRU, ordenar por nombre, tamaño o fecha y filtrar sin
  distinguir mayúsculas ni tildes.
- Subir (botón o arrastrar y soltar) preguntando qué hacer con los repetidos; descargar sin
  pisar archivos locales; abrir con la app predeterminada.
- Nueva carpeta, renombrar, mover (cortar y pegar), papelera con Deshacer, restaurar,
  borrar para siempre y vaciar la papelera.
- Enlaces públicos: crear y copiar, o quitar.
- Atajos de teclado; los de la lista no interfieren con los campos de texto.
- CI (formato, clippy, pruebas, validación de archivos de escritorio) y release con `.deb`,
  SHA256SUMS y procedencia firmada.

[0.3.0]: https://github.com/Hades0413/Drive-Deck/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Hades0413/Drive-Deck/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Hades0413/Drive-Deck/releases/tag/v0.1.0
