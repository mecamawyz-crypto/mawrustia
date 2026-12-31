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

## The password, zone and misc-data family (2026-12-31)

Eight ids, and the first thing the list shows is that the name of the group is a guess: 36-40 and
51-53 are not "wiring and mechanisms" as a block, they are the password handshake, a player's
biome flags, an item reservation being let go, which NPC a player is talking to, and one packet
(51) that carries eight unrelated odd jobs.

| id | name | vanilla | ours | verdict |
|---|---|---|---|---|
| 36 | `SyncPlayerZone` | `NetMessage.cs:991`, `MessageBuffer.cs:2520` | `dispatch.rs:1542`, relay `:1546` | match, relayed |
| 37 | `RequestPassword` | no writer case, `MessageBuffer.cs:2545` | `dispatch.rs:345` | match, empty payload |
| 38 | `SendPassword` | `NetMessage.cs:1003`, `MessageBuffer.cs:2558` | `dispatch.rs:399` | match |
| 39 | `ReleaseItemOwnership` | `NetMessage.cs:1006`, `MessageBuffer.cs:2572` | `dispatch.rs:2921` | match |
| 40 | `SyncTalkNPC` | `NetMessage.cs:1010`, `MessageBuffer.cs:2596` | `dispatch.rs:1806` | match, relayed |
| 51 | `MiscDataSync` | `NetMessage.cs:1069`, `MessageBuffer.cs:2824` | `dispatch.rs:5453` | layout match; relay fixed, see below |
| 52 | `LockAndUnlock` | `NetMessage.cs:1073`, `MessageBuffer.cs:2891` | `dispatch.rs:4950` | match; no follow-up tile square |
| 53 | `AddNPCBuff` | `NetMessage.cs:1078` | `dispatch.rs:4136` | match |

- **53 writes the buff type as a `ushort`**, two bytes, where packet 50 (`AddPlayerBuff`) writes it
  as a single byte. Ours already had it right, which is worth recording precisely because the
  neighbouring packet teaches the wrong width: `AddNpcBuff::decode` reads `u16`.
- **37 has no writer case at all.** A server never sends a body with it, and vanilla's reader reads
  nothing (`MessageBuffer.cs:2545-2556` only sets `ServerHasPassword` and changes menu state). Ours
  sends `packets::empty`, which is what the shape says.
- **38 is one string and nothing else** — a 7-bit length and the bytes, compared against
  `Netplay.ServerPassword` (`MessageBuffer.cs:2558-2570`). Ours reads exactly one string and compares
  it in constant time (`admin::constant_time_eq`), and never logs the offered value.
- **39 is `short` item index then a `bool`**, the bool being `forceAssignToServer`
  (`MessageBuffer.cs:2572-2595`). We read both and then check that the releaser is the holder, which
  vanilla also does — by comparing `playerIndexTheItemIsReservedFor` with `whoAmI`, not with the
  sender's claim.
- **40's player byte is overwritten with `whoAmI` before the relay** (`MessageBuffer.cs:2601-2603`),
  so the client cannot say "player 5 is now talking to NPC 12". Ours relays through
  `relay_player_packet`, which rewrites the owner byte the same way.
- **51 was the one real divergence, and it was ours.** Vanilla's eight actions split three ways: four
  are server-side work (1 spawns Skeletron, 3 and 6 are the sundial and moondial, 5 is a bestiary
  kill), two are client-side work that is never relayed (4 is a mimic's smoke, and there is no 7, 8
  or 9), and exactly **two are relayed** — action 2, the sound of a swing, and action 10, a cake
  being freed. Ours relayed *everything* it did not recognise, verbatim, including the player byte
  the client claimed: a modified client could make every other player hear a swing at somebody
  else's feet, and could forward arbitrary bytes to every other client through an id we accept.
  Fixed: action 2 relays with the sender's slot, action 10 relays with the player byte forced to
  zero exactly as `MessageBuffer.cs:2872-2878` does, and nothing else is forwarded. The test is
  `only_the_two_relayed_misc_data_actions_reach_other_players` in `tests/gameplay.rs`.
- **52 is relayed verbatim**, which is right: its writer has no player byte at all
  (`NetMessage.cs:1073-1077`), so the relayed bytes are the received bytes. Vanilla additionally
  sends a 2x2 tile square after it (`MessageBuffer.cs:2903-2906`); we do not. The relayed 52 makes
  every other client run the same `UnlockDoor`/`Unlock` locally, so the square is a correction for
  clients that were already out of step — recorded as a divergence rather than claimed as a match.
- **36's `zone5[0]` edge spawns faelings** on vanilla (`MessageBuffer.cs:2532-2535`,
  `NPC.Spawner.SpawnFaelings`). We do not implement that spawner at all, so a player walking into
  the Hallow does not get the pixie escort. A spawner gap, not a layout one.

## The rotation and buffs family (2026-12-31)

Three ids, and the middle one is the only packet in this file so far where the *shape* was right and
the *bound* was wrong in a way that could hurt other players.

| id | name | vanilla | ours | verdict |
|---|---|---|---|---|
| 41 | `ItemRotationAndAnimation` | `NetMessage.cs:1014`, `MessageBuffer.cs:2611` | relayed, `dispatch.rs:149` | match, relayed |
| 50 | `PlayerBuffs` | `NetMessage.cs:1055`, `MessageBuffer.cs:2796` | `dispatch.rs:1508` | match; now rebuilt and bounded |
| 60 | `Unknown60` (ours: `NPC_HOME`) | `NetMessage.cs:1127`, `MessageBuffer.cs:3044` | `dispatch.rs:1413` | match |

- **41 is `byte`, `float`, `short`, `short`** — the rotation is a `Single`, not a scaled short, and it
  sits between two integer fields that are half its width. Relayed with the owner byte rewritten,
  which is also what vanilla does (`MessageBuffer.cs:2613-2617`); the receiving client then recomputes
  `channel` and `reuseDelay` from its own copy of the held item, so nothing else needs to be sent.
- **50 is a run of `ushort` ids ended by a zero**, not a count and not a fixed array, and a player has
  **44** slots (`Player.cs:1525`), not the 20 an NPC has (`NPC.cs:6254`). Vanilla's reader writes into
  `buffType[num209]` without looking at the array length (`MessageBuffer.cs:2796-2822`), so a client
  that sends sixty entries is not disagreeing about buffs: it is an out-of-range write inside every
  other client that reads the relay. Ours used to forward the list exactly as received. It is now
  parsed, cut at 44, and rebuilt with exactly one terminator; a list that arrives without its
  terminator is a truncated packet and is ignored rather than allowed to empty a player's buffs.
  Tests: `a_buff_list_longer_than_a_client_can_hold_is_truncated_before_it_is_relayed` and
  `a_buff_list_without_its_terminator_is_ignored_rather_than_obeyed`.
- **60 is `short` npc, `short` x, `short` y, `byte` kind** (1 is "kick out", anything else is "this
  room is yours"). Vanilla boots the sender outright when the npc index is past `Main.maxNPCs`
  (`MessageBuffer.cs:3049-3053`, `Net.CheatingInvalid`); ours rejects only what does not fit a `u8`,
  which is more lenient for indices 200-255 — the housing code then finds no such NPC and returns, so
  nothing happens. Recorded as leniency, not a mismatch.

## The summons and lunar family (2026-12-31)

Six ids, five of which match without a change. The sixth is not implemented at all, and reading it
turned up an inconsistency inside vanilla itself that is worth writing down before anybody copies the
wrong half of it.

| id | name | vanilla | ours | verdict |
|---|---|---|---|---|
| 61 | `SpawnBossUseLicenseStartEvent` | `NetMessage.cs:1133`, `MessageBuffer.cs:3089` | `dispatch.rs:2036` | match |
| 101 | `UpdateTowerShieldStrengths` | `NetMessage.cs:1454` | `systems.rs:6850` | match |
| 102 | `NebulaLevelupRequest` | `NetMessage.cs:1460`, `MessageBuffer.cs:4017` | `dispatch.rs:3070` | match |
| 103 | `MoonlordHorror` | `NetMessage.cs:1466` | `systems.rs:6875` | match |
| 104 | `ShopOverride` | `NetMessage.cs:1470`, `MessageBuffer.cs:4084` | not sent | gap: no shops yet |
| 105 | `GemLockToggle` | `NetMessage.cs:1478` | `dispatch.rs:3398` | match |

- **61 is `short` player, `short` what**, and the second field carries two different vocabularies:
  a non-negative NPC type (a summon item), or a negative event code. Vanilla's own reader lists them
  inline (`MessageBuffer.cs:3089-3130`): `-4` pumpkin moon, `-5` frost moon, `-6` solar eclipse,
  `-7` martian invasion, `-10` blood moon, `-11` and `-17` the two Combat Books. Ours handles all of
  those and, like vanilla, only lets the moons rise at night and the eclipse by day, and refuses a
  blood moon twice in one night.
- **101 is four `ushort`s** and the order is not alphabetical or by id: solar, vortex, nebula,
  stardust. Our `lunar::PILLARS` is that exact order, which is why `tower_shield_frame` can just walk
  the array. It is also sent unasked in the join loop (`MessageBuffer.cs:869`), not only on change.
- **102 is `byte`, `ushort`, `Vector2`** — the vector is two `float`s, and the level byte is
  overwritten with `whoAmI` before the relay (`MessageBuffer.cs:4022-4027`). Ours rewrites it too.
- **103 is two `int`s**: the maximum countdown, then the current one. The maximum is
  `NPC.MaxMoonLordCountdown` (`NPC.cs:6096`), 3600, which is what `lunar::MOON_LORD_COUNTDOWN` holds.
  Note the packet carries the maximum every time, so a client does not have to know it.
- **104 is the one gap.** Nothing in our server sends it, because shops are not implemented yet.
  Reading it also shows why it deserves care when they are: the writer writes the stack as a
  **`float`** (`NetMessage.cs:1473`, `writer.Write(((short)number3 < 0) ? 0f : number3)`) while the
  reader reads it as a **`short`** (`MessageBuffer.cs:4087`). The two cannot both be right, and the
  reader is what a real client runs, so a shop implementation should follow the reader and note the
  disagreement rather than copy the writer because it is the one that looks like the "send" side.
- **105 is `short` x, `short` y, `byte` bool** — `writer.Write(number3 == 1f)`, a comparison, so the
  bool is not "locked" but "the client's `number3` was exactly 1". Ours reads a `bool` and then does
  the work on the tile, which is what `WorldGen.ToggleGemLock` does with it.

## Not measured yet

Everything else, which is the larger half: NPC chatter and shops (56, 71), the remaining projectile
ids (29, 42), and the shop/travel/party ids.
The 1.4.6.2-only ids are not in that list because WP1 already recorded them, in
`docs/upgrade-1.4.6.2.md`.

## How to continue

Take ids in the order a client meets them and add a row per id, including the ones that match: a
table that only lists differences cannot tell a future reader whether an id was checked and agreed
or never opened. Where a verdict is "match, partially parsed", say which fields are not parsed and
why that is safe today.
