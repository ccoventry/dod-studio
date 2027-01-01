//! Demo analyzer that runs in a terminal and produces text output.

use analysis::{
    Analysis, AnalyzerState, Mortality, MortalityState, Round, SteamId, Team, clock_span,
};
use clap::{Parser, Subcommand, ValueEnum};
use humantime::{format_duration, format_rfc3339_seconds};
use native::patch::{PatchOptions, patch_demo_highlights};
use native::{FileInfo, messages, run_analyzer};
use serde_json::{Value, json};
use std::fmt::{Display, Formatter};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use tabled::{builder::Builder, settings::Style};

fn main() {
    let args = Args::parse();

    if let Some(command) = args.command {
        match command {
            Commands::Analyze {
                demo_paths,
                output_format,
            } => {
                run_analyze_subcommand(demo_paths, output_format);
            }
            Commands::Stats { demo_paths } => run_stats_subcommand(demo_paths),
            Commands::Convert47 { demo_paths, output } => {
                if !run_convert_47_subcommand(demo_paths, output) {
                    std::process::exit(1);
                }
            }
            Commands::PatchStreak {
                input,
                output,
                player,
                weapon,
                min_streak,
                quit,
                fast_forward_speed,
                initial_delay,
                pre_record_buffer,
                record_start_lead,
                record_stop_trail,
                post_record_buffer,
            } => {
                if let Err(e) = run_patch_streak_subcommand(
                    input,
                    output,
                    player,
                    weapon,
                    min_streak,
                    quit,
                    fast_forward_speed,
                    initial_delay,
                    pre_record_buffer,
                    record_start_lead,
                    record_stop_trail,
                    post_record_buffer,
                ) {
                    eprintln!("{}", messages::cli_error(e));
                    std::process::exit(1);
                }
            }
        }
    } else {
        if args.demo_paths.is_empty() {
            eprintln!("{}", messages::CLI_NO_DEMOS);
            std::process::exit(1);
        }
        run_analyze_subcommand(args.demo_paths, args.output_format);
    }
}

fn run_analyze_subcommand(demo_paths: Vec<PathBuf>, output_format: OutputFormat) {
    let mut analyses = vec![];
    for p in &demo_paths {
        match run_analyzer(p) {
            Ok(res) => {
                report_invalid_lifespans(p, &res.1.state);
                analyses.push(res);
            }
            Err(e) => {
                eprintln!("{}", messages::cli_error_analyzing(p.display(), e));
            }
        }
    }

    match output_format {
        OutputFormat::Json => println!("{}", Json::from_iter(analyses)),

        OutputFormat::Markdown => analyses.into_iter().map(Markdown::from).for_each(|output| {
            println!("{output}");
        }),
    };
}

/// Says on stderr, once per demo, how many lives the lifespan columns leave
/// out, so the JSON or Markdown on stdout stays clean (#1998).
fn report_invalid_lifespans(path: &std::path::Path, state: &AnalyzerState) {
    let count: usize = state
        .players
        .iter()
        .map(|player| player.invalid_lifespans())
        .sum();
    if count > 0 {
        eprintln!("{}", messages::cli_invalid_lifespans(path.display(), count));
    }
}

/// Converts each protocol-47 demo to a protocol-48 copy (#239), beside it as
/// `<stem>_p48.dem` or at `output` for a single demo, one line per demo.
/// Returns whether every demo converted.
fn run_convert_47_subcommand(demo_paths: Vec<PathBuf>, output: Option<PathBuf>) -> bool {
    use messages::protocol47 as m;
    if output.is_some() && demo_paths.len() != 1 {
        eprintln!("{}", m::CLI_OUTPUT_NEEDS_ONE_DEMO);
        return false;
    }
    let mut failed = 0;
    for input in &demo_paths {
        let started = std::time::Instant::now();
        match native::patch::protocol47::convert_file(input, output.as_deref()) {
            Ok((written, converted)) => {
                println!(
                    "{}",
                    m::cli_converted(
                        input.display(),
                        written.display(),
                        converted.server_infos,
                        native::utils::duration_text::duration_text(
                            started.elapsed().as_secs_f64()
                        ),
                    )
                );
                if let Some(at) = converted.stopped_at {
                    eprintln!("{}", m::walk_stopped(input.display(), at));
                }
            }
            Err(e) => {
                failed += 1;
                eprintln!("{}", m::cli_not_converted(input.display(), e));
            }
        }
    }
    if demo_paths.len() > 1 {
        println!("{}", m::cli_summary(demo_paths.len() - failed, failed));
    }
    failed == 0
}

/// One read-only stats document per demo, as JSON (#192): the columns a
/// league scoreboard can take from a demo, keyed by the player's global id
/// (a SteamID64 when the demo carries one).
fn run_stats_subcommand(demo_paths: Vec<PathBuf>) {
    let mut rows = vec![];
    for p in &demo_paths {
        match run_analyzer(p) {
            Ok((file, analysis)) => rows.push(stats_json(&file, &analysis)),
            Err(e) => eprintln!("{}", messages::cli_error_analyzing(p.display(), e)),
        }
    }
    println!("{}", Json(json!(rows)));
}

/// `1` or `2` from a `_h1`/`_h2` part of a demo's file name, the league's
/// naming convention. Nothing in the recording itself is checked.
fn half_from_file_name(name: &str) -> Option<u8> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    stem.to_lowercase()
        .split(['_', '-', ' '])
        .find_map(|part| match part {
            "h1" => Some(1),
            "h2" => Some(2),
            _ => None,
        })
}

/// Each player's row of `stats_json`.
fn players_json(state: &AnalyzerState) -> Vec<Value> {
    let team_name = |team: &Team| format!("{team:?}").to_lowercase();

    state
        .players
        .iter()
        .map(|player| {
            json!({
                "id": player.id.to_string(),
                "steam_id": SteamId::try_from(&player.id).ok().map(|s| s.to_string()),
                "name": player.name,
                "team": player.team.as_ref().map(team_name),
                "score": player.stats.0,
                "kills": player.stats.1,
                "deaths": player.stats.2,
                "teamkills": player.teamkills,
                "suicides": player.suicides,
                "obj_points": player.obj_points,
                "cap_credits": player.cap_credits,
                "cap_breaks": player.cap_breaks,
                // How far the player walked while the demo showed them, and
                // for how long (#448); on a POV demo an enemy is followed
                // only while the recorder could see them.
                "walked_m": (f64::from(player.travel.metres()) * 10.0).round() / 10.0,
                "followed_secs": (f64::from(player.travel.seconds) * 10.0).round() / 10.0,
            })
        })
        .collect::<Vec<_>>()
}

fn stats_json(file: &FileInfo, analysis: &Analysis) -> Value {
    let state = &analysis.state;
    let team_name = |team: &Team| format!("{team:?}").to_lowercase();

    let players = players_json(state);

    let captures = state
        .objectives
        .captures
        .iter()
        .map(|capture| {
            json!({
                "time": capture.time.real_offset.as_secs_f32(),
                "flag": capture.flag_name,
                "team": team_name(&capture.team),
                "cappers": capture.cappers().map(|id| id.to_string()).collect::<Vec<_>>(),
                "previous_owner": capture.previous_owner.as_ref().map(team_name),
                // Not a break: the league's breaks are stopped captures,
                // `cap_breaks` above (#192).
                "taken_from_enemy": capture.taken_from_enemy(),
            })
        })
        .collect::<Vec<_>>();

    json!({
        "file": file.name,
        "path": file.path,
        "map": analysis.demo_info.map_name,
        // Every map recorded; the rest covers the first (#217).
        "maps": state.signon_maps,
        "demo_type": analysis.demo_info.demo_type,
        "half": half_from_file_name(&file.name),
        "match_start_witnessed": state.match_start_witnessed,
        "started_late": state.started_late,
        "ended_early": state.ended_early,
        "teams": {
            "allies": if state.allies_are_british {
                state.team_scores.get_team_score(Team::British)
            } else {
                state.team_scores.get_team_score(Team::Allies)
            },
            "axis": state.team_scores.get_team_score(Team::Axis),
        },
        // A block is credited to the team that stopped the capture.
        "cap_blocks": {
            "allies": state.objectives.blocked_attempts(&Team::Axis),
            "axis": state.objectives.blocked_attempts(&Team::Allies),
        },
        // Blocks no player is credited with as a break (#192).
        "blocks_unattributed": state.objectives.blocks_unattributed,
        "attempts_abandoned": state.objectives.attempts_abandoned,
        "players": players,
        "captures": captures,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "the subcommand's entry point: one flag per argument, each independent"
)]
fn run_patch_streak_subcommand(
    input: PathBuf,
    output: PathBuf,
    player_query: String,
    weapon_query: Option<String>,
    min_streak: usize,
    quit: bool,
    fast_forward_speed: f32,
    initial_delay: f32,
    pre_record_buffer: f32,
    record_start_lead: f32,
    record_stop_trail: f32,
    post_record_buffer: f32,
) -> Result<(), String> {
    println!("{}", messages::cli_analyzing_input(input.display()));
    let (_file_info, analysis) = run_analyzer(&input)?;

    // Find player
    let target_player = analysis.state.players.iter().find(|p| {
        let steam_id = SteamId::try_from(&p.id)
            .map(|s| s.to_string())
            .unwrap_or_default();
        p.id.to_string() == player_query
            || steam_id == player_query
            || p.name.to_lowercase() == player_query.to_lowercase()
    });

    let player = match target_player {
        Some(p) => p,
        None => {
            return Err(messages::cli_no_player_match(
                &player_query,
                analysis
                    .state
                    .players
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
    };

    println!("{}", messages::cli_found_player(&player.name, &player.id));

    // Collect killstreaks matching weapon & count filters
    let mut intervals = vec![];
    for streak in &player.kill_streaks {
        if streak.kills.len() < min_streak {
            continue;
        }

        // If weapon query is provided, check if any kill in the streak matches
        if let Some(ref w_query) = weapon_query {
            let matched = streak.kills.iter().any(|(_, weapon, _)| {
                format!("{:?}", weapon)
                    .to_lowercase()
                    .contains(&w_query.to_lowercase())
            });
            if !matched {
                continue;
            }
        }

        if let (Some(first_kill), Some(last_kill)) = (streak.kills.first(), streak.kills.last()) {
            let start_time = first_kill.0.real_offset.as_secs_f32();
            let stop_time = last_kill.0.real_offset.as_secs_f32();
            intervals.push((start_time, stop_time));
            println!(
                "{}",
                messages::cli_selected_streak(streak.kills.len(), start_time, stop_time)
            );
        }
    }

    if intervals.is_empty() {
        let longest = player
            .kill_streaks
            .iter()
            .map(|s| s.kills.len())
            .max()
            .unwrap_or(0);
        return Err(messages::cli_no_killstreaks(
            &player.name,
            min_streak,
            weapon_query.as_deref(),
            longest,
        ));
    }

    println!("{}", messages::CLI_READING_RAW_BYTES);
    let mut demo_bytes =
        std::fs::read(&input).map_err(|e| messages::cli_failed_to_read(input.display(), e))?;
    // The patched copy of a protocol-47 demo says 48, so the game plays it
    // without an outdated-protocol warning (#239). One with no server info
    // to convert stays 47 throughout, as StreamPatcher leaves it, since the
    // game plays that too. The input file is not touched.
    if native::patch::protocol47::is_protocol_47(&demo_bytes) {
        use messages::protocol47 as m;
        match native::patch::protocol47::convert_in_place(&mut demo_bytes) {
            Ok(converted) => println!(
                "{}",
                m::cli_patch_converted(input.display(), converted.server_infos)
            ),
            Err(e) => println!("{}", m::cli_patch_left_at_47(input.display(), e)),
        }
    }

    let hltv_spec_player = if analysis.demo_info.demo_type == "HLTV" {
        Some(player.name.clone())
    } else {
        None
    };

    let player_deaths = player
        .mortality
        .iter()
        .filter(|change| matches!(change.mortality(), Mortality::Dead))
        .map(|change| change.time().real_offset.as_secs_f32())
        .collect::<Vec<_>>();

    let options = PatchOptions {
        exit_on_finish: quit,
        init_commands: vec![],
        custom_commands: vec![],
        fast_forward_speed: Some(fast_forward_speed),
        hltv_spec_player,
        initial_delay: Some(initial_delay),
        pre_record_buffer: Some(pre_record_buffer),
        record_start_lead: Some(record_start_lead),
        record_stop_trail: Some(record_stop_trail),
        post_record_buffer: Some(post_record_buffer),
        player_deaths: Some(player_deaths),
    };

    println!("{}", messages::CLI_PATCHING_HIGHLIGHTS);
    let patched_bytes = patch_demo_highlights(&demo_bytes, &intervals, &options)
        .map_err(|e| messages::labeled(input.display(), e))?;

    println!("{}", messages::cli_writing_patched(output.display()));
    std::fs::write(&output, patched_bytes)
        .map_err(|e| messages::cli_failed_to_write(output.display(), e))?;

    println!("{}", messages::CLI_EXPORT_DONE);
    Ok(())
}

#[derive(Debug, Parser)]
#[command(version)]
struct Args {
    #[command(subcommand)]
    command: Option<Commands>,

    /// List of paths to demo files
    #[arg(value_name = "DEMO_PATHS", num_args = 0..)]
    demo_paths: Vec<PathBuf>,

    /// The kind of string output to produce from an analysis
    #[arg(long, value_enum, default_value_t = OutputFormat::Markdown)]
    output_format: OutputFormat,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Analyze one or more demos
    Analyze {
        /// List of paths to demo files
        demo_paths: Vec<PathBuf>,

        /// The kind of string output to produce from an analysis
        #[arg(long, value_enum, default_value_t = OutputFormat::Markdown)]
        output_format: OutputFormat,
    },
    /// Print league stats per demo as JSON: kills, deaths, teamkills,
    /// suicides, objective points, cap credits, captures and cap blocks, and
    /// how far each player walked and for how long they were followed.
    /// Reads the demos only.
    Stats {
        /// List of paths to demo files
        demo_paths: Vec<PathBuf>,
    },
    /// Convert protocol-47 demos (2004-era) to protocol 48, so today's game
    /// plays them without an outdated-protocol warning. Each copy goes
    /// beside its demo as <name>_p48.dem; the demos themselves are only read.
    #[command(name = "convert-47")]
    Convert47 {
        /// Protocol-47 demo files
        #[arg(required = true)]
        demo_paths: Vec<PathBuf>,

        /// Where to write the copy (one demo only)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Export patched demo capturing player killstreaks
    PatchStreak {
        /// Input demo file path
        #[arg(short, long)]
        input: PathBuf,

        /// Output demo file path
        #[arg(short, long)]
        output: PathBuf,

        /// Filter by player name or SteamID / GlobalID
        #[arg(short, long)]
        player: String,

        /// Filter by weapon (case-insensitive substring, e.g. "k98", "garand")
        #[arg(short, long)]
        weapon: Option<String>,

        /// Minimum killstreak count (default: 3)
        #[arg(short, long, default_value_t = 3)]
        min_streak: usize,

        /// Automatically exit the game 0.5s after playback ends
        #[arg(short, long)]
        quit: bool,

        /// Fast-forward speed multiplier (default: 0.2)
        #[arg(short = 'f', long, default_value_t = 0.2)]
        fast_forward_speed: f32,

        /// Initial delay at normal speed before fast-forwarding in seconds (default: 3.0)
        #[arg(long, default_value_t = 3.0)]
        initial_delay: f32,

        /// Time before killstreak to normalize speed in seconds (default: 6.0)
        #[arg(long, default_value_t = 6.0)]
        pre_record_buffer: f32,

        /// Time before first kill of a streak to start recording in seconds (default: 2.0)
        #[arg(long, default_value_t = 2.0)]
        record_start_lead: f32,

        /// Time after last kill of a streak to stop recording in seconds (default: 2.0)
        #[arg(long, default_value_t = 2.0)]
        record_stop_trail: f32,

        /// Time after last kill of a streak to resume fast-forwarding in seconds (default: 4.0)
        #[arg(long, default_value_t = 4.0)]
        post_record_buffer: f32,
    },
}

#[derive(Clone, Debug, ValueEnum)]
enum OutputFormat {
    /// Markdown document best used in combination with a Markdown renderer
    Markdown,

    /// JSON string for automated tools or custom visualization
    Json,
}

type AnalyzerOutput = (FileInfo, Analysis);

struct Json(Value);

impl FromIterator<AnalyzerOutput> for Json {
    fn from_iter<T: IntoIterator<Item = AnalyzerOutput>>(iter: T) -> Self {
        let analyses = iter.into_iter();

        let json = analyses.fold(vec![], |mut acc, (file, analysis)| {
            let players = analysis
                .state
                .players
                .iter()
                .map(|player| {
                    let id = SteamId::try_from(&player.id)
                        .map(|steam_id| steam_id.to_string())
                        .ok()
                        .unwrap_or(player.id.to_string());

                    json!({
                        "id": id,
                        "name": player.name,
                        "team": player.team.clone().map(|t| format!("{t:?}").to_lowercase()),
                        "score": player.stats.0,
                        "kills": player.stats.1,
                        "deaths": player.stats.2,
                        "lifespan": json!({
                            "avg": format_duration(player.avg_lifespan()).to_string(),
                            "min": format_duration(player.min_lifespan()).to_string(),
                            "max": format_duration(player.max_lifespan()).to_string(),
                        })
                    })
                })
                .collect::<Vec<_>>();

            acc.push(json!({
                "file": file.path,
                // Every map recorded; the rest covers the first (#217).
                "maps": analysis.state.signon_maps,

                "teams": {
                    "allies": if analysis.state.allies_are_british {
                        analysis.state.team_scores.get_team_score(Team::British)
                    } else {
                        analysis.state.team_scores.get_team_score(Team::Allies)
                    },
                    "axis": analysis.state.team_scores.get_team_score(Team::Axis),
                },

                "players": players,
            }));

            acc
        });

        json!(json).into()
    }
}

impl From<Value> for Json {
    fn from(value: Value) -> Self {
        Self(value)
    }
}

impl Display for Json {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let str = serde_json::to_string_pretty(&self.0).map_err(|_| std::fmt::Error)?;

        f.write_str(&str)
    }
}

struct Markdown(FileInfo, Analysis);

impl From<AnalyzerOutput> for Markdown {
    fn from(value: AnalyzerOutput) -> Self {
        Self(value.0, value.1)
    }
}

impl Markdown {
    fn md_escape(str: &str) -> String {
        str.replace("|", r"\|")
            .replace("_", r"\_")
            .replace("*", r"\*")
            .replace("[", r"\[")
            .replace("]", r"\]")
    }
}

impl Display for Markdown {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        // Header section
        {
            let file_name = &self.0.name;
            let map_name = &self.1.demo_info.map_name;
            writeln!(f, "# Summary: {file_name} on {map_name}\n")?;

            let maps = &self.1.state.signon_maps;
            let maps = maps.iter().map(|m| Self::md_escape(m)).collect::<Vec<_>>();
            if let Some(line) = messages::several_maps::recorded_line(&maps) {
                writeln!(f, "- {line}")?;
            }
            let file_path = &self.0.path;
            writeln!(f, "- File path: `{file_path}`")?;
            let file_created_at = format_rfc3339_seconds(self.0.created_at);
            writeln!(f, "- File created at: {file_created_at}")?;
            let demo_protocol = &self.1.demo_info.demo_protocol;
            writeln!(f, "- Demo protocol: {demo_protocol}")?;
            let network_protocol = &self.1.demo_info.network_protocol;
            writeln!(f, "- Network protocol: {network_protocol}")?;
            let app_version = env!("CARGO_PKG_VERSION");
            writeln!(f, "- Analyzer version: {app_version}")?;
            let report_created_at = format_rfc3339_seconds(SystemTime::now());
            writeln!(f, "- Report created at: {report_created_at}")?;
        }

        writeln!(f)?;

        // Player scoreboard section
        {
            let mut table_builder = Builder::default();
            table_builder.push_record([
                "ID",
                "Name",
                "Team",
                "Class",
                "Score",
                "Kills",
                "Deaths",
                "Avg. Life",
                "Min. Life",
                "Max. Life",
            ]);

            for player in &self.1.state.players {
                table_builder.push_record([
                    player.id.to_string(),
                    Self::md_escape(&player.name),
                    match &player.team {
                        None => "Unknown",
                        Some(Team::Allies) => "Allies",
                        Some(Team::British) => "British",
                        Some(Team::Axis) => "Axis",
                        Some(Team::Spectators) => "Spectators",
                        Some(Team::Unassigned) => "Unassigned",
                    }
                    .to_string(),
                    match &player.class {
                        None => "Unknown".to_string(),
                        Some(x) => format!("{x:?}"),
                    },
                    player.stats.0.to_string(),
                    player.stats.1.to_string(),
                    player.stats.2.to_string(),
                    format_duration(player.avg_lifespan()).to_string(),
                    format_duration(player.min_lifespan()).to_string(),
                    format_duration(player.max_lifespan()).to_string(),
                ]);
            }

            let (allies_score, axis_score) = (
                if self.1.state.allies_are_british {
                    self.1.state.team_scores.get_team_score(Team::British)
                } else {
                    self.1.state.team_scores.get_team_score(Team::Allies)
                },
                self.1.state.team_scores.get_team_score(Team::Axis),
            );

            let allies_name = if self.1.state.allies_are_british {
                "British"
            } else {
                "Allies"
            };

            let match_result_fragment = format!(
                ": {} ({}) {} Axis ({})",
                allies_name,
                allies_score,
                if allies_score > axis_score { ">" } else { "<" },
                axis_score
            );

            writeln!(f, "## Scoreboard{match_result_fragment}\n")?;

            let mut table = table_builder.build();
            table.with(Style::markdown());

            writeln!(f, "{table}")?;
        }

        writeln!(f)?;

        // Rounds section
        {
            let mut table_builder = Builder::default();
            table_builder.push_record([
                "Round",
                "Start Time",
                "Duration",
                "Winner",
                "Kills by Winner",
            ]);

            let began = self.1.state.recording_began();
            // Counted over the finished rounds alone, as Studio's Rounds tab does.
            let mut number = 0;
            for round in &self.1.state.rounds {
                if let Round::Completed {
                    start_time,
                    end_time,
                    winner_stats,
                } = round
                {
                    number += 1;
                    let (start, length) = clock_span(start_time, end_time, began);
                    let duration = Duration::new(length.as_secs(), 0);
                    let start_time = Duration::new(start.as_secs(), 0);

                    table_builder.push_record([
                        number.to_string(),
                        format_duration(start_time).to_string(),
                        format_duration(duration).to_string(),
                        if let Some((winner, _)) = winner_stats {
                            format!("{winner:?}")
                        } else {
                            String::new()
                        },
                        if let Some((_, kills)) = winner_stats {
                            kills.to_string()
                        } else {
                            String::new()
                        },
                    ]);
                }
            }

            writeln!(f, "## Rounds\n")?;

            let mut table = table_builder.build();
            table.with(Style::markdown());

            writeln!(f, "{table}")?;
        }

        writeln!(f)?;

        // Team weapon breakdowns
        {
            writeln!(f, "## Team Weapon Breakdowns\n")?;

            let mut allies_breakdown = std::collections::HashMap::new();
            let mut british_breakdown = std::collections::HashMap::new();
            let mut axis_breakdown = std::collections::HashMap::new();

            for player in &self.1.state.players {
                if let Some(team) = &player.team {
                    let target_map = match team {
                        Team::Allies => Some(&mut allies_breakdown),
                        Team::British => Some(&mut british_breakdown),
                        Team::Axis => Some(&mut axis_breakdown),
                        _ => None,
                    };

                    if let Some(target_map) = target_map {
                        for (weapon, (kills, teamkills)) in &player.weapon_breakdown {
                            let entry = target_map.entry(weapon.clone()).or_insert((0, 0));
                            entry.0 += kills;
                            entry.1 += teamkills;
                        }
                    }
                }
            }

            for (team_name, breakdown) in [
                ("Allies", allies_breakdown),
                ("British", british_breakdown),
                ("Axis", axis_breakdown),
            ] {
                if breakdown.is_empty() {
                    continue;
                }

                writeln!(f, "### {team_name}\n")?;

                let mut table_builder = Builder::default();
                table_builder.push_record(["Weapon", "Kills", "Team Kills"]);

                let mut breakdown_vec = Vec::from_iter(breakdown);
                breakdown_vec.sort_by(|(_, l), (_, r)| l.cmp(r).reverse());

                for (weapon, (kills, teamkills)) in breakdown_vec {
                    table_builder.push_record([
                        format!("{weapon:?}"),
                        kills.to_string(),
                        teamkills.to_string(),
                    ]);
                }

                let mut table = table_builder.build();
                table.with(Style::markdown());

                writeln!(f, "{table}\n")?;
            }
        }

        writeln!(f)?;

        // Individual player summaries
        {
            writeln!(f, "## Player Summaries\n")?;

            for player in &self.1.state.players {
                writeln!(f, "### {}\n", Self::md_escape(&player.name))?;

                // Kills per weapon section
                writeln!(f, "#### Weapon Breakdown\n")?;

                let mut table_builder = Builder::default();
                table_builder.push_record(["Weapon", "Kills", "Team Kills"]);

                for (weapon, (kills, teamkills)) in player.weapon_breakdown.iter() {
                    table_builder.push_record([
                        format!("{weapon:?}"),
                        kills.to_string(),
                        teamkills.to_string(),
                    ]);
                }

                let mut table = table_builder.build();
                table.with(Style::markdown());

                writeln!(f, "{table}\n")?;

                // Kill streaks section
                writeln!(f, "#### Kill Streaks\n")?;

                let mut table_builder = Builder::default();
                table_builder.push_record([
                    "Wave",
                    "Total Kills",
                    "Start Time",
                    "Duration",
                    "Weapons Used",
                ]);

                for (wave, kill_streak) in player.kill_streaks.iter().enumerate() {
                    if let (Some((start_time, _, _)), Some((end_time, _, _))) =
                        (kill_streak.kills.first(), kill_streak.kills.last())
                    {
                        let start_time_offset =
                            Duration::new(start_time.viewdemo_offset.as_secs(), 0);
                        let streak_duration = Duration::new((end_time - start_time).as_secs(), 0);

                        let mut grouped = Vec::new();
                        for (_, weapon, _) in &kill_streak.kills {
                            let name = format!("{weapon:?}");
                            if let Some((last_name, count)) = grouped.last_mut()
                                && *last_name == name
                            {
                                *count += 1;
                                continue;
                            }
                            grouped.push((name, 1));
                        }
                        let weapons_used = grouped
                            .into_iter()
                            .map(|(name, count)| {
                                if count > 1 {
                                    format!("{} x{}", name, count)
                                } else {
                                    name
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(", ");

                        table_builder.push_record([
                            (wave + 1).to_string(),
                            kill_streak.kills.len().to_string(),
                            format_duration(start_time_offset).to_string(),
                            format_duration(streak_duration).to_string(),
                            weapons_used,
                        ]);
                    }
                }

                let mut table = table_builder.build();
                table.with(Style::markdown());

                writeln!(f, "{table}\n")?;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::half_from_file_name;

    #[test]
    fn half_comes_from_the_file_name() {
        assert_eq!(
            half_from_file_name("ktps8w1-dyelife_soul_lenn_h1.dem"),
            Some(1)
        );
        assert_eq!(
            half_from_file_name("ktps9qf-dice_clinic_m1_armory_h2_hltv.dem"),
            Some(2)
        );
        assert_eq!(
            half_from_file_name("ktps8w8-stealth_ih_saints_h1_p2.dem"),
            Some(1)
        );
        assert_eq!(half_from_file_name("k4-ktps9w3-ih-anzio-axis.dem"), None);
        assert_eq!(half_from_file_name("solifotw-greetz1.dem"), None);
    }

    fn fixture() -> analysis::Analysis {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../test-fixtures/ci_fixture.dem"
        );
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        analysis::Analysis::try_from_bytes(&bytes).unwrap_or_else(|e| panic!("{e}"))
    }

    /// Each output lists the maps of a demo that recorded several, and the
    /// Markdown says its report covers the first (#2273).
    #[test]
    fn every_output_names_all_the_maps_recorded() {
        let file = || super::FileInfo {
            created_at: std::time::SystemTime::UNIX_EPOCH,
            name: "two.dem".into(),
            path: "demos/two.dem".into(),
            size_bytes: 1,
        };
        let of = |maps: &[&str]| {
            let mut analysis = fixture();
            analysis.state.signon_maps = maps.iter().map(|map| (*map).to_string()).collect();
            analysis
        };
        let one = super::Markdown(file(), of(&["dod_anzio"])).to_string();
        assert!(!one.contains("Maps recorded"), "{one}");

        let maps = ["dod_anzio", "dod_flash"];
        let listed = serde_json::json!(maps);
        assert_eq!(super::stats_json(&file(), &of(&maps))["maps"], listed);
        let json: super::Json = [(file(), of(&maps))].into_iter().collect();
        assert_eq!(json.0[0]["maps"], listed);
        let report = super::Markdown(file(), of(&maps)).to_string();
        let line =
            r"- Maps recorded: 2 (dod\_anzio, dod\_flash). This report covers only the first";
        assert!(report.contains(line), "{report}");
    }

    /// A round reset before it ended has no row, and takes no number.
    #[test]
    fn the_rounds_are_numbered_over_the_finished_ones() {
        let mut analysis = fixture();
        let at = analysis.state.current_time.clone();
        let finished = || super::Round::Completed {
            start_time: at.clone(),
            end_time: at.clone(),
            winner_stats: None,
        };
        let cut_off = super::Round::Active {
            allies_kills: 0,
            axis_kills: 0,
            start_time: at.clone(),
        };
        analysis.state.rounds = vec![cut_off, finished(), finished()];
        let file = super::FileInfo {
            created_at: std::time::SystemTime::UNIX_EPOCH,
            name: "one.dem".into(),
            path: "demos/one.dem".into(),
            size_bytes: 1,
        };
        let report = super::Markdown(file, analysis).to_string();
        let (_, rounds) = report.split_once("## Rounds").unwrap();
        let (rounds, _) = rounds.split_once("## Team Weapon").unwrap();
        // Past the header and the line under it.
        let numbers: Vec<&str> = rounds
            .lines()
            .filter(|line| line.starts_with('|'))
            .skip(2)
            .filter_map(|line| line.split('|').nth(1))
            .map(str::trim)
            .collect();
        assert_eq!(numbers, ["1", "2"], "{rounds}");
    }

    /// The stats JSON carries each player's distance walked (#448), pinned on
    /// the CI fixture's recorder (`analysis`'s fixture test: 38,150 units).
    #[test]
    fn a_players_row_carries_the_distance_walked() {
        let analysis = fixture();
        let rows = super::players_json(&analysis.state);
        let recorder = rows
            .iter()
            .find(|row| row["name"] == "CI_FIXTURE DEMO TESTER")
            .unwrap_or_else(|| panic!("no recorder row"));
        let walked = recorder["walked_m"].as_f64().unwrap_or(0.0);
        assert!((walked - 969.0).abs() < 1.0, "{walked}");
        let followed = recorder["followed_secs"].as_f64().unwrap_or(0.0);
        assert!((followed - 282.0).abs() < 0.5, "{followed}");
        assert!(
            ((followed * 10.0).round() - followed * 10.0).abs() < 1e-6,
            "{followed}"
        );
    }
}
