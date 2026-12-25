# Seguridad

## Informar de una vulnerabilidad

No abras un issue público. Usa **Security → Report a vulnerability** en GitHub (aviso privado).
Se responde en un plazo razonable y se coordina la publicación del arreglo.

## Versiones con soporte

Solo la última versión publicada.

## Verificar una descarga

```sh
sha256sum -c SHA256SUMS
gh attestation verify drive-deck_*.deb -R Hades0413/Drive-Deck
```

El motor (CLI oficial de Proton Drive) se verifica con la SHA-512 publicada por Proton en
`https://proton.me/download/drive/cli/version.json`.
