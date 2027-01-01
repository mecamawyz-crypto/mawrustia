mod net;
mod world;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use mawrustia_proto::id::{CUR_RELEASE, VERSION_STRING};
use mawrustia_proto::packets::WorldData;
use tokio::net::TcpListener;
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

const GAME_VERSION: &str = "1.4.6.2";
const DEFAULT_LISTEN: &str = "127.0.0.1:7777";
const MAX_PLAYERS: u8 = 8;

const USAGE: &str = "\
mawrustia, a Terraria 1.4.6.2 dedicated server (protocol 329)

USAGE
    mawrustia --world <PATH> [--listen <ADDR>]    serve a world (default 127.0.0.1:7777)
    mawrustia --info <PATH>                       read a .wld and report what it holds
    mawrustia --help

What a joining client gets today: the greeting, the world header, every tile section and the
marker that ends the tile stream. There is no player state, no tick and no saving yet.
";

enum Command {
    Help,
    Idle,
    Info(PathBuf),
    Serve { world: PathBuf, listen: String },
}

#[tokio::main]
async fn main() -> ExitCode {
    init_tracing();

    let command = match parse(std::env::args().skip(1).collect()) {
        Ok(command) => command,
        Err(message) => return fail(&message),
    };

    match command {
        Command::Help => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Command::Idle => {
            tracing::info!(
                "mawrustia {} targets Terraria {} (protocol {}, {}); try --help",
                env!("CARGO_PKG_VERSION"),
                GAME_VERSION,
                CUR_RELEASE,
                VERSION_STRING
            );
            ExitCode::SUCCESS
        }
        Command::Info(path) => inspect(&path),
        Command::Serve { world, listen } => serve(&world, &listen).await,
    }
}

fn parse(args: Vec<String>) -> Result<Command, String> {
    let mut world: Option<PathBuf> = None;
    let mut info: Option<PathBuf> = None;
    let mut listen = DEFAULT_LISTEN.to_string();

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--world" => {
                let path = args.next().ok_or("--world needs the path of a .wld file")?;
                world = Some(PathBuf::from(path));
            }
            "--info" => {
                let path = args.next().ok_or("--info needs the path of a .wld file")?;
                info = Some(PathBuf::from(path));
            }
            "--listen" => {
                listen = args
                    .next()
                    .ok_or("--listen needs an address, like 0.0.0.0:7777")?;
            }
            other => return Err(format!("unknown argument {other:?}; try --help")),
        }
    }

    match (world, info) {
        (Some(world), None) => Ok(Command::Serve { world, listen }),
        (None, Some(path)) => Ok(Command::Info(path)),
        (Some(_), Some(_)) => Err("--world serves and --info reports; pick one".to_string()),
        (None, None) => Ok(Command::Idle),
    }
}

fn init_tracing() {
    let filter = std::env::var("MAWRUSTIA_LOG")
        .ok()
        .and_then(|spec| spec.parse::<Targets>().ok())
        .unwrap_or_else(|| Targets::new().with_default(tracing::Level::INFO));
    // The filter alone prints nothing: it is a layer that decides, not one that writes.
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .init();
}

fn fail(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::FAILURE
}

async fn serve(path: &Path, listen: &str) -> ExitCode {
    let world = match world::wld::load(path) {
        Ok(world) => world,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let listener = match TcpListener::bind(listen).await {
        Ok(listener) => listener,
        Err(error) => return fail(&format!("cannot listen on {listen}: {error}")),
    };
    let port = match listener.local_addr() {
        Ok(address) => address.port(),
        Err(error) => return fail(&format!("cannot read the listener address: {error}")),
    };

    tracing::info!(
        world = %world.name,
        size = %format!("{}x{}", world.width(), world.height()),
        sections = world.sections_x() * world.sections_y(),
        listen,
        "serving"
    );

    match net::Server::new(Arc::new(world), port, MAX_PLAYERS)
        .serve(listener)
        .await
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&format!("server stopped: {error}")),
    }
}

/// Report what a `.wld` holds, and prove it re-encodes as packet 7.
///
/// The reader's own test needs a save this repository cannot ship, so this command is what checks
/// the reader against a real one.
fn inspect(path: &Path) -> ExitCode {
    let world = match world::wld::load(path) {
        Ok(world) => world,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let (width, height) = (world.width(), world.height());
    let (mut blocks, mut walls, mut liquid, mut empty) = (0u64, 0u64, 0u64, 0u64);
    for y in 0..height {
        for x in 0..width {
            let tile = world.tile(x, y);
            blocks += u64::from(tile.block != 0);
            walls += u64::from(tile.wall != 0);
            liquid += u64::from(tile.liquid != 0);
            empty += u64::from(tile.block == 0 && tile.wall == 0 && tile.liquid == 0);
        }
    }

    let data = world.world_data();
    let frame = match data.encode() {
        Ok(frame) => frame,
        Err(error) => {
            eprintln!("packet 7 does not encode: {error}");
            return ExitCode::FAILURE;
        }
    };
    let round_trip = match WorldData::decode(&frame[3..]) {
        Ok(decoded) if decoded == data => "ok",
        Ok(_) => "differs",
        Err(_) => "undecodable",
    };

    let spawn = (i32::from(world.spawn_x), i32::from(world.spawn_y));
    let (section_x, section_y) = world.section_of(spawn.0, spawn.1);
    let bounds = world.section_bounds(section_x, section_y);
    let extras = world.extras_for(bounds);
    let (sections_x, sections_y) = (world.sections_x(), world.sections_y());

    println!("world        {}", world.name);
    println!("file         {}", path.display());
    println!("size         {width} x {height} tiles");
    println!("spawn        ({}, {})", spawn.0, spawn.1);
    println!(
        "layers       surface y={}, rock layer y={}",
        world.surface, world.rock_layer
    );
    println!("game mode    {}", world.game_mode);
    println!(
        "time         {} ({})",
        world.time,
        if world.day_time { "day" } else { "night" }
    );
    println!(
        "sections     {sections_x} x {sections_y} = {}",
        sections_x * sections_y
    );
    println!("tiles        {blocks} blocks, {walls} walls, {liquid} liquid, {empty} empty");
    println!(
        "objects      {} chests, {} signs",
        world.chests.iter().flatten().count(),
        world.signs.iter().flatten().count()
    );
    println!(
        "spawn section ({section_x}, {section_y}) covers x {}..{}, y {}..{}: {} chests, {} signs",
        bounds.x,
        bounds.x + i32::from(bounds.width),
        bounds.y,
        bounds.y + i32::from(bounds.height),
        extras.chests.len(),
        extras.signs.len()
    );
    println!("packet 7     {} bytes, re-decode {round_trip}", frame.len());

    if round_trip == "ok" {
        ExitCode::SUCCESS
    } else {
        fail("packet 7 does not survive its own decoder")
    }
}
