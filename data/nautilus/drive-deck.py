"""«Subir a Proton Drive» en el menú contextual de Archivos (Nautilus).

Solo se activa si está instalado python3-nautilus. Pasa los archivos elegidos
a Drive Deck (`drive-deck archivo…`), que los sube a la carpeta abierta en la
app. No hace nada más: sin red, sin credenciales.
"""

import subprocess

from gi.repository import GObject, Nautilus


class DriveDeckMenu(GObject.GObject, Nautilus.MenuProvider):
    def _upload(self, _item, files):
        paths = [f.get_location().get_path() for f in files]
        paths = [p for p in paths if p]
        if paths:
            subprocess.Popen(["/usr/bin/drive-deck", *paths], start_new_session=True)

    def get_file_items(self, files):
        if not files or any(f.get_uri_scheme() != "file" for f in files):
            return []
        item = Nautilus.MenuItem(
            name="DriveDeck::Upload",
            label="Subir a Proton Drive",
            tip="Sube lo seleccionado con Drive Deck",
        )
        item.connect("activate", self._upload, files)
        return [item]
