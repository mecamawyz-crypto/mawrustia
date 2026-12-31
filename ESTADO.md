# ESTADO — el punto de entrada, si vienes de cero

Un solo archivo para no perder la línea de avance. Si solo vas a leer uno, lee este; los demás
(`PROGRESS.md`, `TODO.md`, `docs/`) están enlazados desde aquí.

## Qué es esto

`mawrustia` es un servidor dedicado de Terraria escrito desde cero en Rust, no un envoltorio del
servidor oficial. Dos crates:

- `crates/terrustia` — el servidor: red, mundo, entidades, mundo generado, panel web, CLI.
- `crates/terrustia-proto` — el protocolo y los tipos del mundo, sin dependencias del servidor.

Objetivo de compatibilidad: **Terraria 1.4.6.2 = protocolo 329**, aceptando también 325 y 326
(1.4.5.7 / 1.4.5.8) porque los decodificadores toleran releases anteriores; solo la cadena del
handshake es estricta. La meta v0.0.1 es un reemplazo del servidor dedicado que se comporte igual que
el de vanilla, con dos excepciones documentadas (generación del mundo con semilla secreta y
micro-biomas → v0.0.2; y una regla de nivelación de líquidos de vanilla que está demostrablemente
mal, que corregimos).

## Cómo recuperar todo si el sandbox desaparece

El código vive en `https://github.com/mecamawyz-crypto/mawrustia`, rama
`chore/import-terrustia-base`, y ya está empujado. Además, la carpeta de entrega guarda una copia
descargable, que se regenera con un comando:

```bash
bash tools/export_delivery.sh          # o: just deliver
```

Deja en `/workspace/mawrustia-entrega/` (y se sirve por HTTP, ver abajo):

| Archivo | Qué es |
|---|---|
| `mawrustia.bundle` | toda la historia de git en un archivo; `git clone mawrustia.bundle mawrustia` |
| `mawrustia-src.tar.gz` | los fuentes del último commit, sin `.git` |
| `ESTADO.md` | este archivo, congelado con la copia |
| `COMMIT` | rama, commit y fecha de la copia |
| `SHA256SUMS` | `sha256sum -c SHA256SUMS` |

Se comprobó que el bundle se clona y deja el árbol limpio, y que el tarball contiene exactamente los
archivos versionados, ni uno menos. (El primer bundle no servía: esta copia de trabajo era *shallow*,
así que la historia se cortaba en el límite y `git clone` fallaba con «remote did not send all
necessary objects». Se arregló con `git fetch --unshallow` y creando el bundle con `--all`, que
además deja `HEAD` simbólico y permite clonar sin `-b`.)

Para descargarla desde fuera del sandbox, la carpeta se sirve en el host de trabajo:

```bash
python3 -m http.server 12000 --directory /workspace/mawrustia-entrega
# https://work-1-mehhdzjbvlhwndfg.prod-runtime.all-hands.dev/
```

## Dónde está cada cosa

| Archivo | Qué responde |
|---|---|
| `ESTADO.md` | este archivo: qué hay, qué sigue, cómo reanudar |
| `tools/export_delivery.sh` | reconstruye la carpeta de entrega (`just deliver`) |
| `PROGRESS.md` | la bitácora: qué se hizo cada día y por qué, en orden |
| `TODO.md` | el plan: work packages y backlog, con lo hecho marcado |
| `docs/upgrade-1.4.6.2.md` | la diferencia medida entre 326 y 329, con cita al servidor descompilado |
| `docs/wp3-field-parity.md` | WP3: paridad de campos, id por id, con veredicto y cita |
| `docs/packet-ids.tsv` | los 166 ids: dirección, cobertura, dónde se implementan |
| `docs/protocol-notes.md` | notas del protocolo que no caben en el código |
| `README.md` | qué es el proyecto y cómo se compila y se ejecuta |

## Estado por work package

- **WP1 — hablar 329. Hecho.** `CUR_RELEASE = 329`, `VERSION_STRING = "Terraria329"`,
  `SUPPORTED_RELEASES = [325, 326, 329]`. Los ids 163-165 existen; el 163 se codifica y se envía
  (66 bytes, igual que `NetMessage.cs:1772`), y el 164/165 los descarta el catch-all del despacho.
- **WP2 — archivos de mundo en 329. Hecho.** `MAX_VERSION`, `SAVE_VERSION` y
  `CURRENT_FILE_VERSION` a 329; se escribe `noSpidersSeed` (nuevo en 328). Verificado con el binario:
  genera, guarda en 329, recarga y vuelve a guardar.
- **WP3 — paridad de campos de los 162 ids compartidos. En curso.** Cuarenta y nueve comprobados campo
  a campo: el camino de entrada (3, 4, 5, 6, 7, 8, 10, 12, 13, 14, 16), las familias de tiles, NPC y
  proyectiles (17, 18, 19, 20, 21, 22, 23, 27, 28), la de cofres y letreros (31, 32, 33, 34, 46, 47,
  48, 80, 81, 82, 84, 85), la de contraseña, zonas y trabajos sueltos (36, 37, 38, 39, 40, 51, 52, 53),
  la de rotación y buffs (41, 50, 60) y la de invocaciones y lunas (61, 101, 102, 103, 104, 105).
  Cuarenta y cuatro coinciden; el 13 se parsea solo en parte a propósito; el 84 se retransmite sin
  parsear; el 82, el 85 y el 104 (tiendas, sin implementar) quedan como huecos de comportamiento.
  Dos eran fallos reales nuestros y están arreglados: el 51 retransmitía acciones que vanilla nunca
  reenvía (y con el índice de jugador que el cliente dijera), y el 50 reenviaba la lista de buffs sin
  tope, que es una escritura fuera de rango en el cliente de los demás. Falta el resto de tiendas.
- **WP4 — alcanzable desde fuera de la LAN.** Pendiente: UPnP y el `port_mapped` del paquete 163.
- **WP5 — interfaz CMD sencilla. Hecha la primera pieza.** El menú de arranque (`menu.rs`) es
  numerado, y en cuanto eliges arrancar cae al prompt pegajoso: es la tercera opción que se acordó
  (menú que cae al prompt). `Enter` arranca; `--no-menu` lo salta; sin terminal no aparece nunca, así
  que servicios, tuberías y tests arrancan como siempre. Las 18 órdenes, el autocompletado, el
  historial y el asistente `--setup` ya estaban. Queda decidir si la salida debe ir en español.

## Qué sigue, en orden

1. **Desbloquear el push** (lo único que no depende de mí). Detalle abajo.
2. **WP3 por familias**, en el orden en que un cliente los encuentra: tiles (17-22), NPC (23-28),
   proyectiles (27, 42, 82), objetos y drops (21-23, 90), cofres y letreros (31-34, 80-85), cableado y
   mecanismos (36-40, 51-53), eventos y jefes (61, 101-105). Una fila por id en
   `docs/wp3-field-parity.md`, **incluidos los que coinciden**.
3. **WP4**, luego **WP5**, luego el pulido hasta v0.0.1.

## Reglas del proyecto

- Cada avance se documenta y se empuja: el entendimiento tiene que sobrevivir a la sesión, no solo el
  código. Si algo no se puede empujar, se deja el bundle al día y se dice.
- Cada afirmación sobre vanilla lleva cita al servidor descompilado (`NetMessage.cs:1772`, etc.). Una
  afirmación sin cita es una suposición y se marca como tal.
- Los tests no se escriben contra nuestras propias suposiciones: el test del encabezado del mundo
  camina hacia atrás desde el puntero de la sección de tiles, para que falte un campo y falle.

## El push, resuelto (2026-12-31)

Estuvo bloqueado un tiempo: el `GITHUB_TOKEN` del entorno es un token de usuario de GitHub App sin
`Contents: write`, y no había ninguna instalación de esa App en la cuenta (`GET /user/installations`
devolvía `total_count: 0`), así que no era algo que se arreglara desde `Settings → GitHub Apps`. La
salida fue un PAT clásico con `repo` + `workflow` (la rama toca `.github/workflows/`, y sin ese scope
GitHub rechaza el push aunque `Contents` esté bien).

La rama `chore/import-terrustia-base` ya está en el remoto. El PAT que se usó quedó escrito en la
conversación, así que hay que **revocarlo** en `https://github.com/settings/tokens` y, para el
siguiente push, crear otro y meterlo como secreto `GITHUB_PAT` en vez de pegarlo en el chat.

El repositorio de trabajo era un clon *shallow* y se hizo `git fetch --unshallow`, así que ahora la
historia que lleva el bundle es la completa y se clona sin avisos.
