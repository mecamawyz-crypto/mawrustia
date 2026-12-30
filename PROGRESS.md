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

Pendiente de decidir con el usuario:

- El README del repositorio decía Terraria 1.4.6.2 y el proyecto entero dice 1.4.5.8, protocolo
  326. Falta aclarar si el objetivo es 1.4.6.2.
- Objetivo funcional: jugar con cliente real, desarrollar una mecánica concreta, o el panel web.
