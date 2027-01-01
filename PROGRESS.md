# AVANCES

Bitácora de trabajo, de lo más reciente a lo más viejo. Cada entrada dice qué se hizo, qué se está
haciendo y qué viene después. El estado general y la decisión pendiente están en `ESTADO.md`.

Regla: **cada modificación se anota aquí antes de cerrar el paso**, con la evidencia que la respalda
y el siguiente paso concreto. Si no está aquí, no pasó.

---

## Ahora mismo (2027-01-01)

**Hecho:** el servidor existe y entrega el mundo. Un cliente que se conecta recibe el saludo 163 y
el 1 con `Terraria329`, se le valida la versión, pide el mundo (6) y las secciones de su spawn (8),
y recibe el 7, el 9 con las 168 secciones anunciadas, las 168 secciones 10 con sus cofres y el 49
que cierra el flujo.

**En curso:** nada a medias. El árbol está verde: `fmt`, `clippy -D warnings`, 414 tests de proto y
9 del servidor, más el test contra el mundo real.

**Siguiente paso:** el jugador. Sin el 3 (slot), el 4 (nombre y apariencia), el 12 (dónde aparece) y
el 13 (estado), un cliente real carga el mundo pero no llega a jugar. Ese es el siguiente corte, y
necesita el bucle de tick para el 13.

**Pendiente de decisión:** si esto sigue (reescritura) o si se continúa el servidor completo del
PR #1. Ver `ESTADO.md`.

---

## 2027-01-01 - Capa de red: el servidor ya entrega el mundo

### Hecho

- `crates/mawrustia/src/net/`: acepta TCP, un task por conexión, mundo compartido en `Arc`.
  - Al aceptar manda el 163 `ServerInfo` (vanilla lo manda antes del saludo, `Netplay.cs:256`) y el
    1 con `Terraria329`.
  - Valida el 1 del cliente. Si no es 329, manda un 2 `Kick` que nombra las dos versiones y cierra.
  - 6 `RequestWorldData` devuelve el 7.
  - 8 `SpawnTileData` devuelve el 7 otra vez (vanilla lo repite ahí), el 9 `StatusText` con la clave
    `LegacyInterface.44` y el número de secciones, las secciones 10 con sus extras, y el 49 que
    cierra el flujo.
  - Trama propia de Terraria: `[u16 largo][u8 id][payload]`, con el largo contando la trama entera.
    Un largo menor que 3 no se salta: cierra la conexión, porque el flujo está desincronizado.
- `Hello::encode` en el proto (el servidor también manda el 1), con su test de bytes, y la nota de
  `is_supported` corregida: ya no habla de 1.4.5.7/1.4.5.8, solo de la comparación exacta de vanilla.
- CLI: `--world <ruta> [--listen <addr>]` sirve, `--info <ruta>` informa. Antes `--world` solo
  informaba.
- Arreglado `init_tracing`: el registro tenía solo el filtro `Targets`, que decide pero no escribe,
  así que el servidor no imprimía nada. Faltaba la capa `fmt`.

### Verificado

- `cargo test --workspace`: 414 del proto (413 + el nuevo del saludo) y 9 del servidor.
- `cargo clippy --workspace --all-targets -- -D warnings` y `cargo fmt --all --check`: limpios.
- Contra el mundo real de 4200x1200 (`/tmp/fixture.wld`), con un cliente guionizado en Python que
  habla el protocolo a mano:

```
163 ServerInfo: port=7799 world='Prueba' host='runtime-...' 64 bytes
1 greeting: 'Terraria329'
7 WorldData: 170 bytes
7 WorldData again: 170 bytes
9 StatusText: steps=168 mode=2 key='LegacyInterface.44'
49 end of stream, payload 0 bytes
sections received: 168, 705872 bytes deflated
first: (0, 0, 200, 150) last: (4000, 1050, 200, 150)
```

- Los tres tests nuevos del servidor, por si el guion no basta: cliente completo (163, 1, 7, 7, 9,
  6 secciones que se inflan y se decodifican como lo haría el cliente, 49), cliente viejo rechazado
  con motivo, y trama de largo imposible.

### Lo que esto todavía no hace (y por eso un cliente real no llega a jugar)

- No manda el 3 `PlayerInfo`, ni el 12 `PlayerSpawn`, ni el 13 `PlayerState`, ni el 4 `PlayerInfo`
  del jugador. El cliente carga el mundo y se queda en la pantalla de conexión.
- No hay bucle de tick, ni estado del jugador, ni NPCs, ni objetos, ni guardado.

### Siguiente paso (concreto)

1. Contabilidad de slots: al aceptar, reservar un slot, mandar el 3, y liberarlo al cerrar.
2. `4` del cliente: nombre y apariencia, guardarlo en el jugador.
3. `12` `PlayerSpawn` en las coordenadas del mundo y `13` con vida, maná y posición.
4. Bucle de tick de 60 Hz que emita el 13 y el 6 de tiempo (`TimeSet`).

---

## 2027-01-01 - Restaurar la base y verificar el lector

### Hecho

- Recuperada la base de `mawrustia 2.rar` a `crates/` (58 archivos). El workspace apuntaba a crates
  que no estaban en el repositorio, así que no compilaba.
- `mawrustia --info <ruta>` (antes `--world`): tamaño, spawn, capas, secciones, censo de tiles,
  cofres y letreros, extras de la sección del spawn, y comprobación de que el 7 se re-codifica
  idéntico.
- 6 tests del modelo del mundo: recorte de secciones, `section_of` con negativos, extras por sección
  (filtro y orden), flags de semilla y geometría del 7.
- `cargo fmt --all` sobre la base recuperada y `needless_late_init` corregido en `wld.rs:611`.
- `ESTADO.md` y `README.md`.

### Verificado

- Lector contra un mundo 1.4.6.2 real: 4200x1200, 300 cofres, 168 secciones, 7 de 173 bytes que se
  re-decodifica igual.
- Suite de la otra rama (PR #1), para saber qué hay ahí: 2518 tests de librería, 152 de gameplay y
  18 de handshake, todos en verde.

### Siguiente paso (que ya se hizo arriba)

La capa de red.
