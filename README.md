# Puente

Juego remoto PC1 → PC2 (Windows 11), uso personal. Plan, decisiones y bitácora en [`contexto.md`](contexto.md).

- `app/` — `puente.exe` (host y cliente).
- `crates/proto` — protocolo de señalización compartido.
- `crates/signal` — servidor de señalización (Linux, Docker).
- `servidor/` — despliegue en el servidor propio (coturn + señalización). Los secretos no están en el repo.
