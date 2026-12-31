# Bitácora de avances

Este archivo es el registro cronológico del trabajo hecho en este repositorio. Existe porque una
sesión de agente puede perderse (sandbox sin disco, conversación cerrada) y con ella el
entendimiento acumulado. Lo que está aquí sobrevivió porque se subió a GitHub.

Regla: **ningún avance se queda sin registrar y sin subir.** Al cerrar una sesión de trabajo, la
entrada del día está escrita, el código compila, y todo está en un commit empujado al remoto.

## Qué es este repositorio

Servidor dedicado de Terraria escrito en Rust asíncrono, más un cliente headless que habla el
protocolo real. Cuatro crates: `terrustia-proto` (formato de red, sin I/O), `terrustia-client`,
`terrustia` (el servidor) y `terrustia-codegen` (herramienta de desarrollo, fuera del build normal).

Nota original del repositorio, conservada tal cual: "server multijugador para terraria 1.4.6.2
basado en rust tod bidecodeado".

Material de referencia que no es código fuente vive en `reference/`: el binario del servidor oficial
de Windows (`TerrariaServer.exe`), su `runtimeconfig`, y el zip del que se importó el árbol actual.

## Protocolo de trabajo

1. Investigar antes de cambiar: entender el mecanismo real, no adivinar.
2. Cambiar poco y verificar: `cargo build`, `cargo test`, `cargo clippy` cuando aplique.
3. Registrar el avance en este archivo, con la evidencia (comando y resultado).
4. Commit en una rama, nunca directo en `main`, y push al remoto. Un pull request por tema.
5. Nada de credenciales, mundos guardados (`*.wld`) ni binarios de build en el repo.

## Estado del entorno verificado

- Toolchain: `rustup` con la versión que fija `rust-toolchain.toml` (1.97.1), componentes
  `clippy` y `rustfmt`. Instalado en el sandbox, no viene preinstalado.
- `cargo build -p terrustia` compila limpio. El proyecto tiene `warnings = "deny"`, así que un
  warning rompe el build: compilar sin errores ya implica cero warnings.
- Herramientas ausentes por ahora: `just`, `bun` (solo para el panel web), `cargo-deny`,
  `cargo-fuzz`. Docker sí está disponible.
- `unzip` no existe en la imagen; para extraer archivos usar `python3 -c "import zipfile; ..."`.

## Bitácora

### 2026-12-30: importación del árbol y base verificada

Contexto: una sesión anterior murió con `[Errno 28] No space left on device` y su trabajo se
perdió porque nunca se subió. El repositorio solo tenía el zip, el `.exe` y un README de una línea.

Hecho:

- Extraído el zip y publicado el árbol completo del proyecto en la raíz del repositorio.
- Movido el material de referencia (`.exe`, `runtimeconfig`, zip) a `reference/`.
- Instalado el toolchain 1.97.1 en el sandbox.
- Verificado el build: `cargo build -p terrustia` termina en 2m06s sin errores.
- Verificado el arranque real: con `-n smoke --headless -l 127.0.0.1:7788` genera un mundo
  4200x1200 crimson, escucha en el puerto, y al recibir SIGTERM guarda el mundo (1,9 MB) en 165 ms
  con `World saved`. El binario de debug pesa 152 MB y `--help` lista las opciones esperadas.
- Creado este archivo y la sección de flujo de trabajo en `AGENTS.md`.

### 2026-12-30 (segunda entrada): objetivo fijado y hueco de protocolo medido

Objetivo del proyecto, fijado por el operador: servidor multijugador **no local**, con interfaz
sencilla en CMD, **compatible con Terraria 1.4.6.2**.

Hallazgo principal: el proyecto habla el release **326** (1.4.5.8) y 1.4.6.2 habla el **329**. El
dato no viene de memoria ni de un changelog: `reference/TerrariaServer.exe` es el servidor oficial
1.4.6.2 (ensamblado .NET de 24,9 MB), descompilado con `ilspycmd` fuera del repositorio, y ahí está
`Main.cs:225  public const int curRelease = 329`.

Diferencias medidas entre 326 y 329:

- Handshake exacto `"Terraria329"` (`NetMessage.cs:186`, `MessageBuffer.cs:470`). No admite rango.
- Tres paquetes nuevos, sin renumerar nada: **163 ServerInfo**, **164 PlayerPlatformInfo**,
  **165 CustomServerAck** (`MessageID.cs`, handlers en `MessageBuffer.cs:4856/4865/4891`).
- Fichero de mundo en versión **329** (`WorldFile.cs:1215`, `:1252`) y un flag nuevo en la cabecera,
  `skyblockWorld` (`Main.cs:349`), o sea un seed secreto más.
- Queda sin medir si algún paquete existente cambió de campos: eso es el paquete de trabajo 3.

Plan escrito en `docs/upgrade-1.4.6.2.md`, en cinco paquetes de trabajo: hablar 329, mundo 329,
paridad campo a campo de los 162 paquetes compartidos, exponer el servidor fuera de la LAN, e
interfaz de consola.

Estado de la parte multijugador, verificado en el código: el servidor ya escucha en `0.0.0.0:7777`
por defecto, ya tiene mapeo de puerto UPnP en `upnp.rs`, límites de conexiones por dirección,
contraseña, whitelist y grupos. La consola ya tiene 18 comandos con autocompletado, historial y un
asistente `--setup`. Lo que falta ahí es verificación real y decidir qué significa "sencilla".

Herramientas añadidas al sandbox para esta investigación: .NET SDK 8, runtime 6 (lo exige
`ilspycmd` 8.2) e `ilspycmd`. El árbol descompilado vive en `/workspace/decompiled`, fuera del repo,
porque el proyecto prohíbe commitear código del juego descompilado.

Bloqueo abierto: **el push a GitHub falla con 403** porque el token no tiene scope de escritura
(`x-oauth-scopes` vacío). Los commits existen solo en el sandbox hasta que se arregle.

Pendiente de decidir con el usuario:

- El README del repositorio decía Terraria 1.4.6.2 y el proyecto entero dice 1.4.5.8, protocolo
  326. Resuelto: el objetivo es 1.4.6.2, o sea subir el protocolo a 329.
- Qué significa "interfaz sencilla en CMD": menú numerado, salida en español, o las dos cosas.

### 2026-12-30 (tercera entrada): el servidor ya habla 329, no solo lo sabe

Se cerró el paquete de trabajo 1 de `docs/upgrade-1.4.6.2.md`: el servidor anuncia y acepta el
release **329**, que es el de Terraria 1.4.6.2. Ya no es un plan, es código que compila y pasa tests.

Qué cambió, y por qué en ese orden:

- `crates/terrustia-proto/src/id.rs`: `CUR_RELEASE = 329`, `VERSION_STRING = "Terraria329"`,
  `SUPPORTED_RELEASES = &[325, 326, 329]`, más los ids **163 `SERVER_INFO`**, **164
  `PLAYER_PLATFORM_INFO`** y **165 `CUSTOM_SERVER_ACK`** con sus nombres en `name()`. El test que
  avisa cuando Terraria se mueve se actualizó en vez de borrarse: la próxima subida encuentra ahí
  las instrucciones y las tres cosas que hay que revisar (versión, paquete 7, formato de guardado).
- `crates/terrustia-proto/src/packets.rs`: `ServerInfo::encode` escribe el paquete 163 campo a campo
  como `NetMessage.cs:1772` (puerto, nombre del mundo, nombre del host, ancho, crimson, modo de
  juego, máximo de jugadores, jugadores dentro, una cadena que el cliente descarta, y el par
  dirección/puerto solo si hubo mapeo UPnP). `Hello::release()` extrae el número del saludo.
- `crates/terrustia/src/game/server/dispatch.rs`: `send_server_info` se llama desde `on_hello` y
  **solo** si el cliente anunció 329 o más. Vanilla lo manda al aceptar la conexión, antes del
  saludo; aquí es imposible, porque hasta que el cliente dice qué release habla no se sabe si tiene
  caso para el id. Un frame más tarde es la desviación más pequeña y honesta.
- `crates/terrustia/src/net/listener.rs` + `game/server/mod.rs`: `ServerEvent::Listening` lleva la
  dirección real del listener a la tarea de juego. Sin eso, el 163 anunciaba el puerto de la
  configuración, que puede ser `0` cuando el kernel elige; el test lo detectó (decía 7777 con el
  socket en 40603) y se arregló en el origen en vez de aflojar el assert.
- 164 y 165 se dejan al catch-all del dispatch, no llevan handler. El framing lleva longitud, así
  que un id no manejado no puede desincronizar nada: el frame se descarta entero. Un handler
  añadiría un decodificador que nadie lee. Queda escrito así en `docs/packet-ids.tsv`.

Verificación ejecutada:

- `cargo test -p terrustia-proto`: 409 tests en verde, incluidos el nuevo round-trip de 163 y el
  test de releases actualizado.
- `cargo test -p terrustia --test handshake`: 18 en verde. El helper `join` ahora espera 163 antes
  del slot, y hay dos tests nuevos: uno lee los campos de 163 de un socket real y comprueba que el
  puerto es el que se alcanza de verdad; el otro afirma que un cliente `Terraria326` **no** recibe
  163, que es la mitad del gate que evita romper clientes viejos.
- `cargo test -p terrustia`: 2504 tests unitarios + 151 de gameplay + el resto de binarios, todos en
  verde. Fallan solo `static_assets_and_the_unclaimed_flow_work_over_a_real_socket` y
  `the_console_panel_command_starts_and_stops_a_real_listener` con "panel assets not built": el panel
  web necesita `bun`, que no está instalado en este sandbox. Es del entorno, no del protocolo.
- `cargo clippy -p terrustia-proto -p terrustia --all-targets`: limpio (el proyecto tiene
  `warnings = "deny"`).

El auditor de paquetes tenía un agujero que esta subida destapó: `MAX_ID` era un `162` escrito a
mano, así que con 163-165 en `id.rs` seguía validando 163 ids y llamándolo acuerdo. Ahora el techo
sale de `id.rs`, valida **166** ids, y el preámbulo de `docs/packet-coverage.md` se genera con el
release y el rango en vez de llevarlos escritos. La lista honesta de ids "live" sin implementación
creció de 3 a 5: 164 y 165 aparecen ahí porque no los implementamos, y eso es lo que hay que leer.

Lo que **no** está hecho, dicho sin adornos: el formato de guardado sigue en 326 (WP2), así que un
`.wld` guardado por 1.4.6.2 todavía se rechaza por nombre; no hay paridad campo a campo de los 162
paquetes compartidos (WP3); el 163 anuncia `port_mapped: None` hasta que el UPnP se conecte de
verdad (WP4); y nada de esto se probó contra un cliente real, porque en este entorno no hay cliente.

### Bloqueo de subida, diagnosticado (mismo día)

El push sigue fallando, pero ya no es un misterio. El token que hay en el entorno empieza por
`ghu_`, o sea es un **token de usuario de una GitHub App**, no un PAT clásico. Ese tipo de token no
lleva scopes OAuth (`x-oauth-scopes` sale vacío, que es lo normal en ellos) y sus permisos son los de
la instalación de la app. La instalación no tiene escritura en este repositorio:

```
$ curl -X POST .../repos/mecamawyz-crypto/mawrustia/git/blobs -d '{"content":"probe",...}'
http=403
msg: Resource not accessible by integration
```

Ese `Resource not accessible by integration` es la respuesta de GitHub cuando la app no tiene el
permiso, no cuando el usuario no lo tiene: `GET /repos/...` con el mismo token devuelve
`permissions: {admin: true, push: true, ...}`, que describe al usuario, no a la app. Y `git push`
falla con `Permission to mecamawyz-crypto/mawrustia.git denied to mecamawyz-crypto` / 403.

Para desbloquearlo hace falta una de estas dos, y solo el operador puede hacerlas:

1. Instalar/actualizar la GitHub App de este entorno con permiso de **Contents: read and write**
   (y **Workflows: read and write**, porque la rama que hay que subir toca `.github/workflows/`).
2. O dar un PAT con escritura: clásico con scopes `repo` y `workflow`, o fino con *Contents:
   read and write* y *Workflows: read and write* sobre este repositorio.

Con cualquiera de los dos, el push es un comando: la rama `chore/import-terrustia-base` ya tiene los
tres commits y el árbol de trabajo está limpio.

Prueba de extremo a extremo, no solo tests: servidor real headless
(`./target/debug/terrustia -n smoke329 --headless -l 127.0.0.1:7791`) y el cliente de sondeo del
propio repo (`cargo run --example probe -- 127.0.0.1:7791`), que anuncia `Terraria329`. La secuencia
recibida empieza como debe:

```
connected to 127.0.0.1:7791
<- 163 ServerInfo                       66 bytes
<-   3 PlayerInfo                        2 bytes
   assigned slot 0
<-   7 WorldData                       172 bytes
```

El 163 va primero, mide 66 bytes (los campos de `NetMessage.cs:1772` con el nombre del host real), y
el handshake continúa con normalidad hasta el mundo. Al cerrar con SIGTERM guardó el mundo en 167 ms.
Queda en `/tmp/smoke329`, fuera del repositorio.

### 2026-12-31: el formato de mundo también es 329 (WP2)

El paquete 2 pedía tres cosas: subir las constantes, escribir el campo nuevo y no romper la lectura de
mundos viejos. Antes de tocar nada se midió el cambio real en el código descompilado, y el resultado
corrigió una nota anterior de este repositorio: `Main.skyblockWorld` **no** es nuevo de 1.4.6.2 — se
escribe en `WorldFile.cs:1290` y se lee tras un `version >= 302` en `:2070`, o sea existe desde 1.4.4
y este servidor ya lo emitía. El único campo que apareció entre 326 y 329 es `noSpidersSeed`: se
escribe en `:1470`, se lee en `:2557` con guarda `version >= 328`, y va al final del bloque de
semillas, justo antes del manifiesto de generación.

Con eso claro, el cambio quedó en tres constantes y un byte:

- `wld::MAX_VERSION` 326 → 329 y `wld_save::SAVE_VERSION` 326 → 329, con las citas de `:1215` (lo que
  escribe 1.4.6.2) y `:3515` (lo que rechaza). `tile_entity::CURRENT_FILE_VERSION` los sigue a 329.
- `wld_save` escribe `noSpidersSeed = false` entre `noLightningSeed` y el manifiesto. Es el único
  cambio de forma; el resto del encabezado no se movió, así que los desplazamientos que el lector usa
  para parchear (reloj, luna, progreso, lluvia, minerales, paisaje) siguen siendo válidos.
- El lector no necesitó código nuevo: salta el bloque de semillas y el manifiesto por diseño, así que
  un archivo 326 y uno 329 recorren el mismo camino. Lo único que estorbaba era el techo.

La prueba que de verdad vigila esto no es «guarda y carga»: un encabezado al que le falta un campo
delante del manifiesto se sigue leyendo, porque el lector no lo mira. Así que el test nuevo ancla en
el puntero de la sección de tiles del propio archivo, camina hacia atrás y exige que el manifiesto sea
lo último del encabezado y que `noSpidersSeed` sea el byte inmediatamente anterior. Si alguien pierde
o añade un campo ahí, ese test falla y el resto no.

Prueba de extremo a extremo con el binario, no solo tests:

```
$ ./target/debug/terrustia -n wp2 --headless -l 127.0.0.1:7795   # genera y guarda al cerrar
  World saved (178 ms)
$ python3 -c "...struct.unpack('<i', open('worlds/wp2.wld','rb').read(4))"
329
$ ./target/debug/terrustia -w worlds/wp2.wld --headless -l 127.0.0.1:7796
  world       wp2 · 4200 × 1200 · crimson          # cargó, no lo rechazó
$ # tras cerrar, el archivo vuelve a decir 329
```

De paso: el cartel de arranque seguía diciendo «Terraria 1.4.5.8 · protocol 329», que es una
contradicción en la primera línea que ve el operador. Ahora dice `1.4.6.2`.

Suites: `terrustia` lib 2507 pasan (3 nuevas), `terrustia-proto` 409, y las de integración
`new_world_cli`, `resume_world_cli`, `world_switch` y `handshake` (18) siguen en verde.

El commit existe («Write world files at 329», la cabeza de esta rama), pero **no está subido**: el
push vuelve a fallar igual que ayer, `403 Permission to mecamawyz-crypto/mawrustia.git denied`, y la
API de escritura (`POST /git/blobs`) responde `Resource not accessible by integration`. Sigue
haciendo falta un token con escritura (ver la entrada del bloqueo). Como el requisito es no perder
el trabajo aunque el remoto no esté disponible, la rama completa quedó además en un bundle fuera del
repositorio:

```
$ git bundle create /workspace/mawrustia-chore-import-terrustia-base.bundle chore/import-terrustia-base
```

Se recupera con `git clone mawrustia-chore-import-terrustia-base.bundle` desde cualquier máquina.

### 2026-12-31 (segunda entrada): WP3 empieza por el camino de entrada

WP3 es el paquete que decide si «compatible con 1.4.6.2» es cuestión de días o de semanas: los ids no
se renumeraron, pero un paquete que creció un campo desincroniza al cliente cuarenta mensajes después
de entrar, sin error visible. Se empezó por los once ids que todo cliente recorre antes de ver un
tile, comparando el escritor de `NetMessage.cs` (o el lector de `MessageBuffer.cs`) con nuestro codec,
campo por campo: 3, 4, 5, 6, 7, 8, 10, 12, 13, 14 y 16.

Diez coinciden exactamente. El resultado se guarda en `docs/wp3-field-parity.md`, con la cita de cada
uno, porque una tabla que solo lista diferencias no distingue «comprobado y de acuerdo» de «nunca
abierto». Tres hallazgos que justifican el ejercicio:

- El paquete 4 manda la máscara de accesorios ocultos como `ushort` (`WriteAccessoryVisibility`,
  `NetMessage.cs:2044`), no como `BitsByte`. Por analogía con el resto del protocolo es fácil poner un
  byte, y entonces los siete colores y los tres bytes de flags que vienen detrás quedan corridos.
- El paquete 7 lleva once bytes de flags y lo único nuevo de 1.4.6.2 es el *significado* del bit 0 del
  último (`Skyblock.lowTiles`), que un mundo normal escribe en cero. La forma no cambió.
- El paquete 13 trae hasta tres bloques opcionales al final (montura, posiciones del Poción de
  Retorno, cámara). Nosotros leemos flags, objeto seleccionado, posición y velocidad opcional, y
  reenviamos el resto tal cual con `rewrite_owner`, así que hoy es correcto; dejaría de serlo el día
  que alguien reencodee un 13 desde la estructura, y el comentario de la estructura lo dice.

Lo que queda es la mitad grande (tiles, NPC, proyectiles, cofres, mecanismos, jefes), listado por
familias en el mismo documento. Es trabajo mecánico y acumulativo, no una incógnita.

### 2026-12-31 (tercera entrada): una carpeta que se puede descargar

El operador pidió dos cosas: un archivo que evite perder la línea de avance, y el código en una
carpeta accesible mientras el push siga bloqueado. La primera es `ESTADO.md`, en la raíz: qué es el
proyecto, qué work packages están hechos, qué sigue en qué orden, las reglas del proyecto y el estado
real del push. `README.md` apunta a él, así que no hay que saber que existe para encontrarlo.

La segunda es `/workspace/mawrustia-entrega/`, y se regenera con `bash tools/export_delivery.sh`
(o `just deliver`): bundle con toda la historia, tarball de los fuentes, `ESTADO.md`, `COMMIT` y
`SHA256SUMS`, más una página `index.html` para descargarlo desde el navegador. Se sirve en el host de
trabajo (puerto 12000) y se comprobó desde fuera que responde.

Y aquí apareció un fallo que conviene recordar: **el primer bundle no se podía clonar**. Este árbol
de trabajo era un clon *shallow*, así que la historia se cortaba en el límite, y `git clone` del
bundle moría con «remote did not send all necessary objects». Un respaldo que no se restaura no es un
respaldo. Se arregló con `git fetch --unshallow` (la historia real son 11 commits, no 115 refs) y
creando el bundle con `--all`, que además incluye `HEAD` simbólico: sin eso, el clon salía en un
`master` vacío. Las dos cosas se verificaron clonando de verdad y comparando el tarball contra
`git ls-files`: ni un archivo de menos, ni uno de más.

### 2026-12-31 (cuarta entrada): el código está en GitHub

El push llevaba sesiones en 403. La causa no era la que suponía: el `GITHUB_TOKEN` del entorno es un
token de usuario de una GitHub App, y `GET /user/installations` devuelve `total_count: 0` — no hay
instalación ninguna que ajustar. Las cabeceras lo confirmaban: `x-oauth-scopes` vacío y
`x-accepted-github-permissions: allows_permissionless_access=true`, es decir, un token que solo puede
leer lo público. Cambiar permisos en `Settings → GitHub Apps` no habría servido de nada.

Con un PAT clásico con `repo` y `workflow` la rama subió a la primera. `workflow` no es opcional: la
rama toca `.github/workflows/`, y sin ese scope GitHub rechaza el push aunque `Contents` esté bien.

Queda una tarea de higiene: el PAT viajó por el chat, así que está escrito en el historial de la
conversación. Hay que revocarlo y, para el siguiente push, crear otro y dejarlo como secreto
`GITHUB_PAT`.

### 2026-12-31 (quinta entrada): el menú de arranque

WP5 quedó decidido como «menú que cae al prompt», y eso es lo que hay en `menu.rs`: cinco opciones
(arrancar, servir un mundo de `worlds/`, generar uno nuevo, ver la configuración efectiva, salir),
`Enter` para arrancar, y al elegir arrancar el menú desaparece y el prompt pegajoso toma el terminal.

Tres cosas que costaron más de lo que parecía:

1. **Dónde va.** Justo después de `resume_from_save_target` y antes de generar o cargar el mundo:
   después de eso ya no se puede cambiar de mundo, y antes de eso la línea «world» del menú mentiría
   sobre lo que se va a servir.
2. **Elegir mundo mueve también el destino de guardado.** Cargar `A.wld` y autoguardar en `B.wld` es
   exactamente cómo un servidor se come el mundo que nadie abrió. La opción 2 fija los dos.
3. **Lectura del terminal.** La primera versión usaba `stdin` con búfer, y el menú se tragaba las
   líneas que venían detrás: un `1` seguido de `stop` dejaba el `stop` dentro del búfer del menú y el
   prompt no lo veía nunca. Ahora lee del dispositivo del terminal byte a byte. Queda un residuo que
   no está en nuestra mano: si se pega texto, el salto de línea final llega mientras el terminal está
   en modo cocido y la disciplina de línea se lo come antes de que exista el modo crudo del prompt. El
   comando pegado se ve en el prompt, solo falta el Enter — visible, no silencioso. Está escrito en el
   doc del módulo.

Sin terminal no aparece nunca (`--headless`, `--no-menu`, stdin que no es TTY), así que los servicios,
las tuberías y los tests arrancan como antes: los 2516 tests de la lib y los de CLI siguen verdes.

### 2026-12-31 (sexta entrada): contraseña, zonas, trabajos sueltos y buffs

Once ids más de WP3 (36, 37, 38, 39, 40, 51, 52, 53, 41, 50, 60), cuarenta y tres en total. Ocho
coinciden tal cual. Dos no, y los dos eran fallos nuestros que **sí se notan jugando**:

1. **El 51 retransmitía de más.** Vanilla reenvía exactamente dos de sus ocho acciones (el sonido de
   un golpe y un pastel que se libera); las demás son trabajo local de cada lado o trabajo del
   servidor. Nosotros reenviábamos todo lo que no reconocíamos, tal cual, incluido el byte de jugador
   que el cliente decía ser: un cliente modificado podía hacer que todos los demás oyeran un golpe a
   los pies de otro, y podía colar bytes arbitrarios a todos los clientes por un id que aceptamos.
   Ahora la acción 2 sale con el slot del que la manda y la 10 con el byte de jugador a cero, como
   `MessageBuffer.cs:2872-2878`, y nada más se reenvía.
2. **El 50 reenviaba la lista de buffs sin tope.** El lector de vanilla escribe cada entrada en
   `buffType[n]` sin mirar el tamaño del array (`MessageBuffer.cs:2796-2822`) y un jugador tiene 44
   huecos (`Player.cs:1525`). Sesenta entradas no son un desacuerdo sobre buffs: son una escritura
   fuera de rango dentro de cada otro cliente que lee la retransmisión, o sea una desconexión de todo
   el servidor provocada por un cliente. Ahora la lista se parsea, se corta en 44 y se reconstruye con
   un solo terminador; y una lista que llega sin terminador es un paquete truncado, se ignora en vez
   de vaciar los buffs que el jugador ya tenía.

Un dato que conviene tener a mano para no volver a equivocarse: **el 53 escribe el id del buff como
`ushort`** y el 50 también, mientras que el 50 de jugador y el 53 de NPC se parecen lo bastante como
para copiar el ancho del vecino. Y el 41 lleva un `float` de rotación entre dos `short`, no un `short`
escalado.

Huecos que quedan anotados, no arreglados: el 36 no genera hadas al entrar en el Hallow
(`NPC.Spawner.SpawnFaelings` no existe en nuestro servidor), el 52 no manda el cuadrado de tiles de
2x2 que vanilla manda detrás (los clientes ya aplican el cambio con la propia retransmisión del 52),
y el 60 acepta índices de NPC hasta 255 donde vanilla expulsa al que manda si pasa de `Main.maxNPCs`.

Tests nuevos: `only_the_two_relayed_misc_data_actions_reach_other_players` (integración, dos
clientes), y dos unitarios sobre el tope de la lista de buffs. Suite completa en verde: 2518 de lib,
152 de gameplay.

### 2026-12-31 (séptima entrada): invocaciones, pilares y lunas

Seis ids más (61, 101, 102, 103, 104, 105), cuarenta y nueve en total, y esta vez nada que arreglar:
cinco coinciden tal cual y el sexto no está implementado. Lo que sí salió de leerlos es una trampa
para el futuro: **el 104 (tiendas) escribe la cantidad como `float` y su propio lector la lee como
`short`** (`NetMessage.cs:1473` contra `MessageBuffer.cs:4087`). Las dos no pueden tener razón a la
vez, y el lector es el que corre en el cliente de verdad, así que el día que haya tiendas hay que
seguir el lector y dejar anotada la discrepancia en vez de copiar el escritor porque "parece el lado
del envío".

Del resto, lo que merece recordarse: el 61 lleva dos vocabularios en el mismo `short` (tipo de NPC si
es positivo, código de evento si es negativo; -4 luna de calabazas, -5 luna de escarcha, -6 eclipse,
-7 invasión marciana, -10 luna de sangre, -11 y -17 los dos libros de combate) y los cuatro `ushort`
del 101 van en orden solar/vórtice/nebula/estelar, no por id. El 103 manda también el máximo del
contador (3600) en cada envío, así que el cliente no necesita saberlo.

Sin cambios de código, así que la suite sigue igual: 2518 de lib y 152 de gameplay, en verde.
