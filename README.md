# mawrustia

Servidor dedicado de Terraria 1.4.6.2 (protocolo 329) escrito en Rust, más el crate del protocolo
que usa. La nota original del repositorio se conserva tal cual: "server multijugador para terraria
1.4.6.2 basado en rust tod bidecodeado".

Estado, qué sigue y cómo reanudar: [ESTADO.md](ESTADO.md). Bitácora de cada paso, con lo hecho y lo
que viene: [PROGRESS.md](PROGRESS.md).

## Crates

- `crates/mawrustia-proto`: el formato de red y los tipos del mundo, sin I/O. Licencia MIT.
- `crates/mawrustia`: el servidor. Hoy entrega el mundo y mantiene a los jugadores en sync (plazas,
  apariencia, movimiento, vida, maná y reloj); le falta el mundo poblado, el combate, el inventario y
  el guardado.

## Compilar, probar y servir

```bash
cargo test --workspace

cargo run -p mawrustia -- --info /ruta/World.wld     # qué hay dentro del mundo
cargo run -p mawrustia -- --world /ruta/World.wld    # servirlo en 127.0.0.1:7777
cargo run -p mawrustia -- --world /ruta/World.wld --listen 0.0.0.0:7777
cargo run -p mawrustia -- --help
```

Toolchain: la que fija `rust-toolchain.toml` (1.97.1). El workspace compila con
`warnings = "deny"`, así que un aviso rompe el build.

## Verificar el lector contra un mundo real

```bash
MAWRUSTIA_TEST_WORLD=/ruta/World.wld cargo test -p mawrustia -- --ignored
```

Ese test no se puede versionar porque necesita un `.wld`, y un `.wld` es una partida, no código.
