# WP3: field-level parity, one id at a time

The id table says nothing was renumbered between 326 and 329. It says nothing about a packet that
grew, lost or reordered a field, and that is the difference between "the client connects" and "the
client is desynchronised forty packets into the session". This file is the record of that question,
answered per id, with a citation into the decompiled 1.4.6.2 tree for each answer.

`docs/packet-ids.tsv` records *coverage* — does a row exist, does it have a handler. This file
records *shape* — does our encoder put the same bytes in the same order as Re-Logic's.

## Method

For a packet the server sends, read vanilla's writer (`Terraria/NetMessage.cs`, the big `switch` in
`WriteBuffer`) and compare it field by field with our encoder. For a packet the server receives, read
vanilla's reader (`Terraria/MessageBuffer.cs`, `GetData`) and compare with our decoder. A packet that
is relayed verbatim is checked for the fields we *parse*; the rest is passed through untouched, which
is noted rather than glossed over.

Verdicts: **match** (same fields, same widths, same order), **match, partially parsed** (we read a
prefix and forward the remainder), **differs** (a real incompatibility), **unmeasured**.

## The join path (2026-12-31)

Every client walks these before it can see a tile, so they were done first.

| id | name | vanilla | ours | verdict |
|---|---|---|---|---|
| 3 | `PlayerInfo` | `NetMessage.cs:196` — `byte`, `bool` | `packets.rs::player_info` | match |
| 4 | `SyncPlayer` | `NetMessage.cs:200` | `player_info.rs::PlayerAppearance` | match |
| 5 | `SyncEquipment` | `NetMessage.cs:252` | `inventory.rs::SyncEquipment` | match |
| 6 | `RequestWorldData` | `MessageBuffer.cs:753` — no body | dispatched to packet 7 | match |
| 7 | `WorldData` | `NetMessage.cs:276` | `packets.rs::WorldData` | match |
| 8 | `RequestTileData` | `MessageBuffer.cs:977` — `int32`, `int32`, `byte` | `packets.rs::SpawnTileData` | match |
| 10 | `TileSection` | `MessageBuffer.cs:1202` — compressed block | `world/sections` compressor | match |
| 12 | `PlayerSpawn` | `NetMessage.cs:489` | `packets.rs::PlayerSpawn` | match |
| 13 | `PlayerControls` | `NetMessage.cs:502` | `packets.rs::PlayerControls` | match, partially parsed |
| 14 | `PlayerActive` | `NetMessage.cs:571` — `byte`, `byte` | `packets.rs::player_active` | match |
| 16 | `PlayerLifeMana` | `NetMessage.cs:575` | `packets.rs::PlayerHealth` | match |

Three of these were worth the reading on their own:

- **4** writes the hidden-accessory mask as a `ushort` (`WriteAccessoryVisibility`, `NetMessage.cs:2044`),
  not as a `BitsByte`. Ten flags in two bytes is the sort of thing that is easy to get wrong by
  analogy with every other flag block in the protocol, and a one-byte error here shifts seven colours
  and the three flag bytes after them.
- **7** has eleven flag bytes (`bitsByte9`..`bitsByte19`, `NetMessage.cs:337-470`), then the sundial
  and moondial cooldowns, then the ore tiers — the same eleven our `WorldFlags` carries. Its only
  1.4.6.2 addition is the meaning of `bitsByte19` bit 0 (`Skyblock.lowTiles`), which a server that
  generates plain worlds correctly writes as zero.
- **13** carries up to three optional trailing blocks — mount type (bit 7 of the second flag byte),
  potion-of-return positions (bit 6 of the third), camera target (bit 5 of the fourth). We parse the
  flags, the selected item, the position and the optional velocity, and relay the payload verbatim
  through `rewrite_owner`, so the blocks we do not parse reach the other clients intact. That is
  correct today and would silently stop being correct the moment somebody re-encodes a 13 from the
  struct; the struct's doc comment says so.

## The tile, NPC and projectile families (2026-12-31)

The ids a client meets the moment it starts playing rather than loading.

| id | name | vanilla | ours | verdict |
|---|---|---|---|---|
| 17 | `TileManipulation` | `NetMessage.cs:580` — `byte`, `short`, `short`, `short`, `byte` | `packets.rs::TileManipulation` | match |
| 18 | `SetTime` | `NetMessage.cs:587` — `byte`, `int`, `short`, `short` | `packets.rs::TimeSet` | match |
| 19 | `ToggleDoorState` | `NetMessage.cs:593` | `objects.rs::DoorToggle` | match |
| 20 | `AreaTileChange` | `NetMessage.cs:599` | `square.rs::TileSquare` | match |
| 21 | `SyncItem` | `NetMessage.cs:702` | `items.rs::SyncItem` | match |
| 22 | `ItemOwner` | `NetMessage.cs:735` | `items.rs::ItemOwner` | match |
| 23 | `SyncNPC` | `NetMessage.cs:742` | `npc.rs::SyncNpc` | match |
| 27 | `SyncProjectile` | `NetMessage.cs:832` | `projectile.rs::SyncProjectile` | match |
| 28 | `DamageNPC` | `NetMessage.cs:902` | `npc.rs::DamageNpc` | match |

The ones where reading the writer paid for itself:

- **20** writes *three* flag bytes per tile (`bitsByte24`, `bitsByte25`, `bitsByte26`), not the two
  the surrounding ids lead you to expect, and the third one carries fullbright and invisibility for
  both layer kinds. Everything after it — colour, wall colour, tile type, frame only when
  `Main.tileFrameImportant[type]`, wall, liquid — is conditional, so one wrong flag byte shifts the
  rest of the square and desynchronises every tile in it.
- **18** writes `Main.sunModY` and `Main.moonModY`, which are `short` (`Main.cs:1285`) even though
  they hold what look like pixel offsets, and `MessageBuffer.cs:1613` reads them back as `ReadInt16`.
  Two bytes each; guessing `int` would have shifted the packet by four.
- **21**'s body is not in its `case` block at all: `NetMessage.cs:142` rewrites the id to `151` when
  the item is air, and the fields are written by the `case 21: case 90:` block at `:702`. Both ids
  carry the identical payload, which is why one encoder serves both here.
- **23** omits the life block entirely when the NPC is at full health (`bitsByte2[7]`), and when it
  is not, prefixes the value with its own width — `1`, `2` or `4` bytes chosen from `lifeMax`, not
  from the value. A `life` sent at the wrong width is read as a different number and the rest of the
  packet is garbage.
- **27** carries a packed `ProjectileKey` — 8 bits of spawner, 10 of index, 14 of generation in one
  `i32` (`Terraria.DataStructures/ProjectileKey.cs`) — rather than the separate slot and owner of
  earlier releases. This is the one shape change in the family that is genuinely new in 1.4.6.2, and
  our encoder already spoke it.

## The chest and sign family (2026-12-31)

| id | name | vanilla | ours | verdict |
|---|---|---|---|---|
| 31 | `RequestChestOpen` | `NetMessage.cs:918` | `objects.rs::RequestChestOpen` | match |
| 32 | `SyncChestItem` | `NetMessage.cs:922` | `objects.rs::SyncChestItem` | match |
| 33 | `SyncPlayerChest` | `NetMessage.cs:937` | `objects.rs::SyncPlayerChest` | match |
| 34 | `ChestUpdates` | `NetMessage.cs:971` | `dispatch.rs:4770` | match, fifth field ignored on purpose |
| 46 | `RequestSign` | `NetMessage.cs:1034` | `objects.rs::RequestSign` | match |
| 47 | `ReadSign` | `NetMessage.cs:1038` | `objects.rs::SignText` | match |
| 48 | `LiquidUpdate` | `NetMessage.cs:1046` | `dispatch.rs:5265` | match |
| 80 | `SyncPlayerChestIndex` | `NetMessage.cs:1238` | `objects.rs::SyncPlayerChestIndex` | match |
| 81 | `CombatTextInt` | `NetMessage.cs:1242` | `systems.rs:2397` | match |
| 82 | `NetModules` | `MessageBuffer.cs:3605`, no writer case | not handled | gap, cosmetic only |
| 84 | `PlayerStealth` | `NetMessage.cs:1262` | relayed, `dispatch.rs:153` | layout matches, not parsed |
| 85 | `QuickStackChests` | `NetMessage.cs:1270` | client sends it, server ignores it | gap |

- **32** writes `stack`, then `prefix`, then `type` — the opposite order from the equipment packet
  `5` and the player-inventory packet `9`, which both lead with the type. Copying either of those
  layouts here puts the type where the stack should be.
- **33**'s length byte has three meanings, not two: `0` means no name field follows at all, `255`
  means the chest has no name *or* a name too long to send, and `1..=20` means a string follows —
  which then carries its own 7-bit length, so the byte is redundant but mandatory. Our encoder
  writes `0` where vanilla writes `255` when the name is too long; `MessageBuffer.cs:2266-2276`
  treats both as "no name", so the client sees the same thing.
- **34**'s fifth `short` is the chest index on the way out, and the server throws it away on the way
  in (`MessageBuffer.cs:2335`, `num21 = 0`). Ignoring it inbound is therefore not leniency, it is
  what vanilla does.
- **82** has no writer case in `NetMessage.cs` at all, so a server never sends it; what it carries
  inbound is `NetParticlesModule` (`ParticleOrchestrator.cs:62`), i.e. particles. Dropping it costs
  cosmetics and nothing else.
- **85** changes shape by direction: server to client it writes the blocked-chest list, client to
  server it writes inventory slots and a trailing byte. Our client sends it and our server ignores
  it, so quick-stack currently does nothing. That is a gap in behaviour, not a layout mismatch.

## Not measured yet

Everything else, which is the larger half: wiring and mechanisms (36-40, 51-53), buffs and life
(41, 50, 60), NPC chatter and shops (56, 71, 104), events and bosses (61, 101-105), the remaining
projectile ids (29, 42), and the shop/travel/party ids.
The 1.4.6.2-only ids are not in that list because WP1 already recorded them, in
`docs/upgrade-1.4.6.2.md`.

## How to continue

Take ids in the order a client meets them and add a row per id, including the ones that match: a
table that only lists differences cannot tell a future reader whether an id was checked and agreed
or never opened. Where a verdict is "match, partially parsed", say which fields are not parsed and
why that is safe today.
