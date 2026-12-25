# Changelog

Formato basado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y
[versionado semántico](https://semver.org/lang/es/).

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

[0.1.0]: https://github.com/Hades0413/Drive-Deck/releases/tag/v0.1.0
