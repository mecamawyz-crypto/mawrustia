# Provenance

`mawrustia-proto` is derived from `terrustia-proto` (https://github.com/bybrooklyn/terrustia),
Copyright (c) 2026 Brooklyn Halmstad, licensed under the MIT licence (see `LICENSE`).

terrustia targets Terraria 1.4.5.8 (protocol 326). This crate targets Terraria 1.4.6.2 (protocol
329). The 1.4.6.2 changes were transcribed from the shipped 1.4.6.2 `TerrariaServer.exe`:

- handshake string and release number: `Terraria329`;
- new packet ids 163 `ServerInfo`, 164 `PlayerPlatformInfo`, 165 `CustomServerAck`;
- WorldData (packet 7) byte 10 bit 5 is now `noSpidersSeed`; the layout is otherwise unchanged;
- the generated content tables are unchanged for now (the id counts in 1.4.6.2 match: tiles 754,
  NPCs 697, buffs 401); they will be regenerated against the 1.4.6.2 tree in a later pass.

The `LICENSE` file is terrustia-proto's original MIT licence and must stay with this crate.
