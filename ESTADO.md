# ESTADO

Punto de entrada si vienes de cero. Si solo vas a leer un archivo, lee este. La bitácora de cada
paso, con lo hecho y lo que viene, está en [`PROGRESS.md`](PROGRESS.md).

## Qué es esto

`mawrustia` es un servidor dedicado de Terraria 1.4.6.2 (protocolo 329) escrito en Rust. No es un
envoltorio del servidor oficial: habla el protocolo real con clientes reales.

Dos crates:

- `crates/mawrustia-proto`: el formato de red y los tipos del mundo, sin I/O. Licencia MIT, derivado
  de `terrustia-proto` (ver `NOTICE.md` dentro del crate). 414 tests, todos verdes.
- `crates/mawrustia`: el servidor. Hoy sabe saludar a un cliente, entregarle el mundo y mantener a
  los jugadores en sync (plazas, apariencia, posición, vida, maná, golpes, muerte y reloj). Le falta
  el mundo poblado, el inventario y el guardado.

## Hay dos líneas de trabajo en este repositorio

Esto es lo primero que hay que entender para no trabajar dos veces.

1. **La reescritura `mawrustia`** (rama `main` y la rama de esta sesión). Es el avance más reciente:
   protocolo 329, lector de `.wld` y capa de red que entrega el mundo. El servidor, en cambio, está
   a medias: no hay jugadores, ni tick, ni NPCs, ni objetos, ni guardado.
2. **El árbol completo `terrustia`** (rama `chore/import-terrustia-base`, PR #1 abierto). Es un
   servidor que ya funciona, con 2518 tests de librería y 152 de gameplay en verde. Ahí WP1 (hablar
   329) y WP2 (mundo en 329) están hechos, y WP3 (paridad de campos de los 162 ids compartidos) va
   por 49 ids comprobados. Su documentación es `ESTADO.md` en esa rama, más `PROGRESS.md` y `docs/`.

Las dos no comparten historia de git: `main` tiene un solo commit con los archivos subidos a mano.

La reescritura vive en `chore/restaurar-base-mawrustia` y su PR es el **#2**, en borrador. La otra
línea es el **#1**.

**Decisión pendiente del operador:** seguir la reescritura (más limpia, pero le falta el servidor
entero) o seguir el servidor que ya funciona y renombrarlo a `mawrustia`. Está al final.

## Estado verificado (2027-01-01)

Todo esto se comprobó en el sandbox, no viene de memoria:

- Toolchain 1.97.1 (el que fija `rust-toolchain.toml`), instalado con rustup.
- `cargo fmt --all --check`: limpio.
- `cargo clippy --workspace --all-targets -- -D warnings`: limpio.
- `cargo test --workspace`: 414 tests de `mawrustia-proto` y 19 del servidor, 0 fallos. El test que
  necesita un `.wld` real sigue ignorado por diseño, y se corre a mano (abajo).
- El lector se probó contra un mundo **real** de 1.4.6.2: 4200x1200, 300 cofres, 168 secciones, y el
  paquete 7 se codifica en 173 bytes que se vuelven a decodificar idénticos.
- El servidor se probó contra ese mismo mundo con clientes guionizados que hablan el protocolo a
  mano: el flujo de entrada (163, 1, 3, 7, 9, 168 secciones 10, 49) y dos jugadores a la vez viéndose
  y moviéndose.

```
163 ServerInfo: port=7799 world='Prueba' 64 bytes
1 greeting: 'Terraria329'
3 PlayerInfo: slot=0
7 WorldData: 170 bytes
9 StatusText: steps=168 key='LegacyInterface.44'
49 end of stream
sections received: 168, 705872 bytes deflated

Ana slot 0  Beto slot 1
Ana recibió:  [139, 14, 4, 16, 42, 12, 13, 18]
Beto recibió: [14, 4, 16, 42, 139, 18]
ok: presencia en los dos sentidos, movimiento retransmitido y reloj
Ana tras la salida de Beto: [13, 18, 14]
ok: la salida se anuncia
```

Ese mundo de prueba se generó con el binario de la rama `chore/import-terrustia-base`, que escribe
en 329, y se cargó con el lector de `mawrustia`. Fue la primera vez que el lector vio un archivo que
no escribió él.

## Qué se hizo en esta sesión

- Se recuperó la base que estaba dentro de `mawrustia 2.rar` (en `main`) y se puso en `crates/`:
  58 archivos. Antes el workspace apuntaba a crates que no existían, así que no compilaba.
- `--info <ruta>`: informe del mundo y comprobación de que el 7 se re-codifica igual.
- **La capa de red** (`src/net/`): acepta conexiones, manda el 163 y el 1, valida la versión del
  cliente y le entrega el 7, el 9, las 168 secciones 10 con sus extras y el 49. Un cliente que no
  habla 329 recibe un 2 con un motivo que nombra las dos versiones.
- **Los jugadores**: plaza (3), apariencia y nombre (4), entrada (12), presencia en los dos sentidos
  (14, 4, 16, 42), movimiento, golpes y muerte retransmitidos (13, 14, 117, 118) con el byte de dueño
  corregido, el reloj (18) cada segundo y la salida anunciada. El que muere reaparece con la vida
  llena. Si no hay plaza, el 2 lo dice.
- `Hello::encode` en el proto, con test de bytes, y la nota de `is_supported` corregida.
- Arreglado `init_tracing`: solo tenía el filtro, que decide pero no escribe, así que el servidor no
  imprimía nada.
- 19 tests del servidor: 6 del modelo del mundo y 13 de la red (flujo de entrada completo, cliente
  viejo, trama imposible, dos jugadores que se ven, movimiento, golpe, muerte, reaparición, reloj,
  salida, plazas y el relevo del día).
- `cargo fmt --all` sobre la base recuperada y un arreglo de clippy (`needless_late_init`).

## Cómo compilar, probar y verificar

```bash
cargo test --workspace

cargo run -p mawrustia -- --info /ruta/World.wld              # qué hay dentro del mundo
cargo run -p mawrustia -- --world /ruta/World.wld             # servirlo en 127.0.0.1:7777
cargo run -p mawrustia -- --world /ruta/World.wld --listen 0.0.0.0:7777

# El test contra un mundo real, que no se puede versionar:
MAWRUSTIA_TEST_WORLD=/ruta/World.wld cargo test -p mawrustia -- --ignored
```

Un `.wld` de prueba se genera con el binario de la otra rama:

```bash
cargo run --release -p terrustia -- --new Prueba --save /tmp/fixture.wld --headless
# y se para con SIGTERM para que guarde
```

El registro del servidor se filtra con `MAWRUSTIA_LOG` (`info` por defecto):
`MAWRUSTIA_LOG=mawrustia=debug cargo run -p mawrustia -- --world /tmp/fixture.wld`.

## Qué sigue, en orden

1. **Poblar el mundo en el flujo de entrada.** NPCs (23) y objetos (21/22) antes del 49, más el
   censo de corrupción/carmesí/sagrado, las casas de NPC y los estandartes. Sin eso el cliente carga
   y anda, pero por un mundo vacío. Antes hay que leer los NPCs del `.wld`, que el modelo todavía no
   guarda.
2. **El portero del handshake.** Vanilla rechaza los paquetes de juego que llegan antes del 12
   (`handshake_allows`); aquí se ignoran o se retransmiten.
3. **Inventario y cofres** (5, 30, 31, 32): abrir, mover y guardar.
4. **Guardar `.wld`** al cerrar, que hoy el lector es solo de lectura, y **generación de mundo**.
5. **Consola** y el panel de administración.

## Reglas de trabajo

- Investigar antes de cambiar: entender el mecanismo real, no adivinar.
- Cada afirmación sobre vanilla lleva cita al servidor descompilado (`NetMessage.cs:1772`,
  `WorldFile.cs:1470`, `Netplay.cs:256`). Una afirmación sin cita es una suposición y se marca como tal.
- Los tests no se escriben contra nuestras suposiciones: el del encabezado del mundo camina hacia
  atrás desde el puntero de la sección de tiles, para que falte un campo y falle.
- Nada de em dash. Commit en una rama, nunca en `main`. **Cada modificación se anota en
  `PROGRESS.md`** con lo hecho, lo que está en curso y el siguiente paso, y se empuja.

## La decisión pendiente

| Camino | Qué hay hoy | Qué falta | Coste |
|---|---|---|---|
| Reescritura `mawrustia` | protocolo 329, lector de `.wld`, capa de red que entrega el mundo | jugadores, tick, NPCs, objetos, guardar, generación, consola | es un servidor entero, pero el código es nuevo y corto (unas 1900 líneas hoy) |
| Servidor `terrustia` (PR #1) | servidor completo y probado, 2518 tests, WP1 y WP2 hechos, WP3 a medias | terminar WP3 (113 ids), WP4 (fuera de la LAN), WP5 (consola), pulido | renombrar crates y archivos, y decidir qué se tira de la reescritura |

Lo que recomiendo: si el objetivo es tener el servidor funcionando cuanto antes, seguir el PR #1 y
renombrar. Si el objetivo es un código propio y corto, seguir la reescritura y usar el PR #1 como
referencia y como generador de mundos de prueba (que es lo que ya se hizo aquí).

## Credenciales y entrega

El primer PAT que se pasó por chat era **de solo lectura**: la API devolvía `403 Resource not
accessible by personal access token` al crear un blob. El segundo **sí escribe**: sus scopes
incluyen `repo` y `workflow`, y el repositorio lo confirma con `push: true`.

Se empuja sin dejar el token en `.git/config`, pasándolo en la URL una sola vez:

```bash
git push https://x-access-token:$TOK@github.com/mecamawyz-crypto/mawrustia.git \
    HEAD:refs/heads/chore/restaurar-base-mawrustia
```

Los dos tokens se pegaron en una conversación, así que conviene revocarlos en
https://github.com/settings/tokens cuando el trabajo esté subido.
