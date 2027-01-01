mod world;

use std::path::Path;
use std::process::ExitCode;

use mawrustia_proto::id::{CUR_RELEASE, VERSION_STRING};
use mawrustia_proto::packets::WorldData;
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

const GAME_VERSION: &str = "1.4.6.2";

const USAGE: &str = "\
mawrustia, a Terraria 1.4.6.2 dedicated server (protocol 329)

USAGE
    mawrustia --world <PATH>    read a .wld and report what it holds
    mawrustia --help

The network layer that will serve the world is the next piece; until it exists, --world is how
the reader is exercised against a real save.
";

#[tokio::main]
async fn main() -> ExitCode {
    init_tracing();

    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("-h" | "--help") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("--world") => match args.next() {
            Some(path) => inspect(Path::new(&path)),
            None => fail("--world needs the path of a .wld file"),
        },
        Some(other) => fail(&format!("unknown argument {other:?}; try --help")),
        None => {
            tracing::info!(
                "mawrustia {} targets Terraria {} (protocol {}, {})",
                env!("CARGO_PKG_VERSION"),
                GAME_VERSION,
                CUR_RELEASE,
                VERSION_STRING
            );
            ExitCode::SUCCESS
        }
    }
}

fn init_tracing() {
    let filter = std::env::var("MAWRUSTIA_LOG")
        .ok()
        .and_then(|spec| spec.parse::<Targets>().ok())
        .unwrap_or_else(|| Targets::new().with_default(tracing::Level::INFO));
    tracing_subscriber::registry().with(filter).init();
}

fn fail(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::FAILURE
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
