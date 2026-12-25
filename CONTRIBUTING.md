# Cómo contribuir

## Ramas

| Rama | Para qué | Reglas |
| --- | --- | --- |
| `main` | Código publicado. Cada versión es una etiqueta `vX.Y.Z` firmada sobre `main` | Protegida: solo por PR, con la CI en verde, historial lineal, sin force-push ni borrado |
| `develop` | Integración de lo próximo | Protegida: CI en verde, sin force-push ni borrado |
| `feat/…`, `fix/…`, `docs/…`, `chore/…` | Trabajo puntual | Salen de `develop` y vuelven a ella por PR (squash) |
| `hotfix/…` | Arreglo urgente de una versión publicada | Sale de `main`, PR a `main` y después se integra en `develop` |

## Publicar una versión

1. En `develop`: subir la versión en `Cargo.toml` (workspace) y en `data/*.metainfo.xml`, y añadir la entrada al `CHANGELOG.md`.
2. PR `develop` → `main` (squash).
   Si GitHub lo marca en conflicto porque `main` tiene el squash de la versión anterior que
   `develop` no conoce, primero sincroniza: rama `chore/sincronizar-main` desde `develop`,
   `git merge -s ours -S origin/main` (no cambia archivos, solo une los historiales) y PR a
   `develop` con **merge commit**.
3. Sobre `main`: `git tag -s vX.Y.Z -m "Drive Deck X.Y.Z" && git push origin vX.Y.Z`.
4. El workflow `release.yml` compila el `.deb`, genera `SHA256SUMS` y la procedencia firmada, y publica la release.

## Antes de abrir un PR

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Los commits se firman y los mensajes siguen la línea de [Conventional Commits](https://www.conventionalcommits.org/es/)
(`feat:`, `fix:`, `docs:`, `chore:`…).
