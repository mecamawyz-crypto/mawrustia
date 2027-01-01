# AVANCES

Bitácora de trabajo, de lo más reciente a lo más viejo. Cada entrada dice qué se hizo, qué se está
haciendo y qué viene después. El estado general y la decisión pendiente están en `ESTADO.md`.

Regla: **cada modificación se anota aquí antes de cerrar el paso**, con la evidencia que la respalda
y el siguiente paso concreto. Si no está aquí, no pasó.

---

## Ahora mismo (2027-01-01)

**Hecho:** el servidor tiene jugadores y sabe de golpes y muertes. Un cliente recibe su plaza (3),
dice quién es (4), entra (12), y a partir de ahí se ve con los demás: presencia en los dos sentidos
(14, 4, 16, 42), movimiento, golpes y muerte retransmitidos (13, 14, 117, 118) con el byte de dueño
corregido, el reloj (18) cada segundo y la salida anunciada. El que muere vuelve con la vida llena
cuando reaparece.

**En curso:** nada a medias. Árbol verde: `fmt`, `clippy -D warnings`, 414 tests de proto y 19 del
servidor, más el test contra el mundo real.

**Entrega:** rama en `origin/chore/restaurar-base-mawrustia`, con el PR #2 abierto como borrador.

**Siguiente paso:** el mundo no está poblado. Falta mandar los NPCs y los objetos del mundo en el
flujo de entrada (23 y 21/22) antes del 49, el censo de corrupción/carmesí/sagrado, las casas de los
NPCs y los estandartes. El modelo del mundo hoy solo guarda tiles, cofres y letreros, así que hay que
leer los NPCs del `.wld` primero.

**Pendiente de decisión:** si esto sigue (reescritura) o si se continúa el servidor completo del
PR #1. Ver `ESTADO.md`.

---

## 2027-01-01 - Golpes, muerte y reaparición

### Hecho

- **117 `PlayerHurtV2` y 118 `PlayerDeathV2`** se retransmiten con el byte de dueño corregido. Los
  dos nombran al jugador en su primer byte, así que la misma corrección sirve para ambos. El daño no
  se simula: se retransmite, que es lo que hace vanilla en un servidor dedicado.
- **La muerte deja la plaza en cero** hasta que el cliente manda otro 12. Al reaparecer se le
  devuelve la vida al máximo, y los demás lo ven porque la presencia que se les manda lleva el 16 con
  la vida ya restaurada. Sin eso, todo lo que pregunte si alguien está vivo lo ignora para siempre.

### Verificado

- `cargo test --workspace`: 414 de proto y 19 del servidor, 0 fallos.
- `clippy -D warnings` y `fmt --check`: limpios.
- Dos clientes contra el mundo real:

```
Beto recibio: [14, 4, 16, 42, 139, 117, 118, 18]
ok: golpe y muerte con el duenio correcto
Beto recibio tras la reaparicion: [14, 4, 16, 42, 12]
ok: Ana vuelve con 100/100 de vida
```

### Lo que esto todavía no hace

- No hay combate simulado: si el cliente no manda el daño, el servidor no lo inventa. Los NPCs y los
  proyectiles tampoco pegan, porque no hay NPCs.
- No hay inventario, ni cofres, ni colocación de tiles, ni guardado.
- Un cliente que manda paquetes de juego antes de su 12 no se rechaza: se ignoran o se retransmiten.
  Vanilla lo patea (`handshake_allows`); aquí falta ese portero.

---

## 2027-01-01 - Jugadores: presencia, movimiento y reloj

### Hecho

- `net/mod.rs` reorganizado alrededor de estado compartido: un `Mutex` con las plazas, y una cola
  por cliente que drena un task escritor. Un cliente lento se frena solo a sí mismo; nadie escribe
  al socket de otro.
- **Plazas.** Al aceptar se reserva una y se manda el 3. Sin plaza, el 2 explica que está lleno.
  Al cerrar, la plaza se libera y se anuncia la salida.
- **4 `SyncPlayer`.** Se guarda tal cual y se lee el nombre (va después de slot, variante de piel,
  variante de voz, tono y pelo). Un cambio en vivo se retransmite; el primero llega con la presencia.
- **12 `PlayerSpawn`.** Es el cliente diciendo que está dentro, no el servidor: es el punto en el
  que vanilla pone `State 10`. A partir de ahí el jugador cuenta como activo y se le presenta a los
  demás, y los demás a él (14, 4, 16, 42), que es `introduce`.
- **13 `PlayerControls` y 14 `PlayerActive`** retransmitidos con el byte de dueño corregido al slot real.
- **16 y 42** se recuerdan (vida, maná) para poder repetirlos cuando alguien entra después.
- **Reloj.** Un task avanza el tiempo 60 unidades por segundo (la escala de `Main.time`) y manda el
  18 a todos los que están jugando. El día dura 54000 y la noche 32400, con el relevo incluido.
- **139** se manda solo si el cliente viene por loopback, que es la única regla que usa
  `DoesPlayerSlotAsAHost`.

### Verificado

- `cargo test --workspace`: 414 de proto y 17 del servidor (9 nuevos de esta capa), 0 fallos.
- `clippy -D warnings` y `fmt --check`: limpios.
- Contra el mundo real, dos clientes guionizados a la vez:

```
Ana slot 0  Beto slot 1
Ana recibió:  [139, 14, 4, 16, 42, 12, 13, 18]
Beto recibió: [14, 4, 16, 42, 139, 18]
ok: presencia en los dos sentidos, movimiento retransmitido y reloj
Ana tras la salida de Beto: [13, 18, 14]
ok: la salida se anuncia
```

- Tests nuevos: dos jugadores se ven (presencia y aspecto con el nombre correcto), el movimiento
  llega al otro con el dueño corregido, el reloj llega, la salida se anuncia, el servidor no da la
  misma plaza dos veces, y el reloj da la vuelta al final del día.

### Lo que esto todavía no hace

- El mundo se entrega vacío: no hay NPCs ni objetos en el flujo de entrada, ni censo de
  corrupción, ni casas de NPC, ni estandartes. El cliente carga y anda, pero el mundo está pelado.
- No hay daño, ni muerte, ni inventario, ni cofres, ni colocación de tiles.
- No hay guardado: lo que pase en la sesión se pierde.
- La cola por cliente no tiene presupuesto: si alguien deja de leer, su task se queda esperando y
  el relay hacia él se acumula en la cola de los demás solo hasta el límite de 256 tramas.

### Siguiente paso (concreto)

1. Mandar los NPCs y objetos del mundo antes del 49 (`NetMessage.SendData` 23 y 21/22).
2. Censo de corrupción/carmesí/sagrado (el cliente lo pide para la Dryad) y casas de NPC.
3. Guardado del `.wld` al cerrar, que hoy el lector es solo de lectura.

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
