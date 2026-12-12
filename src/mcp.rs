//! `vinex mcp`: the Model Context Protocol server over stdio (SPEC §15,
//! `plans/m5-agents-mcp.md` §2). One JSON-RPC message per line; calls run
//! inline, one at a time, on the thread reading stdin.

use crate::root::Root;
use std::io::{BufRead, Write};

/// A line is read up to this many bytes (without its `\n`); a longer one is
/// discarded as it streams in.
pub const MAX_LINE: usize = 1 << 20;

/// What the server was started with.
pub struct Config {
    pub root: Root,
    /// The limits of each call (`--max-steps`, `--max-memory`, `--timeout`).
    pub limits: crate::limits::Limits,
    /// The most bytes a result's JSON may take.
    pub max_output: usize,
}

/// The protocol state of one connection.
pub struct Server {
    #[allow(dead_code)] // read by the protocol (later in this phase)
    config: Config,
    log: Vec<String>,
}

impl Server {
    pub fn new(config: Config) -> Server {
        Server {
            config,
            log: Vec::new(),
        }
    }

    /// One line (without its `\n`): the response lines to write, in order.
    pub fn handle_line(&mut self, line: &[u8]) -> Vec<String> {
        let _ = line;
        Vec::new()
    }

    /// The answer to a line over [`MAX_LINE`] the reader discarded.
    pub fn line_too_long(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// Lines for stderr since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

/// Serves the lines of `input` (SPEC §15.2): each response is written to
/// `output` as one line and flushed, the log to `log`. `Ok` at the end of
/// the input, and when `output` can't be written (the client closed it).
pub fn serve(
    server: &mut Server,
    input: impl std::io::Read,
    mut output: impl Write,
    mut log: impl Write,
) -> std::io::Result<()> {
    let mut input = std::io::BufReader::new(input);
    let mut line = Vec::new();
    // Whether the line being read is over the limit (and being discarded).
    let mut too_long = false;
    loop {
        // A read error ends the input, as its end does.
        let buf = loop {
            match input.fill_buf() {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break &[][..],
                Ok(b) => break b,
            }
        };
        let eof = buf.is_empty();
        if eof && line.is_empty() && !too_long {
            return Ok(());
        }
        if !eof {
            let (part, used, end) = match buf.iter().position(|&b| b == b'\n') {
                Some(k) => (&buf[..k], k + 1, true),
                None => (buf, buf.len(), false),
            };
            // One byte over: a `\r` before the `\n` isn't part of the line.
            if !too_long && line.len() + part.len() <= MAX_LINE + 1 {
                line.extend_from_slice(part);
            } else {
                too_long = true;
                line = Vec::new();
            }
            input.consume(used);
            if !end {
                continue;
            }
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        let responses = if too_long || line.len() > MAX_LINE {
            server.line_too_long()
        } else if line.iter().all(u8::is_ascii_whitespace) {
            Vec::new()
        } else {
            server.handle_line(&line)
        };
        line.clear();
        too_long = false;
        for l in server.take_log() {
            let _ = writeln!(log, "{l}");
        }
        for r in responses {
            if writeln!(output, "{r}")
                .and_then(|_| output.flush())
                .is_err()
            {
                return Ok(());
            }
        }
        if eof {
            return Ok(());
        }
    }
}

/// `vinex mcp`: serves stdin and stdout, logs to stderr; the exit code.
pub fn serve_stdio(mut server: Server) -> u8 {
    let stdout = std::io::stdout().lock();
    let _ = serve(
        &mut server,
        std::io::stdin().lock(),
        stdout,
        std::io::stderr(),
    );
    0
}
