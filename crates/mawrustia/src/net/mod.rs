//! The network layer: accept a client, tell it what this server is, and serve the world.
//!
//! Frames are Terraria's own: `[u16 length][u8 message id][payload]`, little-endian, where the
//! length counts the whole frame including its own two bytes (`MessageBuffer.GetData`).

use std::io::ErrorKind;
use std::sync::Arc;

use mawrustia_proto::id;
use mawrustia_proto::net_text::NetworkText;
use mawrustia_proto::packets::{self, Hello, ServerInfo, SpawnTileData, WorldFlag};
use mawrustia_proto::section::encode_section_packet;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::world::World;

/// Smallest legal frame: the two-byte length prefix plus a message id.
const MIN_FRAME_LEN: usize = 3;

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

/// A world being served, plus the facts about this server that a client is told on arrival.
pub struct Server {
    world: Arc<World>,
    port: u16,
    max_players: u8,
}

impl Server {
    pub fn new(world: Arc<World>, port: u16, max_players: u8) -> Self {
        Self {
            world,
            port,
            max_players,
        }
    }

    /// Accept connections forever, one task each. The world is shared read-only behind an `Arc`
    /// because nothing in this build changes it yet.
    pub async fn serve(self, listener: TcpListener) -> Result<()> {
        let server = Arc::new(self);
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

    /// Greet one client and answer it until it goes away.
    async fn handle(&self, mut socket: TcpStream) -> Result<()> {
        socket.set_nodelay(true)?;

        // Vanilla sends 163 the moment a connection is accepted (`Netplay.cs:256`), before the
        // handshake, and the version string straight after it.
        send(&mut socket, &self.server_info().encode()?).await?;
        let hello = Hello {
            version: id::VERSION_STRING.to_string(),
        };
        send(&mut socket, &hello.encode()?).await?;

        while let Some(frame) = read_frame(&mut socket).await? {
            if !self.dispatch(&mut socket, frame).await? {
                break;
            }
        }
        Ok(())
    }

    /// Handle one client packet. `false` means the connection is finished.
    async fn dispatch(&self, socket: &mut TcpStream, frame: Frame) -> Result<bool> {
        match frame.id {
            id::HELLO => {
                let hello = Hello::decode(&frame.payload)?;
                if !hello.is_supported() {
                    tracing::info!(version = %hello.version, "refusing an unsupported client");
                    let reason = NetworkText::literal(format!(
                        "This server speaks {}; your client announced {}. \
                         Whichever is older needs updating.",
                        id::VERSION_STRING,
                        hello.version
                    ));
                    send(socket, &packets::kick(&reason)?).await?;
                    return Ok(false);
                }
                tracing::info!(version = %hello.version, "handshake accepted");
            }
            id::REQUEST_WORLD_DATA => {
                send(socket, &self.world.world_data().encode()?).await?;
            }
            id::SPAWN_TILE_DATA => {
                let request = SpawnTileData::decode(&frame.payload)?;
                tracing::info!(x = request.x, y = request.y, "sending the world");
                self.send_world(socket).await?;
            }
            other => tracing::debug!(packet = other, "ignored"),
        }
        Ok(true)
    }

    /// The join stream: the world header, the section count, every section, and the marker that
    /// ends the tile stream.
    ///
    /// Vanilla re-sends the world data here rather than relying on packet 6, and the client's
    /// loading sequence expects it (`MessageBuffer.cs` case 8), so this mirrors that.
    async fn send_world(&self, socket: &mut TcpStream) -> Result<()> {
        let world = &self.world;
        send(socket, &world.world_data().encode()?).await?;

        let (sections_x, sections_y) = (world.sections_x(), world.sections_y());
        let sections = sections_x * sections_y;
        // The translation key rather than the English text, which is what vanilla sends here
        // (`Lang.inter[44]`): a literal would put an English loading screen on every client.
        let status = packets::status_text(
            sections,
            &NetworkText::key("LegacyInterface.44", Vec::new()),
            0,
        )?;
        send(socket, &status).await?;

        for section_y in 0..sections_y {
            for section_x in 0..sections_x {
                let bounds = world.section_bounds(section_x, section_y);
                let extras = world.extras_for(bounds);
                let frame = encode_section_packet(bounds, &extras, |x, y| world.tile(x, y))?;
                send(socket, &frame).await?;
            }
        }

        // The tile stream is over. Vanilla's own join tail also sends the live items and NPCs here
        // before this marker; this server has neither yet, so the marker is all that goes out.
        send(socket, &packets::empty(id::INITIAL_SPAWN)?).await?;
        tracing::info!(sections, "world sent");
        Ok(())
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
            current_players: 0,
            server_text: String::new(),
            port_mapped: false,
            external_address: String::new(),
            external_port: 0,
        }
    }
}

async fn send(socket: &mut TcpStream, frame: &[u8]) -> Result<()> {
    socket.write_all(frame).await?;
    Ok(())
}

/// Read one frame. `None` is the client closing cleanly between frames.
async fn read_frame(socket: &mut TcpStream) -> Result<Option<Frame>> {
    let mut prefix = [0u8; 2];
    match socket.read_exact(&mut prefix).await {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error.into()),
    }

    let len = usize::from(u16::from_le_bytes(prefix));
    if len < MIN_FRAME_LEN {
        return Err(NetError::FrameTooShort { len });
    }
    let mut body = vec![0u8; len - 2];
    socket.read_exact(&mut body).await?;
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
    use mawrustia_proto::PacketWriter;
    use mawrustia_proto::packets::WorldData;
    use mawrustia_proto::section::{decode_section_stream, inflate_section_payload};

    use super::*;

    async fn serving(world: Arc<World>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = Server::new(world, port, 8);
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

    #[tokio::test]
    async fn a_client_is_greeted_and_receives_the_whole_world() {
        let world = Arc::new(World::empty(420, 300, "Probe"));
        let port = serving(Arc::clone(&world)).await;
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

        // 163 first, then the version string the client compares against.
        let info = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(info.id, id::SERVER_INFO);
        let info = ServerInfo::decode(&info.payload).unwrap();
        assert_eq!(info.world_name, "Probe");
        assert_eq!(info.listen_port, i32::from(port));
        assert_eq!(info.max_tiles_x, 420);

        let greeting = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(greeting.id, id::HELLO);
        assert!(Hello::decode(&greeting.payload).unwrap().is_supported());

        // The client answers, asks for the world, then for the tiles around its spawn.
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

        client.write_all(&spawn_request()).await.unwrap();

        let again = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(again.id, id::WORLD_DATA, "vanilla re-sends the header here");

        let status = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(status.id, id::STATUS_TEXT_SIZE);

        // 420x300 is 3 sections across and 2 down, and each one must decode as a real client would.
        let mut decoded_sections = Vec::new();
        for _ in 0..6 {
            let frame = read_frame(&mut client).await.unwrap().unwrap();
            assert_eq!(frame.id, id::TILE_SECTION);
            let stream = inflate_section_payload(&frame.payload).unwrap();
            let (bounds, tiles, extras) = decode_section_stream(&stream).unwrap();
            // The right-hand column is a partial section: 420 is 200 + 200 + 20.
            assert_eq!(tiles.len(), bounds.width as usize * bounds.height as usize);
            assert!(extras.chests.is_empty());
            decoded_sections.push((bounds.x, bounds.y));
        }
        decoded_sections.sort_unstable();
        assert_eq!(
            decoded_sections,
            [(0, 0), (0, 150), (200, 0), (200, 150), (400, 0), (400, 150)]
        );

        let done = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(done.id, id::INITIAL_SPAWN);
        assert!(done.payload.is_empty());
    }

    #[tokio::test]
    async fn an_older_client_is_refused_and_told_which_side_is_behind() {
        let world = Arc::new(World::empty(200, 150, "Refuse"));
        let port = serving(world).await;
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

        read_frame(&mut client).await.unwrap().unwrap(); // 163
        read_frame(&mut client).await.unwrap().unwrap(); // 1

        let old = Hello {
            version: "Terraria326".to_string(),
        };
        client.write_all(&old.encode().unwrap()).await.unwrap();

        let kick = read_frame(&mut client).await.unwrap().unwrap();
        assert_eq!(kick.id, id::KICK);
        let mut payload = mawrustia_proto::PacketReader::new(&kick.payload);
        let reason = NetworkText::read(&mut payload).unwrap();
        assert!(reason.text.contains("Terraria326"), "{reason:?}");
        assert!(reason.text.contains("Terraria329"), "{reason:?}");

        // The server closes after kicking rather than leaving the socket open.
        assert!(read_frame(&mut client).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_frame_below_the_minimum_length_ends_the_connection() {
        let world = Arc::new(World::empty(200, 150, "Short"));
        let port = serving(world).await;
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        read_frame(&mut client).await.unwrap().unwrap();
        read_frame(&mut client).await.unwrap().unwrap();

        client.write_all(&[1, 0]).await.unwrap();
        assert!(read_frame(&mut client).await.unwrap().is_none());
    }
}
