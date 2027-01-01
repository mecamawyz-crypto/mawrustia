//! The network layer: accept a client, greet it, hand it the world, and keep players in sync.
//!
//! Frames are Terraria's own: `[u16 length][u8 message id][payload]`, little-endian, where the
//! length counts the whole frame including its own two bytes (`MessageBuffer.GetData`).
//!
//! Every send goes through a per-player queue drained by a writer task, so a slow client stalls
//! only itself. State lives behind one mutex; it is small because nothing in the world is simulated
//! yet, and the lock is never held while a frame is on the wire.

use std::io::ErrorKind;
use std::sync::Arc;
use std::time::Duration;

use mawrustia_proto::PacketReader;
use mawrustia_proto::id;
use mawrustia_proto::net_text::NetworkText;
use mawrustia_proto::packets::{
    self, Hello, PlayerHealth, PlayerMana, ServerInfo, SpawnTileData, TimeSet, WorldFlag,
};
use mawrustia_proto::section::encode_section_packet;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, mpsc};
use tokio::time::{self, MissedTickBehavior};

use crate::world::World;

/// Smallest legal frame: the two-byte length prefix plus a message id.
const MIN_FRAME_LEN: usize = 3;

/// Frames queued for one client before its reader has to wait for the socket.
const OUTGOING: usize = 256;

/// What a client starts with before it tells the server anything (`Player.Hurt` defaults).
const START_LIFE: i16 = 100;
const START_MANA: i16 = 20;

/// One second of game time is 60 updates of `Main.time`, and the day is 54000 of them
/// (`Main.dayLength`), the night 32400 (`Main.nightLength`).
const TIME_PER_SECOND: i32 = 60;
const DAY_LENGTH: i32 = 54_000;
const NIGHT_LENGTH: i32 = 32_400;

/// One decoded packet. The length prefix is stripped here; nothing downstream needs it.
struct Frame {
    id: u8,
    payload: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),

    #[error("protocol: {0}")]
    Proto(#[from] mawrustia_proto::ProtoError),

    #[error("frame declares {len} bytes, below the {MIN_FRAME_LEN}-byte minimum")]
    FrameTooShort { len: usize },
}

type Result<T> = std::result::Result<T, NetError>;

/// One occupied slot. `out` is the only way to reach its socket.
struct Player {
    name: String,
    /// Set when the client sends packet 12, which is the point vanilla calls `State 10`.
    playing: bool,
    /// Whether the far end is the loopback address, which is all `DoesPlayerSlotCountAsAHost` asks.
    local: bool,
    /// The last packet 4 verbatim, so it can be relayed with the owner byte patched.
    appearance: Option<Vec<u8>>,
    life: i16,
    life_max: i16,
    mana: i16,
    mana_max: i16,
    out: mpsc::Sender<Vec<u8>>,
}

struct State {
    slots: Vec<Option<Player>>,
    time: i32,
    day_time: bool,
}

impl State {
    fn join(&mut self, out: mpsc::Sender<Vec<u8>>, local: bool) -> Option<u8> {
        let slot = self.slots.iter().position(Option::is_none)?;
        self.slots[slot] = Some(Player {
            name: format!("player{slot}"),
            playing: false,
            local,
            appearance: None,
            life: START_LIFE,
            life_max: START_LIFE,
            mana: START_MANA,
            mana_max: START_MANA,
            out,
        });
        u8::try_from(slot).ok()
    }

    fn playing_out(&self, except: Option<u8>) -> Vec<mpsc::Sender<Vec<u8>>> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(index, place)| {
                place.as_ref().is_some_and(|player| player.playing)
                    && except != u8::try_from(*index).ok()
            })
            .filter_map(|(_, place)| place.as_ref().map(|player| player.out.clone()))
            .collect()
    }

    fn advance_time(&mut self) {
        self.time += TIME_PER_SECOND;
        let length = if self.day_time {
            DAY_LENGTH
        } else {
            NIGHT_LENGTH
        };
        if self.time >= length {
            self.time -= length;
            self.day_time = !self.day_time;
        }
    }
}

/// The packets that tell everyone who a player is: that the slot is active, what it looks like,
/// and how much health and mana it has. Vanilla's `NetMessage.SendData` order in `introduce`.
fn presence(state: &State, slot: u8) -> Result<Vec<Vec<u8>>> {
    let Some(player) = state.slots[usize::from(slot)].as_ref() else {
        return Ok(Vec::new());
    };
    let mut frames = vec![packets::player_active(slot, true)?];
    if let Some(appearance) = &player.appearance {
        frames.push(packets::rewrite_owner(id::SYNC_PLAYER, appearance, slot)?);
    }
    frames.push(
        PlayerHealth {
            player: slot,
            life: player.life,
            life_max: player.life_max,
        }
        .encode()?,
    );
    frames.push(
        PlayerMana {
            player: slot,
            mana: player.mana,
            mana_max: player.mana_max,
        }
        .encode()?,
    );
    Ok(frames)
}

/// A world being served, plus the facts about this server that a client is told on arrival.
pub struct Server {
    world: Arc<World>,
    port: u16,
    max_players: u8,
    time_sync: Duration,
    state: Mutex<State>,
}

impl Server {
    pub fn new(world: Arc<World>, port: u16, max_players: u8) -> Self {
        let (time, day_time) = (world.time, world.day_time);
        Self {
            world,
            port,
            max_players,
            time_sync: Duration::from_secs(1),
            state: Mutex::new(State {
                slots: (0..max_players).map(|_| None).collect(),
                time,
                day_time,
            }),
        }
    }

    /// How often the world clock goes out. One second in production; the tests shorten it so they
    /// do not have to wait a second for the first packet.
    #[cfg(test)]
    pub fn with_time_sync(mut self, period: Duration) -> Self {
        self.time_sync = period;
        self
    }

    /// Accept connections forever, one task each.
    pub async fn serve(self, listener: TcpListener) -> Result<()> {
        let server = Arc::new(self);
        let clock = Arc::clone(&server);
        tokio::spawn(async move { clock.tick().await });

        loop {
            let (socket, peer) = listener.accept().await?;
            let server = Arc::clone(&server);
            tokio::spawn(async move {
                if let Err(error) = server.handle(socket).await {
                    tracing::debug!(%peer, error = %error, "connection closed");
                }
            });
        }
    }

    /// Run the world clock: advance it and tell everyone who is playing.
    async fn tick(self: Arc<Self>) {
        let mut interval = time::interval(self.time_sync);
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
        interval.tick().await; // the first tick fires immediately

        loop {
            interval.tick().await;
            let (frame, out) = {
                let mut state = self.state.lock().await;
                state.advance_time();
                // The sun and moon offsets are vanilla's own smoothing of the clock; zero keeps the
                // clock honest and the sky unshifted, which is what a client does before it is told
                // otherwise.
                let frame = TimeSet {
                    day_time: state.day_time,
                    time: state.time,
                    sun_mod_y: 0,
                    moon_mod_y: 0,
                }
                .encode();
                (frame, state.playing_out(None))
            };
            let Ok(frame) = frame else { continue };
            for out in out {
                out.send(frame.clone()).await.ok();
            }
        }
    }

    /// Greet one client, answer it, and clean up after it.
    async fn handle(self: Arc<Self>, socket: TcpStream) -> Result<()> {
        socket.set_nodelay(true)?;
        let local = socket
            .peer_addr()
            .is_ok_and(|address| address.ip().is_loopback());

        let (mut reader, writer) = socket.into_split();
        let (out, outgoing) = mpsc::channel(OUTGOING);
        let writer_task = tokio::spawn(write_loop(writer, outgoing));

        let slot = {
            let mut state = self.state.lock().await;
            state.join(out.clone(), local)
        };
        let Some(slot) = slot else {
            let reason = NetworkText::literal(format!(
                "This server is full ({} players).",
                self.max_players
            ));
            out.send(packets::kick(&reason)?).await.ok();
            drop(out);
            let _ = writer_task.await;
            return Ok(());
        };

        let mut result = self.greet(slot, &out).await;
        if result.is_ok() {
            result = self.run(slot, &mut reader, &out).await;
        }
        self.leave(slot).await;
        drop(out);
        let _ = writer_task.await;
        result
    }

    async fn greet(&self, slot: u8, out: &mpsc::Sender<Vec<u8>>) -> Result<()> {
        // Vanilla sends 163 the moment a connection is accepted (`Netplay.cs:256`), the version
        // string straight after, and the slot the client owns once it has said hello.
        out.send(self.server_info().encode()?).await.ok();
        let hello = Hello {
            version: id::VERSION_STRING.to_string(),
        };
        out.send(hello.encode()?).await.ok();
        out.send(packets::player_info(slot, false)?).await.ok();
        tracing::info!(slot, "greeted");
        Ok(())
    }

    async fn run(
        &self,
        slot: u8,
        reader: &mut OwnedReadHalf,
        out: &mpsc::Sender<Vec<u8>>,
    ) -> Result<()> {
        while let Some(frame) = read_frame(reader).await? {
            if !self.dispatch(slot, frame, out).await? {
                break;
            }
        }
        Ok(())
    }

    /// Handle one client packet. `false` means the connection is finished.
    async fn dispatch(&self, slot: u8, frame: Frame, out: &mpsc::Sender<Vec<u8>>) -> Result<bool> {
        match frame.id {
            id::HELLO => {
                let hello = Hello::decode(&frame.payload)?;
                if !hello.is_supported() {
                    tracing::info!(slot, version = %hello.version, "refusing an unsupported client");
                    let reason = NetworkText::literal(format!(
                        "This server speaks {}; your client announced {}. \
                         Whichever is older needs updating.",
                        id::VERSION_STRING,
                        hello.version
                    ));
                    out.send(packets::kick(&reason)?).await.ok();
                    return Ok(false);
                }
                tracing::info!(slot, version = %hello.version, "handshake accepted");
            }
            id::REQUEST_WORLD_DATA => {
                out.send(self.world.world_data().encode()?).await.ok();
            }
            id::SPAWN_TILE_DATA => {
                let request = SpawnTileData::decode(&frame.payload)?;
                tracing::info!(slot, x = request.x, y = request.y, "sending the world");
                self.send_world(slot, out).await?;
            }
            id::SYNC_PLAYER | id::PLAYER_LIFE_MANA | id::PLAYER_MANA => {
                self.remember(slot, &frame).await?;
                // A live change goes out now; a first-time one reaches everyone else at spawn, so
                // a client still mid-handshake is not handed game packets it will read as
                // handshake data.
                if self.is_playing(slot).await {
                    self.relay(slot, &frame).await?;
                }
            }
            id::PLAYER_SPAWN => {
                self.spawned(slot).await?;
                self.relay(slot, &frame).await?;
            }
            id::PLAYER_HURT_V2 | id::PLAYER_DEATH_V2 => {
                // Damage and death are not simulated; relaying keeps every client's view of
                // another player's health and death messages consistent with the client that
                // took the hit. Both name the player in their first byte, which is the owner.
                self.remember(slot, &frame).await?;
                self.relay(slot, &frame).await?;
            }
            id::PLAYER_CONTROLS | id::PLAYER_ACTIVE => self.relay(slot, &frame).await?,
            other => tracing::debug!(slot, packet = other, "ignored"),
        }
        Ok(true)
    }

    /// The join stream: the world header, the section count, every section, and the marker that
    /// ends the tile stream.
    ///
    /// Vanilla re-sends the world data here rather than relying on packet 6, and the client's
    /// loading sequence expects it (`MessageBuffer.cs` case 8), so this mirrors that.
    async fn send_world(&self, slot: u8, out: &mpsc::Sender<Vec<u8>>) -> Result<()> {
        let world = &self.world;
        out.send(world.world_data().encode()?).await.ok();

        let (sections_x, sections_y) = (world.sections_x(), world.sections_y());
        let sections = sections_x * sections_y;
        // The translation key rather than the English text, which is what vanilla sends here
        // (`Lang.inter[44]`): a literal would put an English loading screen on every client.
        let status = packets::status_text(
            sections,
            &NetworkText::key("LegacyInterface.44", Vec::new()),
            0,
        )?;
        out.send(status).await.ok();

        for section_y in 0..sections_y {
            for section_x in 0..sections_x {
                let bounds = world.section_bounds(section_x, section_y);
                let extras = world.extras_for(bounds);
                let frame = encode_section_packet(bounds, &extras, |x, y| world.tile(x, y))?;
                out.send(frame).await.ok();
            }
        }

        // The tile stream is over. Vanilla's own join tail also sends the live items and NPCs here
        // before this marker; this server has neither yet, so the marker is all that goes out.
        out.send(packets::empty(id::INITIAL_SPAWN)?).await.ok();
        tracing::info!(slot, sections, "world sent");
        Ok(())
    }

    /// Store what a client says about itself, so it can be replayed to whoever joins later.
    async fn remember(&self, slot: u8, frame: &Frame) -> Result<()> {
        let mut state = self.state.lock().await;
        let Some(player) = state.slots[usize::from(slot)].as_mut() else {
            return Ok(());
        };
        match frame.id {
            id::SYNC_PLAYER => {
                if let Ok(name) = name_from_sync_player(&frame.payload) {
                    let name = name.trim();
                    if !name.is_empty() {
                        player.name = name.to_string();
                    }
                }
                player.appearance = Some(frame.payload.clone());
            }
            id::PLAYER_LIFE_MANA => {
                let health = PlayerHealth::decode(&frame.payload)?;
                player.life = health.life;
                player.life_max = health.life_max;
            }
            id::PLAYER_MANA => {
                let mana = PlayerMana::decode(&frame.payload)?;
                player.mana = mana.mana;
                player.mana_max = mana.mana_max;
            }
            // A death leaves the slot dead until the client says it is back with a packet 12.
            id::PLAYER_DEATH_V2 => player.life = 0,
            _ => {}
        }
        Ok(())
    }

    async fn is_playing(&self, slot: u8) -> bool {
        self.state.lock().await.slots[usize::from(slot)]
            .as_ref()
            .is_some_and(|player| player.playing)
    }

    /// Packet 12 is the client saying it is in the world. Everyone already playing learns about it,
    /// and it learns about them: vanilla's `introduce`.
    async fn spawned(&self, slot: u8) -> Result<()> {
        let (to_newcomer, to_others, others_out, me, local) = {
            let mut state = self.state.lock().await;
            let Some(player) = state.slots[usize::from(slot)].as_mut() else {
                return Ok(());
            };
            player.playing = true;
            // A respawn puts the slot back on its feet. Without this the server keeps thinking a
            // player who died is dead, and everything that asks whether anyone is alive ignores
            // them for the rest of the session.
            if player.life <= 0 {
                player.life = player.life_max.max(1);
            }
            let (me, local) = (player.out.clone(), player.local);

            let others: Vec<u8> = state
                .slots
                .iter()
                .enumerate()
                .filter(|(index, place)| {
                    *index != usize::from(slot) && place.as_ref().is_some_and(|p| p.playing)
                })
                .filter_map(|(index, _)| u8::try_from(index).ok())
                .collect();

            let mut to_newcomer = Vec::new();
            for other in &others {
                to_newcomer.extend(presence(&state, *other)?);
            }
            let to_others = presence(&state, slot)?;
            let others_out: Vec<mpsc::Sender<Vec<u8>>> = others
                .iter()
                .filter_map(|other| {
                    state.slots[usize::from(*other)]
                        .as_ref()
                        .map(|player| player.out.clone())
                })
                .collect();
            (to_newcomer, to_others, others_out, me, local)
        };

        for frame in to_newcomer {
            me.send(frame).await.ok();
        }
        for frame in to_others {
            for out in &others_out {
                out.send(frame.clone()).await.ok();
            }
        }
        // Only sent when true, which is what the game does: `DoesPlayerSlotCountAsAHost` asks the
        // socket whether the far end is the loopback address and nothing else.
        if local {
            me.send(packets::counts_as_host(slot, true)?).await.ok();
        }
        tracing::info!(slot, "playing");
        Ok(())
    }

    /// Send one of a client's packets to everyone else, with the owner byte patched to its slot.
    async fn relay(&self, slot: u8, frame: &Frame) -> Result<()> {
        let frame = packets::rewrite_owner(frame.id, &frame.payload, slot)?;
        let out = self.state.lock().await.playing_out(Some(slot));
        for out in out {
            out.send(frame.clone()).await.ok();
        }
        Ok(())
    }

    /// Free the slot and tell everyone the player is gone.
    async fn leave(&self, slot: u8) {
        let (player, out) = {
            let mut state = self.state.lock().await;
            let Some(player) = state.slots[usize::from(slot)].take() else {
                return;
            };
            let out = state.playing_out(Some(slot));
            (player, out)
        };
        if player.playing
            && let Ok(frame) = packets::player_active(slot, false)
        {
            for out in out {
                out.send(frame.clone()).await.ok();
            }
        }
        tracing::info!(slot, name = %player.name, "left");
    }

    fn server_info(&self) -> ServerInfo {
        ServerInfo {
            listen_port: i32::from(self.port),
            world_name: self.world.name.clone(),
            host_name: host_name(),
            max_tiles_x: self.world.width() as u16,
            has_crimson: self.world.flags.has_flag(WorldFlag::Crimson),
            game_mode: i32::from(self.world.game_mode),
            max_net_players: self.max_players,
            current_players: self.state.try_lock().map_or(0, |state| {
                state.slots.iter().flatten().filter(|p| p.playing).count() as u8
            }),
            server_text: String::new(),
            port_mapped: false,
            external_address: String::new(),
            external_port: 0,
        }
    }
}

/// The name sits after slot, skin variant, voice variant, voice pitch and hair (`NetMessage.cs`
/// case 4), so it cannot be read without walking those first.
fn name_from_sync_player(payload: &[u8]) -> mawrustia_proto::Result<String> {
    let mut r = PacketReader::new(payload);
    r.bytes(1 + 1 + 1)?;
    r.f32()?;
    r.u8()?;
    r.string()
}

async fn write_loop(mut writer: OwnedWriteHalf, mut outgoing: mpsc::Receiver<Vec<u8>>) {
    while let Some(frame) = outgoing.recv().await {
        if writer.write_all(&frame).await.is_err() {
            break;
        }
    }
    let _ = writer.shutdown().await;
}

/// Read one frame. `None` is the client closing cleanly between frames.
async fn read_frame<R: AsyncReadExt + Unpin>(reader: &mut R) -> Result<Option<Frame>> {
    let mut prefix = [0u8; 2];
    match reader.read_exact(&mut prefix).await {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error.into()),
    }

    let len = usize::from(u16::from_le_bytes(prefix));
    if len < MIN_FRAME_LEN {
        return Err(NetError::FrameTooShort { len });
    }
    let mut body = vec![0u8; len - 2];
    reader.read_exact(&mut body).await?;
    Ok(Some(Frame {
        id: body[0],
        payload: body[1..].to_vec(),
    }))
}

/// `Dns.GetHostName()`, which is what vanilla writes here, without pulling in a DNS crate.
fn host_name() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|name| !name.is_empty() && name != "localhost")
        .unwrap_or_else(|| "mawrustia".to_string())
}

#[cfg(test)]
mod tests {
    use mawrustia_proto::packets::WorldData;
    use mawrustia_proto::section::{decode_section_stream, inflate_section_payload};
    use mawrustia_proto::{PacketWriter, Writer};

    use super::*;

    async fn serving(world: Arc<World>, time_sync: Duration) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = Server::new(world, port, 8).with_time_sync(time_sync);
        tokio::spawn(async move {
            let _ = server.serve(listener).await;
        });
        port
    }

    fn spawn_request() -> Vec<u8> {
        let mut w = PacketWriter::new(id::SPAWN_TILE_DATA);
        w.i32(0).i32(0).u8(0);
        w.finish().unwrap()
    }

    fn appearance(name: &str) -> Vec<u8> {
        let mut w = PacketWriter::new(id::SYNC_PLAYER);
        w.u8(0).u8(0).u8(0).f32(1.0).u8(0).string(name);
        w.finish().unwrap()
    }

    fn spawn_frame() -> Vec<u8> {
        // Only the owner byte matters to the server: packet 12 is relayed, not simulated.
        let mut w = PacketWriter::new(id::PLAYER_SPAWN);
        w.u8(0).i16(2100).i16(312).u8(0);
        w.finish().unwrap()
    }

    /// Connect, say hello, take the world header, and report the slot the server handed out.
    async fn connect(port: u16) -> (TcpStream, u8) {
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

        let info = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(info.id, id::SERVER_INFO);
        let greeting = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(greeting.id, id::HELLO);
        assert!(Hello::decode(&greeting.payload).unwrap().is_supported());
        let slot = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(slot.id, id::PLAYER_INFO);

        let hello = Hello {
            version: id::VERSION_STRING.to_string(),
        };
        client.write_all(&hello.encode().unwrap()).await.unwrap();
        client
            .write_all(&packets::empty(id::REQUEST_WORLD_DATA).unwrap())
            .await
            .unwrap();
        let header = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(header.id, id::WORLD_DATA);

        (client, slot.payload[0])
    }

    /// Ask for the tiles around the spawn and take the whole stream, checking every section decodes.
    async fn take_world(client: &mut TcpStream, sections: usize) {
        client.write_all(&spawn_request()).await.unwrap();

        let again = read_frame(client).await.unwrap().unwrap();
        assert_eq!(again.id, id::WORLD_DATA, "vanilla re-sends the header here");
        let status = read_frame(client).await.unwrap().unwrap();
        assert_eq!(status.id, id::STATUS_TEXT_SIZE);

        for _ in 0..sections {
            let frame = read_frame(client).await.unwrap().unwrap();
            assert_eq!(frame.id, id::TILE_SECTION);
            let stream = inflate_section_payload(&frame.payload).unwrap();
            let (bounds, tiles, _) = decode_section_stream(&stream).unwrap();
            assert_eq!(tiles.len(), bounds.width as usize * bounds.height as usize);
        }

        let done = read_frame(client).await.unwrap().unwrap();
        assert_eq!(done.id, id::INITIAL_SPAWN);
        assert!(done.payload.is_empty());
    }

    /// Join all the way to playing. Also hands back the packets the server sent between the spawn
    /// and the host marker, which is where it introduces whoever is already in the world.
    async fn play(port: u16, name: &str) -> (TcpStream, u8, Vec<Frame>) {
        let (mut client, slot) = connect(port).await;
        take_world(&mut client, 6).await;

        let mut look = appearance(name);
        look[3] = slot;
        client.write_all(&look).await.unwrap();
        let mut spawn = spawn_frame();
        spawn[3] = slot;
        client.write_all(&spawn).await.unwrap();

        let (host, seen) = collect_until(&mut client, id::SET_COUNTS_AS_HOST_FOR_GAMEPLAY).await;
        assert_eq!(host.payload, [slot, 1]);
        (client, slot, seen)
    }

    async fn next_frame(client: &mut TcpStream) -> Frame {
        tokio::time::timeout(Duration::from_secs(2), read_frame(client))
            .await
            .expect("no packet within two seconds")
            .unwrap()
            .expect("the server closed the connection")
    }

    /// Read until the packet asked for arrives, keeping everything that came before it.
    async fn collect_until(client: &mut TcpStream, wanted: u8) -> (Frame, Vec<Frame>) {
        let mut seen = Vec::new();
        loop {
            let frame = next_frame(client).await;
            if frame.id == wanted {
                return (frame, seen);
            }
            seen.push(frame);
        }
    }

    async fn next_of(client: &mut TcpStream, wanted: u8) -> Frame {
        loop {
            let frame = next_frame(client).await;
            if frame.id == wanted {
                return frame;
            }
        }
    }

    #[tokio::test]
    async fn a_client_is_greeted_handed_a_slot_and_given_the_whole_world() {
        let world = Arc::new(World::empty(420, 300, "Probe"));
        let port = serving(Arc::clone(&world), Duration::from_secs(60)).await;

        let (mut client, slot) = connect(port).await;
        assert_eq!(slot, 0);

        // 420x300 is 3 sections across and 2 down.
        take_world(&mut client, 6).await;

        let mut appearance = appearance("Ana");
        appearance[3] = slot;
        client.write_all(&appearance).await.unwrap();
        let mut spawn = spawn_frame();
        spawn[3] = slot;
        client.write_all(&spawn).await.unwrap();

        // A player joining from the loopback counts as the host, which is the only packet left.
        let host = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(host.id, id::SET_COUNTS_AS_HOST_FOR_GAMEPLAY);
        assert_eq!(host.payload, [slot, 1]);
    }

    #[tokio::test]
    async fn the_world_header_describes_the_world_that_was_loaded() {
        let world = Arc::new(World::empty(420, 300, "Probe"));
        let port = serving(world, Duration::from_secs(60)).await;
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

        let info = read_frame(&mut client).await.unwrap().unwrap();
        let info = ServerInfo::decode(&info.payload).unwrap();
        assert_eq!(info.world_name, "Probe");
        assert_eq!(info.listen_port, i32::from(port));
        assert_eq!(info.max_tiles_x, 420);

        read_frame(&mut client).await.unwrap().unwrap(); // 1
        read_frame(&mut client).await.unwrap().unwrap(); // 3
        let hello = Hello {
            version: id::VERSION_STRING.to_string(),
        };
        client.write_all(&hello.encode().unwrap()).await.unwrap();
        client
            .write_all(&packets::empty(id::REQUEST_WORLD_DATA).unwrap())
            .await
            .unwrap();

        let header = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(header.id, id::WORLD_DATA);
        let decoded = WorldData::decode(&header.payload).unwrap();
        assert_eq!(decoded.world_name, "Probe");
        assert_eq!((decoded.max_tiles_x, decoded.max_tiles_y), (420, 300));
        // `World::empty` puts the spawn at the middle of the width and a fifth of the way down.
        assert_eq!((decoded.spawn_tile_x, decoded.spawn_tile_y), (210, 60));
    }

    #[tokio::test]
    async fn a_second_player_sees_the_first_and_the_first_sees_the_second() {
        let world = Arc::new(World::empty(420, 300, "Two"));
        let port = serving(world, Duration::from_secs(60)).await;

        let (mut first, first_slot, nothing) = play(port, "Ana").await;
        assert_eq!(first_slot, 0);
        assert!(
            nothing.is_empty(),
            "the first player has no one to be told about"
        );
        let (_second, second_slot, seen) = play(port, "Beto").await;
        assert_eq!(second_slot, 1);

        // The newcomer is told about the first player: active, what it looks like, its pools.
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[0].id, id::PLAYER_ACTIVE);
        assert_eq!(seen[0].payload, [first_slot, 1]);
        assert_eq!(seen[1].id, id::SYNC_PLAYER);
        assert_eq!(seen[1].payload[0], first_slot);
        assert_eq!(name_from_sync_player(&seen[1].payload).unwrap(), "Ana");
        assert_eq!(seen[2].id, id::PLAYER_LIFE_MANA);
        assert_eq!(
            PlayerHealth::decode(&seen[2].payload).unwrap().life,
            START_LIFE
        );
        assert_eq!(seen[3].id, id::PLAYER_MANA);

        // And the first is told about the newcomer.
        let active = next_frame(&mut first).await;
        assert_eq!(active.id, id::PLAYER_ACTIVE);
        assert_eq!(active.payload, [second_slot, 1]);
        let look = next_frame(&mut first).await;
        assert_eq!(look.id, id::SYNC_PLAYER);
        assert_eq!(name_from_sync_player(&look.payload).unwrap(), "Beto");
    }

    #[tokio::test]
    async fn a_movement_packet_reaches_the_other_client_with_the_right_owner() {
        let world = Arc::new(World::empty(420, 300, "Move"));
        let port = serving(world, Duration::from_secs(60)).await;

        let (mut first, _, _) = play(port, "Ana").await;
        let (mut second, second_slot, _) = play(port, "Beto").await;
        drain(&mut second).await;
        drain(&mut first).await;

        let mut controls = PacketWriter::new(id::PLAYER_CONTROLS);
        controls
            .u8(second_slot)
            .f32(2100.0)
            .f32(312.0)
            .f32(0.0)
            .f32(0.0);
        let controls = controls.finish().unwrap();
        second.write_all(&controls).await.unwrap();

        let relayed = next_of(&mut first, id::PLAYER_CONTROLS).await;
        assert_eq!(relayed.payload[0], second_slot);
    }

    #[tokio::test]
    async fn a_hit_and_a_death_reach_the_other_client() {
        let world = Arc::new(World::empty(420, 300, "Hurt"));
        let port = serving(world, Duration::from_secs(60)).await;

        let (mut first, first_slot, _) = play(port, "Ana").await;
        let (mut second, _, _) = play(port, "Beto").await;
        drain(&mut first).await;
        drain(&mut second).await;

        // 117: player, side, damage, hit direction, pvp, death text.
        let mut hurt = PacketWriter::new(id::PLAYER_HURT_V2);
        hurt.u8(first_slot).u8(0).i16(30).u8(1).bool(false);
        hurt.string("Ana").string("");
        first.write_all(&hurt.finish().unwrap()).await.unwrap();

        let relayed = next_of(&mut second, id::PLAYER_HURT_V2).await;
        assert_eq!(
            relayed.payload[0], first_slot,
            "the victim is the owner here"
        );

        // 118: player, death text, damage, hit direction, pvp.
        let mut death = PacketWriter::new(id::PLAYER_DEATH_V2);
        death.u8(first_slot);
        death.string("Ana");
        death.string("");
        death.i16(30).u8(1).bool(false);
        first.write_all(&death.finish().unwrap()).await.unwrap();

        let relayed = next_of(&mut second, id::PLAYER_DEATH_V2).await;
        assert_eq!(
            relayed.payload[0], first_slot,
            "a death names the player who died"
        );
    }

    #[tokio::test]
    async fn a_player_that_died_comes_back_with_full_life() {
        let world = Arc::new(World::empty(420, 300, "Revive"));
        let port = serving(world, Duration::from_secs(60)).await;

        let (mut first, first_slot, _) = play(port, "Ana").await;
        let (mut second, _, _) = play(port, "Beto").await;
        drain(&mut first).await;
        drain(&mut second).await;

        let mut death = PacketWriter::new(id::PLAYER_DEATH_V2);
        death.u8(first_slot);
        death.string("Ana");
        death.string("");
        death.i16(100).u8(1).bool(false);
        first.write_all(&death.finish().unwrap()).await.unwrap();
        next_of(&mut second, id::PLAYER_DEATH_V2).await;

        // The client says it is back in the world with another packet 12.
        let mut spawn = spawn_frame();
        spawn[3] = first_slot;
        first.write_all(&spawn).await.unwrap();

        let health = next_of(&mut second, id::PLAYER_LIFE_MANA).await;
        let health = PlayerHealth::decode(&health.payload).unwrap();
        assert_eq!(health.player, first_slot);
        assert_eq!(
            health.life, START_LIFE,
            "a respawn puts the slot back on its feet"
        );
    }

    #[tokio::test]
    async fn the_clock_reaches_everyone_who_is_playing() {
        let world = Arc::new(World::empty(420, 300, "Clock"));
        let port = serving(world, Duration::from_millis(20)).await;

        let (mut first, _, _) = play(port, "Ana").await;
        let clock = next_of(&mut first, id::SET_TIME).await;
        assert!(decode_time(&clock.payload).time > 0);
    }

    #[tokio::test]
    async fn a_player_that_leaves_is_announced_as_gone() {
        let world = Arc::new(World::empty(420, 300, "Bye"));
        let port = serving(world, Duration::from_secs(60)).await;

        let (mut first, _, _) = play(port, "Ana").await;
        let (second, second_slot, _) = play(port, "Beto").await;
        drain(&mut first).await;

        drop(second);
        let gone = next_of(&mut first, id::PLAYER_ACTIVE).await;
        assert_eq!(gone.payload, [second_slot, 0]);
    }

    #[tokio::test]
    async fn an_older_client_is_refused_and_told_which_side_is_behind() {
        let world = Arc::new(World::empty(200, 150, "Refuse"));
        let port = serving(world, Duration::from_secs(60)).await;
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

        read_frame(&mut client).await.unwrap().unwrap(); // 163
        read_frame(&mut client).await.unwrap().unwrap(); // 1
        read_frame(&mut client).await.unwrap().unwrap(); // 3

        let old = Hello {
            version: "Terraria326".to_string(),
        };
        client.write_all(&old.encode().unwrap()).await.unwrap();

        let kick = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(kick.id, id::KICK);
        let mut payload = PacketReader::new(&kick.payload);
        let reason = NetworkText::read(&mut payload).unwrap();
        assert!(reason.text.contains("Terraria326"), "{reason:?}");
        assert!(reason.text.contains("Terraria329"), "{reason:?}");

        // The server closes after kicking rather than leaving the socket open.
        assert!(read_frame(&mut client).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_frame_below_the_minimum_length_ends_the_connection() {
        let world = Arc::new(World::empty(200, 150, "Short"));
        let port = serving(world, Duration::from_secs(60)).await;
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        for _ in 0..3 {
            read_frame(&mut client).await.unwrap().unwrap();
        }

        client.write_all(&[1, 0]).await.unwrap();
        assert!(read_frame(&mut client).await.unwrap().is_none());
    }

    /// Read and discard whatever is already queued, so a later assertion sees only new packets.
    async fn drain(client: &mut TcpStream) {
        while let Ok(Ok(Some(_))) =
            tokio::time::timeout(Duration::from_millis(50), read_frame(client)).await
        {}
    }

    fn decode_time(payload: &[u8]) -> TimeSet {
        let mut r = PacketReader::new(payload);
        TimeSet {
            day_time: r.bool().unwrap(),
            time: r.i32().unwrap(),
            sun_mod_y: r.i16().unwrap(),
            moon_mod_y: r.i16().unwrap(),
        }
    }

    #[test]
    fn the_world_clock_wraps_at_the_end_of_the_day() {
        let mut state = State {
            slots: vec![None],
            time: DAY_LENGTH - 30,
            day_time: true,
        };
        state.advance_time();
        assert!(!state.day_time, "the day ends and the night starts");
        assert_eq!(state.time, 30);
    }

    #[test]
    fn a_slot_that_is_taken_is_not_handed_out_twice() {
        let mut state = State {
            slots: vec![None, None],
            time: 0,
            day_time: true,
        };
        let (first, _first_rx) = mpsc::channel(1);
        let (second, _second_rx) = mpsc::channel(1);
        let (third, _third_rx) = mpsc::channel(1);
        assert_eq!(state.join(first, false), Some(0));
        assert_eq!(state.join(second, false), Some(1));
        assert_eq!(state.join(third, false), None, "the server is full");
    }

    #[test]
    fn the_name_is_read_past_the_appearance_fields() {
        let mut w = Writer::new();
        w.u8(0).u8(0).u8(0).f32(1.0).u8(0).string("Beto");
        assert_eq!(name_from_sync_player(w.as_slice()).unwrap(), "Beto");
    }
}
