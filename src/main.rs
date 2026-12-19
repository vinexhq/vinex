use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use vinex::commands::{self, esc, esc_lines, FileArg, Output, Surface};
use vinex::limits::Limits;

#[derive(Parser)]
#[command(
    name = "vinex",
    // Usage lines say `vinex`, not the file's name (`vinex.exe` on Windows).
    bin_name = "vinex",
    version,
    about = "Plain-text reactive calculations for humans and LLMs"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
    /// Read stdin (`-`) as Markdown instead of .vx
    #[arg(long, global = true)]
    markdown: bool,
    /// Most evaluation steps per file [default: 10,000,000,000]
    #[arg(long, global = true, value_name = "N", value_parser = clap::value_parser!(u64).range(1..))]
    max_steps: Option<u64>,
    /// Most memory in use, e.g. 512M or 4G [default: 2G]
    #[arg(long, global = true, value_name = "SIZE", value_parser = vinex::limits::parse_size)]
    max_memory: Option<usize>,
    /// Most time for the whole command, e.g. 30s or 500ms [default: none; for each
    /// call of `vinex mcp`: 30s]
    #[arg(long, global = true, value_name = "DURATION", value_parser = vinex::limits::parse_duration)]
    timeout: Option<std::time::Duration>,
    /// Print one JSON report on stdout (SPEC §14.3)
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Evaluate an expression, optionally in the context of a file
    Eval {
        #[arg(allow_hyphen_values = true)]
        expr: String,
        #[arg(short, long)]
        file: Option<PathBuf>,
    },
    /// Print values or expressions from a file
    Get {
        file: PathBuf,
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Show how a value or table cell is computed
    Explain {
        file: PathBuf,
        /// A value (`ltv`) or a table cell (`customers[2].mrr`)
        name: String,
    },
    /// Evaluate a table expression and print the table
    Query {
        file: PathBuf,
        /// A table expression: `customers where seats > 20 select plan, mrr`
        query: String,
    },
    /// What-if: change inputs or table cells in memory (or with --write)
    Set {
        file: PathBuf,
        /// `name=value` or `table[row].column=value`
        assignments: Vec<String>,
        /// A value or expression to print after the change (repeatable)
        #[arg(long)]
        get: Vec<String>,
        /// Change a rate, e.g. --rate "EUR=1.10 USD"
        #[arg(long = "rate")]
        rates: Vec<String>,
        /// Save the change to the file
        #[arg(long)]
        write: bool,
        /// Allow overriding formulas and computed cells
        #[arg(long)]
        force: bool,
    },
    /// Append a row to a table and save the file
    Add {
        file: PathBuf,
        /// The table: `customers`
        table: String,
        /// `column=value`; a computed column only as an override, `mrr= =600`
        cells: Vec<String>,
        /// Write even if the new row makes a value or cell an error
        #[arg(long)]
        force: bool,
    },
    /// Delete a table row, named by number or condition, and save the file
    Delete {
        file: PathBuf,
        /// The row: `customers[2]`, `customers[-1]`, `customers[plan == "team"]`
        rows: String,
        /// Delete every row the condition matches (otherwise it must match one)
        #[arg(long)]
        all: bool,
        /// Write even if deleting makes a value or cell an error
        #[arg(long)]
        force: bool,
    },
    /// Lay files out canonically (aligned `=` and `# =>`, padded tables)
    Fmt {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Don't write; exit 3 if any line would change
        #[arg(long)]
        check: bool,
    },
    /// Report errors and warnings without writing anything
    Check {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Also list every per-row override of a computed column
        #[arg(long)]
        overrides: bool,
    },
    /// Recompute and write `# =>` annotations and computed cells
    Calc {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Don't write; exit 3 if anything would change
        #[arg(long)]
        check: bool,
    },
    /// List inputs with their values and descriptions
    Inputs { file: PathBuf },
    /// Serve the commands as MCP tools on stdio
    Mcp {
        /// The directory whose files the tools may read and write
        #[arg(long, value_name = "DIR")]
        root: Option<PathBuf>,
        /// Most bytes in a tool's result, e.g. 64K or 4M [default: 4M]
        #[arg(long, value_name = "SIZE", value_parser = vinex::limits::parse_size)]
        max_output: Option<usize>,
    },
    /// Print the instructions for agents (for CLAUDE.md or AGENTS.md)
    AgentInstructions,
}

/// The options before the subcommand that take a value (`--max-steps 1`).
const GLOBAL_VALUES: &[&str] = &["--max-steps", "--max-memory", "--timeout"];

/// The subcommand of a command line: its first argument that isn't an
/// option or the value of a global option.
fn subcommand(args: &[std::ffi::OsString]) -> Option<&str> {
    let mut args = args.iter().skip(1).filter_map(|a| a.to_str());
    while let Some(a) = args.next() {
        if GLOBAL_VALUES.contains(&a) {
            args.next();
        } else if !a.starts_with('-') {
            return Some(a);
        }
    }
    None
}

// Memory in use is counted for --max-memory (§14.6). musl's own allocator is
// slow under heavy allocation, so the musl builds (the Linux release archives)
// use mimalloc; every other target uses the system allocator.
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: vinex::limits::Counting<mimalloc::MiMalloc> =
    vinex::limits::Counting(mimalloc::MiMalloc);
#[cfg(not(target_env = "musl"))]
#[global_allocator]
static GLOBAL: vinex::limits::Counting<std::alloc::System> =
    vinex::limits::Counting(std::alloc::System);

fn main() -> ExitCode {
    // A fixed stack, sized by a test for the deepest nesting allowed.
    let worker = std::thread::Builder::new()
        .stack_size(vinex::STACK_SIZE)
        .spawn(run)
        .expect("start worker thread");
    ExitCode::from(worker.join().unwrap_or(2))
}

fn run() -> u8 {
    // A usage error is JSON whenever `--json` is on the command line, even
    // where clap can't read it; except for `vinex mcp`, whose stdout is the
    // protocol: its refusals are always text on stderr (§15.1).
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let mcp = subcommand(&args) == Some("mcp");
    let json = !mcp && args.iter().skip(1).any(|a| a == "--json");
    let cli = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(e) => return clap_error(&e, json),
    };
    if let Cmd::Mcp { root, max_output } = &cli.cmd {
        if cli.markdown {
            let msg = "--markdown applies to stdin (`-`) only; vinex mcp reads no file from stdin";
            return commands::usage_error(&mut Output::cli(), msg, None, false);
        }
        let limits = vinex::mcp::call_limits(cli.max_steps, cli.max_memory, cli.timeout);
        let max_output = max_output.unwrap_or(vinex::mcp::DEFAULT_MAX_OUTPUT);
        return cmd_mcp(root.as_deref(), limits, max_output);
    }
    if cli.markdown {
        let paths: Vec<&PathBuf> = match &cli.cmd {
            Cmd::Mcp { .. } | Cmd::AgentInstructions => Vec::new(),
            Cmd::Eval { file, .. } => file.iter().collect(),
            Cmd::Get { file, .. }
            | Cmd::Explain { file, .. }
            | Cmd::Query { file, .. }
            | Cmd::Set { file, .. }
            | Cmd::Add { file, .. }
            | Cmd::Delete { file, .. }
            | Cmd::Inputs { file, .. } => {
                vec![file]
            }
            Cmd::Check { files, .. } | Cmd::Calc { files, .. } | Cmd::Fmt { files, .. } => {
                files.iter().collect()
            }
        };
        if paths.is_empty() || paths.iter().any(|p| p.as_os_str() != "-") {
            return commands::usage_error(
                &mut Output::cli(),
                "--markdown applies to stdin (`-`) only; a file's extension decides how it is read",
                None,
                json,
            );
        }
    }
    commands::set_stdin_markdown(cli.markdown);
    vinex::limits::set(Limits {
        steps: cli.max_steps.unwrap_or(vinex::limits::DEFAULT_STEPS),
        memory: cli.max_memory.unwrap_or(vinex::limits::DEFAULT_MEMORY),
        timeout: cli.timeout,
    });
    let json = cli.json;
    let code = match cli.cmd {
        Cmd::Eval { expr, file } => commands::eval(
            &mut Output::cli(),
            Surface::Cli,
            &expr,
            file.as_deref().map(FileArg::Path),
            json,
        ),
        Cmd::Get { file, names } => commands::get(
            &mut Output::cli(),
            Surface::Cli,
            FileArg::Path(&file),
            &names,
            json,
        ),
        Cmd::Explain { file, name } => commands::explain(
            &mut Output::cli(),
            Surface::Cli,
            FileArg::Path(&file),
            &name,
            json,
        ),
        Cmd::Query { file, query } => commands::query(
            &mut Output::cli(),
            Surface::Cli,
            FileArg::Path(&file),
            &query,
            json,
        ),
        Cmd::Set {
            file,
            assignments,
            get,
            rates,
            write,
            force,
        } => {
            let text = |v: Vec<String>| v.into_iter().map(commands::Assign::Text).collect();
            let (assignments, rates): (Vec<_>, Vec<_>) = (text(assignments), text(rates));
            let args = commands::SetArgs {
                assignments: &assignments,
                get: &get,
                rates: &rates,
                write,
                force,
            };
            commands::set(
                &mut Output::cli(),
                Surface::Cli,
                FileArg::Path(&file),
                &args,
                json,
            )
        }
        Cmd::Add {
            file,
            table,
            cells,
            force,
        } => {
            let cells: Vec<_> = cells.into_iter().map(commands::Assign::Text).collect();
            commands::add(
                &mut Output::cli(),
                Surface::Cli,
                FileArg::Path(&file),
                &table,
                &cells,
                force,
                json,
            )
        }
        Cmd::Delete {
            file,
            rows,
            all,
            force,
        } => commands::delete(
            &mut Output::cli(),
            Surface::Cli,
            FileArg::Path(&file),
            &rows,
            all,
            force,
            json,
        ),
        Cmd::Fmt { files, check } => commands::fmt(
            &mut Output::cli(),
            Surface::Cli,
            &files.iter().map(|f| FileArg::Path(f)).collect::<Vec<_>>(),
            check,
            json,
        ),
        Cmd::Check { files, overrides } => commands::check(
            &mut Output::cli(),
            Surface::Cli,
            &files.iter().map(|f| FileArg::Path(f)).collect::<Vec<_>>(),
            json,
            None,
            overrides,
        ),
        Cmd::Calc { files, check } => commands::check(
            &mut Output::cli(),
            Surface::Cli,
            &files.iter().map(|f| FileArg::Path(f)).collect::<Vec<_>>(),
            json,
            Some(check),
            false,
        ),
        Cmd::Inputs { file } => {
            commands::inputs(&mut Output::cli(), Surface::Cli, FileArg::Path(&file), json)
        }
        Cmd::AgentInstructions => agent_instructions(json),
        Cmd::Mcp { .. } => 2,
    };
    code
}

/// `vinex agent-instructions`: the snippet of SPEC §15.7, as text or as
/// the report's `instructions`.
fn agent_instructions(json: bool) -> u8 {
    let text = vinex::tools::INSTRUCTIONS;
    if json {
        let field = serde_json::Value::from(text).to_string();
        let none: &[serde_json::Value] = &[];
        commands::print_envelope(
            &mut Output::cli(),
            none,
            &[],
            &[("instructions", vec![&field])],
        );
    } else {
        println!("{text}");
    }
    0
}

/// Clap's own errors are `usage` errors (§12.1), followed by its tip and
/// usage lines (in JSON, its message whole and the rest as the hint).
/// `--help` and `--version` print as clap prints them, exit 0; `vinex`
/// alone prints its help, exit 2.
fn clap_error(e: &clap::Error, json: bool) -> u8 {
    use clap::error::ErrorKind;
    if e.exit_code() == 0 {
        let _ = e.print();
        return 0;
    }
    // `vinex` alone (with `--json` it is a missing command, below).
    if e.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
        let _ = e.print();
        return 2;
    }
    let text = e.render().to_string();
    let text = text.strip_prefix("error: ").unwrap_or(&text);
    if !json {
        eprint!("error[usage]: {}", esc_lines(text));
        return 2;
    }
    let mut parts = text.split("\n\n").map(str::trim).filter(|p| !p.is_empty());
    // `…not provided:` then one argument per line.
    let mut lines = parts.next().unwrap_or_default().lines().map(str::trim);
    let mut msg = lines.next().unwrap_or_default().to_string();
    let listed: Vec<&str> = lines.collect();
    if !listed.is_empty() {
        msg.push(' ');
        msg.push_str(&listed.join(", "));
    }
    let hint: Vec<String> = parts
        .filter(|p| !p.starts_with("For more information"))
        .map(|p| {
            p.strip_prefix("tip: ")
                .unwrap_or(p)
                .lines()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let hint = (!hint.is_empty()).then(|| hint.join("; "));
    commands::usage_error(&mut Output::cli(), &msg, hint.as_deref(), true)
}

/// `vinex mcp --root <dir>`: refuses a root SPEC §15.1 refuses (text on
/// stderr, exit 2), else serves stdin and stdout until stdin closes.
fn cmd_mcp(root: Option<&Path>, limits: Limits, max_output: usize) -> u8 {
    let root = match vinex::root::open_root(root) {
        Ok(r) => r,
        Err(r) => {
            let mut text = format!("error[{}]: {}\n", r.code, esc(&r.message));
            if let Some(h) = &r.hint {
                text.push_str(&format!("  hint: {}\n", esc(h)));
            }
            eprint!("{text}");
            return 2;
        }
    };
    eprintln!(
        "vinex mcp: serving {} (vinex {})",
        esc(&root.display()),
        env!("CARGO_PKG_VERSION")
    );
    for note in root.notes() {
        eprintln!("{}", esc(note));
    }
    let config = vinex::mcp::Config {
        root,
        limits,
        max_output,
    };
    vinex::mcp::serve_stdio(vinex::mcp::Server::new(config))
}
