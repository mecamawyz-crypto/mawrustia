# Moving from release 326 to 329 (Terraria 1.4.6.2)

This file records what actually differs between the release this server speaks (326, Terraria
1.4.5.8) and the one the target clients speak (329, Terraria 1.4.6.2), and the order to close the
gap. It is evidence, not a plan of record: the backlog stays in `TODO.md`.

## Where the evidence comes from

`reference/TerrariaServer.exe` is the official 1.4.6.2 dedicated server, a .NET Framework 4.0
assembly of 24.9 MB. It was decompiled with `ilspycmd` into `/workspace/decompiled` (outside the
repository on purpose: no decompiled game source is ever committed here). Every line number below
points into that decompiled tree. To reproduce:

```sh
dotnet tool install -g ilspycmd --version 8.2.0.7535
ilspycmd reference/TerrariaServer.exe -o /path/outside/the/repo -p
```

## What changed, with citations

### 1. The protocol number and the handshake

- `Terraria/Main.cs:225`: `public const int curRelease = 329;`
- `Terraria/NetMessage.cs:186`: the server announces `writer.Write("Terraria" + 329);`
- `Terraria/MessageBuffer.cs:470`: the server accepts a client only when
  `reader.ReadString() == "Terraria" + 329`. Exact equality, no range.

Our side: `crates/terrustia-proto/src/id.rs` holds `CUR_RELEASE = 326`, `VERSION_STRING =
"Terraria326"` and `SUPPORTED_RELEASES = [325, 326]`.

### 2. Three new packet ids

`Terraria.ID/MessageID.cs` in 1.4.6.2 defines 166 ids up to 165; this server defines 162 up to 162.
The difference is exactly three, and nothing was renumbered, so every existing id keeps its meaning:

| Id | Name | Direction | Payload as the vanilla reader parses it |
|---|---|---|---|
| 163 | `ServerInfo` | server to client | `int32`, `string`, `string`, `uint16`, `bool`, `int32`, `byte` (max players), `byte`, `string`, `bool` (has remote IP), then if that bool: `string` (IP), `int32` (port) |
| 164 | `PlayerPlatformInfo` | client to server | `byte` (player), `byte` (platform enum), `string` (id), then `string` (platform name) only when the platform is Nintendo, `bool` (is host) |
| 165 | `CustomServerAck` | client to server | one 7-bit encoded int |

Handlers are in `Terraria/MessageBuffer.cs:4856` (165), `:4865` (163) and `:4891` (164). In server
mode, 163 is re-broadcast, 164 stores `PlatformUser` data on the player, and 165 is a client-side
relay. Note that 163 carries the server's remote address and port, which is new multiplayer surface
and pairs with the UPnP work below.

### 3. The world file version, and a new world flag

- `Terraria.IO/WorldFile.cs:1215` and `:1252` write `329` as the save version.
- Loading refuses a file above 329 (`:200`, `:720`, `:3070`, `:3515`).
- `SaveWorldFlags` writes `Main.skyblockWorld` among the world flags, and `Main.cs:349` declares it.
  That is a new secret seed, so the flags section of the header grew by one bool.

Our side: `crates/terrustia/src/world/wld.rs` (`MAX_VERSION = 326`), `world/wld_save.rs`
(`SAVE_VERSION = 326`), `terrustia-proto/src/tile_entity.rs` (`CURRENT_FILE_VERSION = 326`).

### 4. Still unmeasured: field-level changes inside the 162 shared packets

The id table shows nothing was renumbered, but it says nothing about a packet that grew a field.
The only honest way to answer that is to compare, packet by packet, the vanilla reader and writer
in the decompiled 329 tree against our codec, and record each verdict. That is work package 3
below, and it is deliberately not assumed either way.

## Work packages, in order

**WP1 - Speak 329 (smallest change that lets a 1.4.6.2 client connect).**
Bump `CUR_RELEASE`, `VERSION_STRING` and `SUPPORTED_RELEASES` to 329. Add ids 163, 164 and 165 to
`id.rs` with their layouts and citations. Decode 164 and ignore it safely (a wrong-length read on
that path is a disconnect). Send 163 at the point the vanilla server does, since the client reads
`maxNetPlayers` from it. Do not drop 325/326 support: the decoder already tolerates the older
release, and the only thing that must become strict is the handshake string.

**WP2 - World files at 329.**
Bump the three version constants, add the `skyblockWorld` flag to the header flags, and keep loading
326 files (the loader is version-gated already). Add a round-trip test that a 326 file still loads
and that a save writes 329.

**WP3 - Field-level parity for the 162 shared packets.**
Mechanical, evidence-producing pass: for each id, extract the vanilla read/write sequence from
`MessageBuffer.cs` and `NetMessage.cs`, extract ours from `crates/terrustia-proto/src/packets.rs`,
and diff the two sequences. Anything that differs becomes an entry with both citations. This is the
package that decides whether "compatible with 1.4.6.2" is a week or a month.

**WP4 - Reachable from outside the LAN.**
The server already binds `0.0.0.0:7777` by default and `upnp.rs` already maps a port, so this is
verification and packaging rather than new protocol: confirm UPnP actually opens on a real router,
surface the mapped address in the console and in packet 163, and document the manual port-forward
path for routers where UPnP is off.

**WP5 - The CMD interface.**
Today the console has 18 commands with tab completion, history and a sticky prompt, plus a
`--setup` first-run wizard. Decide with the operator whether "simple" means a numbered menu on top
of that, Spanish output, or both, and keep the command path working for scripts and services.

## What is verified today

- The tree compiles with Rust 1.97.1 and a headless server generates a world, listens and saves.
- The vanilla 329 side is read from the decompiled assembly, not from memory or from a changelog.
- Nothing above has been tested against a real 1.4.6.2 client yet: no client binary is available in
  this environment, so every claim about client behaviour is still an inference from the server
  assembly and must be confirmed by a real connection.
