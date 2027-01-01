# ESTADO

Punto de entrada si vienes de cero. Si solo vas a leer un archivo, lee este.

## Qué es esto

`mawrustia` es un servidor dedicado de Terraria 1.4.6.2 (protocolo 329) escrito en Rust. No es un
envoltorio del servidor oficial: habla el protocolo real con clientes reales.

Dos crates:

- `crates/mawrustia-proto`: el formato de red y los tipos del mundo, sin I/O. Licencia MIT, derivado
  de `terrustia-proto` (ver `NOTICE.md` dentro del crate). 413 tests, todos verdes.
- `crates/mawrustia`: el servidor. En construcción: hoy tiene el lector de `.wld` y el modelo del
  mundo, y todavía no acepta conexiones.

## Hay dos líneas de trabajo en este repositorio

Esto es lo primero que hay que entender para no trabajar dos veces.

1. **La reescritura `mawrustia`** (rama `main` y la rama de esta sesión). Es el avance más reciente:
   el protocolo ya está adaptado a 329 y el lector de mundos funciona. El servidor, en cambio,
   arranca desde casi cero: no hay red, ni jugadores, ni tick.
2. **El árbol completo `terrustia`** (rama `chore/import-terrustia-base`, PR #1 abierto). Es un
   servidor que ya funciona, con 2518 tests de librería y 152 de gameplay en verde. Ahí WP1 (hablar
   329) y WP2 (mundo en 329) están hechos, y WP3 (paridad de campos de los 162 ids compartidos) va
   por 49 ids comprobados. Su documentación es `ESTADO.md` en esa rama, más `PROGRESS.md` y
   `docs/`.

Las dos no comparten historia de git: `main` tiene un solo commit con los archivos subidos a mano.

**Decisión pendiente del operador:** seguir la reescritura (más limpia, pero le falta todo el
servidor) o seguir el servidor que ya funciona y renombrarlo a `mawrustia`. Está al final, con lo
que cuesta cada camino.

## Estado verificado (2027-01-01)

Todo esto se comprobó en el sandbox, no viene de memoria:

- Toolchain 1.97.1 (el que fija `rust-toolchain.toml`), instalado con rustup.
- `cargo fmt --all --check`: limpio.
- `cargo clippy --workspace --all-targets -- -D warnings`: limpio.
- `cargo test --workspace`: 413 tests de `mawrustia-proto` y 6 del modelo del mundo, 0 fallos. El
  test que necesita un `.wld` real sigue ignorado por diseño, y se corre a mano (abajo).
- El lector se probó contra un mundo **real** de 1.4.6.2: 4200x1200, 300 cofres, 168 secciones, y el
  paquete 7 se codifica en 173 bytes que se vuelven a decodificar idénticos. Evidencia:

```
$ cargo run -p mawrustia -- --world /tmp/fixture.wld
world        Prueba
size         4200 x 1200 tiles
spawn        (2100, 312)
layers       surface y=336, rock layer y=504
sections     21 x 8 = 168
tiles        2231569 blocks, 1151319 walls, 40265 liquid, 2148383 empty
objects      300 chests, 0 signs
packet 7     173 bytes, re-decode ok
```

Ese mundo de prueba se generó con el binario de la rama `chore/import-terrustia-base`, que escribe
en 329, y se cargó con el lector de `mawrustia`. Es la primera vez que el lector ve un archivo que
no escribió él.

## Qué se hizo en esta sesión

- Se recuperó la base que estaba dentro de `mawrustia 2.rar` (en `main`) y se puso en `crates/`:
  58 archivos. Antes el workspace apuntaba a crates que no existían, así que no compilaba.
- `mawrustia --world <ruta>`: informa nombre, tamaño, spawn, capas, secciones, censo de tiles,
  cofres y letreros, los extras de la sección del spawn, y comprueba que el paquete 7 se re-codifica
  igual. Si no coincide, sale con error: es la comprobación, no un adorno.
- 6 tests nuevos del modelo del mundo: secciones y recorte en el borde, `section_of` con
  coordenadas negativas, extras por sección (filtro y orden de vanilla), flags de semilla y
  geometría en el paquete 7.
- `cargo fmt --all` sobre la base recuperada (no estaba formateada) y un arreglo de clippy
  (`needless_late_init` en `wld.rs:611`).

## Cómo compilar, probar y verificar

```bash
cargo test --workspace
cargo run -p mawrustia -- --world /ruta/World.wld

# El test contra un mundo real, que no se puede versionar:
MAWRUSTIA_TEST_WORLD=/ruta/World.wld cargo test -p mawrustia -- --ignored
```

Un `.wld` de prueba se genera con el binario de la otra rama:

```bash
cargo run --release -p terrustia -- --new Prueba --save /tmp/fixture.wld --headless
# y se para con SIGTERM para que guarde
```

## Qué sigue, en orden

1. **La capa de red.** Aceptar TCP, mandar el 163 `ServerInfo` y el saludo 329, contestar el 1 del
   cliente, y servir el 7 más las 168 secciones 10 con sus extras (`extras_for` ya las prepara).
   Es lo que convierte el lector en un servidor.
2. **El jugador**: 3, 4, 5, 12, 13, 14 y 16, y el bucle de tick.
3. **Guardar `.wld`** (hoy el lector es solo de lectura), generación de mundo, consola.

## Reglas de trabajo

- Investigar antes de cambiar: entender el mecanismo real, no adivinar.
- Cada afirmación sobre vanilla lleva cita al servidor descompilado (`NetMessage.cs:1772`,
  `WorldFile.cs:1470`). Una afirmación sin cita es una suposición y se marca como tal.
- Los tests no se escriben contra nuestras suposiciones: el del encabezado del mundo camina hacia
  atrás desde el puntero de la sección de tiles, para que falte un campo y falle.
- Nada de em dash. Commit en una rama, nunca en `main`. El avance se registra aquí y se empuja.

## La decisión pendiente

| Camino | Qué hay hoy | Qué falta | Coste |
|---|---|---|---|
| Reescritura `mawrustia` | protocolo 329, lector de `.wld`, modelo del mundo | red, jugadores, tick, guardar, generación, consola | es un servidor entero, pero el código es nuevo y corto (unas 1400 líneas hoy) |
| Servidor `terrustia` (PR #1) | servidor completo y probado, 2518 tests, WP1 y WP2 hechos, WP3 a medias | terminar WP3 (113 ids), WP4 (fuera de la LAN), WP5 (consola), pulido | renombrar crates y archivos, y decidir qué se tira de la reescritura |

Lo que recomiendo: si el objetivo es tener el servidor funcionando cuanto antes, seguir el PR #1 y
renombrar. Si el objetivo es un código propio y corto, seguir la reescritura y usar el PR #1 como
referencia y como generador de mundos de prueba (que es lo que ya se hizo aquí).

## Credenciales

El PAT que se pasó por chat sirve para empujar, pero un token pegado en una conversación hay que
darlo por comprometido: revocarlo en https://github.com/settings/tokens y, para la próxima vez,
guardarlo como secreto (`GITHUB_PAT`) en vez de escribirlo en el mensaje. La rama toca
`.github/workflows/`, así que el token necesita `repo` y `workflow`.
