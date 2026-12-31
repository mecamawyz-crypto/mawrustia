//! The start menu: a short numbered menu, then out of the way.
//!
//! It exists for the one moment where an operator has nothing else to go on — the first run, when
//! there is no prompt yet and `help` has not been read. Everything it offers is a choice that has
//! to be made *before* the world is generated or loaded, which is why it runs there and not later.
//!
//! Afterwards it would only be in the way, so `Enter` means "start" and a stdin that is not a
//! terminal (a service, a pipe, a test) never sees it at all. The prompt it hands over to is the
//! sticky console in `console.rs`; this module only ever touches stdio in cooked mode, before that
//! prompt exists, so the two never fight over the terminal.
//!
//! It reads from the terminal device one byte at a time, not from a buffered `stdin`. A buffered
//! reader takes whatever is already in the kernel queue, which for a pasted script is every line
//! after the one the menu wanted — and the console that takes over next would never see them.
//!
//! One byte at a time is as far as this can go: a pasted trailing newline still arrives while the
//! terminal is in cooked mode, and the line discipline swallows it before the console's raw mode
//! exists. Typed input is unaffected (nothing is typed before the prompt appears), and a pasted
//! command is echoed at the prompt with only its Enter missing, which is visible rather than silent.

use std::{
    io::{IsTerminal, Read, Write},
    path::PathBuf,
};

use crate::{
    config::Config,
    term::{self, Palette, sgr},
    worlds,
};

/// What the caller should do once the menu is finished with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Every choice has been folded into the config; carry on and serve.
    Start,
    /// The operator asked to quit.
    Quit,
}

/// Whether to offer the menu at all.
///
/// Split from the terminal check so the rule can be tested without a terminal: a service started
/// with no stdin, a piped `echo stop | terrustia`, `--headless` and the explicit `--no-menu` all
/// have to start serving immediately, exactly as they did before this existed.
pub fn should_offer(headless: bool, skip: bool, stdin_tty: bool, stdout_tty: bool) -> bool {
    !headless && !skip && stdin_tty && stdout_tty
}

/// The same question, answered against the real stdio.
pub fn offered(headless: bool, skip: bool) -> bool {
    should_offer(
        headless,
        skip,
        std::io::stdin().is_terminal(),
        std::io::stdout().is_terminal(),
    )
}

/// One typed line at the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Start,
    Worlds,
    NewWorld,
    ShowConfig,
    Quit,
    Unknown,
}

/// An empty line starts, because that is what a person who wants the default does.
fn classify(line: &str) -> Choice {
    match line.trim() {
        "" | "1" => Choice::Start,
        "2" => Choice::Worlds,
        "3" => Choice::NewWorld,
        "4" => Choice::ShowConfig,
        "5" | "q" | "quit" => Choice::Quit,
        _ => Choice::Unknown,
    }
}

/// Read a world out of a list by position, or take what was typed as a path.
fn pick_world(line: &str, candidates: &[PathBuf]) -> Result<PathBuf, String> {
    let line = line.trim();
    if line.is_empty() {
        return Err("nothing typed".into());
    }
    if let Ok(position) = line.parse::<usize>() {
        return match position.checked_sub(1).and_then(|i| candidates.get(i)) {
            Some(path) => Ok(path.clone()),
            None => Err(format!(
                "there is no world {position}; the list has {}",
                candidates.len()
            )),
        };
    }
    let path = worlds::resolve(line);
    if path.exists() {
        Ok(path)
    } else {
        Err(format!("no world at {line}"))
    }
}

/// Run the menu against the real terminal.
pub fn run(config: &mut Config, palette: Palette) -> std::io::Result<Outcome> {
    let Ok(mut device) = tty::open() else {
        // A terminal that cannot be opened is a terminal that cannot be asked; serve, do not ask.
        return Ok(Outcome::Start);
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    run_with(&mut device, &mut out, config, palette, &worlds::list())
}

/// The terminal itself, rather than the process's `stdin`.
mod tty {
    #[cfg(unix)]
    pub fn open() -> std::io::Result<std::fs::File> {
        std::fs::File::open("/dev/tty")
    }

    #[cfg(windows)]
    pub fn open() -> std::io::Result<std::fs::File> {
        std::fs::File::open("CONIN$")
    }
}

fn run_with(
    input: &mut impl Read,
    out: &mut impl Write,
    config: &mut Config,
    palette: Palette,
    candidates: &[PathBuf],
) -> std::io::Result<Outcome> {
    loop {
        write!(out, "{}", render(palette, config, candidates))?;
        out.flush()?;
        let Some(line) = read_line(input)? else {
            // A closed stdin is not a reason to hang or to fail: take the default and serve.
            return Ok(Outcome::Start);
        };
        match classify(&line) {
            Choice::Start => return Ok(Outcome::Start),
            Choice::Quit => return Ok(Outcome::Quit),
            Choice::ShowConfig => {
                write!(out, "\n{}", effective_config(palette, config))?;
            }
            Choice::Worlds => match ask_world(input, out, candidates)? {
                Some(path) => {
                    // Loading one world and autosaving into another is how a server eats the world
                    // nobody opened, so the save target follows the choice.
                    config.world_file = Some(path.clone());
                    config.save_file = Some(path.clone());
                    writeln!(out, "  serving {}\n", worlds::display_path(&path))?;
                }
                None => {}
            },
            Choice::NewWorld => {
                write!(out, "\n  name> ")?;
                out.flush()?;
                if let Some(name) = read_line(input)? {
                    let name = name.trim();
                    match worlds::new_world_path(name) {
                        Ok(path) => {
                            // The same three fields `--new` sets. The directory itself is created
                            // by the caller's own setup step, which runs after this returns.
                            config.world_file = None;
                            config.world_name = name.to_string();
                            config.save_file = Some(path.clone());
                            writeln!(out, "  generating {} at {}\n", name, worlds::display_path(&path))?;
                        }
                        Err(why) => writeln!(out, "  {why}\n")?,
                    }
                }
            }
            Choice::Unknown => {
                writeln!(out, "  pick 1-5, or press Enter to start\n")?;
            }
        }
    }
}

/// The `2` branch: print what is there and read a pick. `None` when there is nothing to pick or
/// the operator backed out with an empty line.
fn ask_world(
    input: &mut impl Read,
    out: &mut impl Write,
    candidates: &[PathBuf],
) -> std::io::Result<Option<PathBuf>> {
    if candidates.is_empty() {
        writeln!(
            out,
            "\n  nothing in {} yet — pick 3 to generate one\n",
            worlds::display_path(&worlds::worlds_dir())
        )?;
        return Ok(None);
    }
    writeln!(out)?;
    for (index, path) in candidates.iter().enumerate() {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        writeln!(out, "  {}  {name}", index + 1)?;
    }
    write!(out, "\n  world> ")?;
    out.flush()?;
    let Some(line) = read_line(input)? else {
        return Ok(None);
    };
    if line.trim().is_empty() {
        return Ok(None);
    }
    match pick_world(&line, candidates) {
        Ok(path) => Ok(Some(path)),
        Err(why) => {
            writeln!(out, "  {why}\n")?;
            Ok(None)
        }
    }
}

/// One line, taken a byte at a time so nothing past it is consumed. See the module doc.
fn read_line(input: &mut impl Read) -> std::io::Result<Option<String>> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match input.read(&mut byte)? {
            0 if line.is_empty() => return Ok(None),
            0 => break,
            _ if byte[0] == b'\n' || byte[0] == b'\r' => break,
            _ => line.push(byte[0]),
        }
    }
    Ok(Some(String::from_utf8_lossy(&line).into_owned()))
}

fn render(palette: Palette, config: &Config, candidates: &[PathBuf]) -> String {
    let dim = |text: String| palette.paint(sgr::DIM, &text);
    let mut out = String::from("\n");
    out.push_str(&palette.paint(sgr::BOLD, "start"));
    out.push_str("\n\n");
    out.push_str("  1  start the server now\n");
    out.push_str(&format!(
        "  2  serve a world from {}{}\n",
        worlds::display_path(&worlds::worlds_dir()),
        if candidates.is_empty() {
            dim(" (none yet)".to_string())
        } else {
            dim(format!(" ({} found)", candidates.len()))
        }
    ));
    out.push_str("  3  generate a new world\n");
    out.push_str("  4  show the effective configuration\n");
    out.push_str("  5  quit\n\n");
    out.push_str(&format!("  world   {}\n", world_summary(config)));
    out.push_str(&format!("  listen  {}\n", config.listen));
    out.push_str(&format!("  players {}\n\n", config.max_players));
    out.push_str(&format!("{}\n", dim("[1] > ".to_string())));
    out
}

fn world_summary(config: &Config) -> String {
    match &config.world_file {
        Some(path) => format!("{} (existing)", worlds::display_path(path)),
        None => match config.save_target() {
            Some(path) => format!(
                "{} (new, saved to {})",
                config.world_name,
                worlds::display_path(path)
            ),
            None => config.world_name.clone(),
        },
    }
}

fn effective_config(palette: Palette, config: &Config) -> String {
    let rows: Vec<(&str, String)> = vec![
        ("world", world_summary(config)),
        ("listen", config.listen.to_string()),
        ("max players", config.max_players.to_string()),
        ("autosave", format!("every {}s", config.autosave_secs)),
        ("motd", config.motd.clone()),
        ("password", if config.password.is_empty() { "none".into() } else { "set".into() }),
    ];
    term::info_block(palette, &rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config::default()
    }

    fn scripted(lines: &[&str], candidates: &[PathBuf]) -> (Outcome, Config, String) {
        let mut input = lines.join("\n").into_bytes();
        input.push(b'\n');
        let mut out = Vec::new();
        let mut config = config();
        let outcome = run_with(
            &mut input.as_slice(),
            &mut out,
            &mut config,
            Palette::decide(false, false, true, false),
            candidates,
        )
        .expect("the menu only ever fails when stdout does");
        (outcome, config, String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn enter_starts_and_every_documented_number_means_what_it_says() {
        assert_eq!(classify(""), Choice::Start);
        assert_eq!(classify("   "), Choice::Start);
        assert_eq!(classify("1"), Choice::Start);
        assert_eq!(classify("2"), Choice::Worlds);
        assert_eq!(classify("3"), Choice::NewWorld);
        assert_eq!(classify("4"), Choice::ShowConfig);
        assert_eq!(classify("5"), Choice::Quit);
        assert_eq!(classify("banana"), Choice::Unknown);
    }

    #[test]
    fn a_number_picks_by_position_and_a_path_is_taken_at_its_word() {
        let candidates = vec![PathBuf::from("worlds/A.wld"), PathBuf::from("worlds/B.wld")];
        assert_eq!(pick_world("2", &candidates), Ok(PathBuf::from("worlds/B.wld")));
        assert!(pick_world("0", &candidates).is_err());
        assert!(pick_world("3", &candidates).is_err());
        assert!(pick_world("", &candidates).is_err());
    }

    #[test]
    fn a_new_world_name_fills_in_the_three_fields_the_flag_fills_in() {
        let (outcome, config, _) = scripted(&["3", "Test World", "1"], &[]);
        assert_eq!(outcome, Outcome::Start);
        assert_eq!(config.world_name, "Test World");
        assert_eq!(config.world_file, None);
        assert_eq!(
            config.save_file,
            Some(worlds::worlds_dir().join("Test_World.wld"))
        );
    }

    #[test]
    fn picking_a_world_from_the_list_moves_the_save_target_with_it() {
        let candidates = vec![PathBuf::from("worlds/A.wld"), PathBuf::from("worlds/B.wld")];
        let (outcome, config, _) = scripted(&["2", "2", "1"], &candidates);
        assert_eq!(outcome, Outcome::Start);
        assert_eq!(config.world_file, Some(PathBuf::from("worlds/B.wld")));
        assert_eq!(config.save_file, Some(PathBuf::from("worlds/B.wld")));
    }

    #[test]
    fn an_empty_list_says_so_and_leaves_the_config_alone() {
        let (outcome, config, printed) = scripted(&["2", "1"], &[]);
        assert_eq!(outcome, Outcome::Start);
        assert_eq!(config.world_file, None);
        assert!(printed.contains("nothing in"));
    }

    #[test]
    fn quit_leaves_without_starting() {
        let (outcome, _, _) = scripted(&["5"], &[]);
        assert_eq!(outcome, Outcome::Quit);
    }

    #[test]
    fn nonsense_reprompts_and_a_closed_stdin_takes_the_default() {
        let (outcome, _, printed) = scripted(&["banana"], &[]);
        assert_eq!(outcome, Outcome::Start);
        assert!(printed.contains("pick 1-5"));
    }

    #[test]
    fn the_config_view_lists_where_it_came_from() {
        let (outcome, _, printed) = scripted(&["4", "1"], &[]);
        assert_eq!(outcome, Outcome::Start);
        assert!(printed.contains("autosave"));
        assert!(printed.contains("listen"));
    }

    #[test]
    fn no_terminal_no_menu() {
        assert!(should_offer(false, false, true, true));
        assert!(!should_offer(true, false, true, true), "--headless");
        assert!(!should_offer(false, true, true, true), "--no-menu");
        assert!(!should_offer(false, false, false, true), "stdin is a pipe");
        assert!(!should_offer(false, false, true, false), "stdout is a pipe");
    }
}
