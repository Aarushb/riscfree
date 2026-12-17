// Copyright (c) 2026 Aarush Bhat
// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//! The interactive debugger: a line-based REPL over one loaded machine.
//!
//! Deliberately plain stdin/stdout. Console text is what screen readers read
//! natively and perfectly, so this loop never redraws, never overwrites a
//! line, uses no terminal control codes, and prints only what changed, which
//! is the same principle the narration crate encodes for the GUI. Command
//! text is shared with the GUI's vocabulary: step, run, backstep,
//! breakpoints, so the mental model transfers between the two front-ends.

use narration::Verbosity;
use rvasm::Program;
use rvm::Machine;
use std::io::{BufRead, Write};

/// One parsed REPL command. `Rerun`-safe: an empty line repeats the last
/// non-empty command, which makes Enter the step key, the rars_access
/// convention.
#[derive(Debug, Clone, PartialEq)]
enum Command {
    Step,
    Run,
    Back,
    Reset,
    Break(String),
    Unbreak(String),
    Breaks,
    Watch(String),
    Unwatch(String),
    Watches,
    Regs,
    Reg(String),
    Mem { addr: u32, len: u32 },
    Pc,
    Disasm(usize),
    Help,
    Quit,
}

fn parse(line: &str) -> Result<Option<Command>, String> {
    let mut parts = line.split_whitespace();
    let word = parts.next().unwrap_or("");
    let arg = parts.next();
    let extra = parts.next();
    let cmd = match word {
        "" => return Ok(None),
        "step" | "s" => Command::Step,
        "run" | "r" => Command::Run,
        "back" | "b" => Command::Back,
        "reset" => Command::Reset,
        "break" => Command::Break(
            arg.ok_or("break needs a line number, address, or label".to_string())?
                .to_string(),
        ),
        "unbreak" => Command::Unbreak(
            arg.ok_or("unbreak needs a line number, address, or label".to_string())?
                .to_string(),
        ),
        "breaks" => Command::Breaks,
        "watch" => Command::Watch(
            arg.ok_or("watch needs a hexadecimal address".to_string())?
                .to_string(),
        ),
        "unwatch" => Command::Unwatch(
            arg.ok_or("unwatch needs a watchpoint id".to_string())?
                .to_string(),
        ),
        "watches" => Command::Watches,
        "regs" => Command::Regs,
        "reg" => Command::Reg(
            arg.ok_or("reg needs a register name or number".to_string())?
                .to_string(),
        ),
        "mem" => {
            let addr = arg.ok_or("mem needs a hexadecimal address".to_string())?;
            let addr = parse_hex(addr).ok_or(format!("'{addr}' is not a hexadecimal address"))?;
            let len = match extra {
                Some(n) => n
                    .parse::<u32>()
                    .map_err(|_| format!("'{n}' is not a byte count"))?,
                None => 128,
            };
            Command::Mem { addr, len }
        }
        "pc" => Command::Pc,
        "disasm" => Command::Disasm(match arg {
            Some(n) => n
                .parse::<usize>()
                .map_err(|_| format!("'{n}' is not a count"))?,
            None => 10,
        }),
        "help" | "h" | "?" => Command::Help,
        "quit" | "q" | "exit" => Command::Quit,
        other => return Err(format!("unknown command '{other}' (try help)")),
    };
    Ok(Some(cmd))
}

/// Accepts "1a00", "0x1a00"; hexadecimal by convention everywhere.
fn parse_hex(s: &str) -> Option<u32> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(t, 16).ok()
}

/// A line number ("10"), hex address ("0x400024"), or label ("loop").
/// Bare decimals mean source lines: that is what course users think in.
/// Hexadecimal addresses are written with an explicit 0x.
fn resolve_where(program: &Program, s: &str) -> Option<(u32, String)> {
    if s.starts_with("0x") || s.starts_with("0X") {
        if let Some(addr) = parse_hex(s) {
            return Some((addr, format!("0x{addr:08x}")));
        }
        return None;
    }
    if let Ok(line) = s.parse::<u32>() {
        // Snap forward: a breakpoint on a comment, directive, or bare label
        // line lands on the first instruction at or after it, the same
        // convention every line debugger uses. The announcement names the
        // line the instruction really sits on.
        if let Some(st) = program.statements.iter().find(|st| st.source.line >= line) {
            return Some((st.addr, format!("line {}", st.source.line)));
        }
        return None;
    }
    program
        .symbols
        .get(s)
        .map(|sym| (sym.addr, format!("label {s}")))
}

const HELP: &str = "\
commands (full word or short alias; empty line repeats the last one):
  step | s                  execute one instruction and say what changed
  run | r                   run until a halt, breakpoint, or watchpoint
  back | b                  undo one instruction
  reset                     reset the machine to its initial state
  break WHERE               set a breakpoint (line, 0x address, or label;
                            a line lands on the first instruction at or
                            after it)
  unbreak WHERE             clear one
  breaks                    list breakpoints
  watch ADDR                pause when that address is written
  unwatch ID                remove watchpoint ID (see watches)
  watches                   list watchpoints
  regs                      print the non-zero registers
  reg NAME                  print one register (a0, x10, sp, ...)
  mem ADDR [BYTES]          dump memory as hex and ASCII (default 128 bytes)
  pc                        print the program counter and current instruction
  disasm [COUNT]            list the next instructions (default 10)
  help                      this list
  quit | q                  leave the debugger";

/// Runs the debugger loop. Returns when the user quits. Program console
/// output does not come through `out`: the machine's host writes it to the
/// real stdout as it is produced, interleaved with these announcements.
trait LineSource {
    /// Returns None on end of input. The prompt is written by the source:
    /// rustyline renders it itself, piped mode prints it plain.
    fn read(&mut self, prompt: &str, out: &mut dyn Write) -> std::io::Result<Option<String>>;
}

struct Piped<'a> {
    input: &'a mut dyn BufRead,
}

impl LineSource for Piped<'_> {
    fn read(&mut self, prompt: &str, out: &mut dyn Write) -> std::io::Result<Option<String>> {
        write!(out, "{prompt}")?;
        out.flush()?;
        let mut line = String::new();
        if self.input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        Ok(Some(line))
    }
}

/// Real-terminal input: rustyline gives up-arrow history and line editing.
struct TtyInput {
    editor: rustyline::DefaultEditor,
}

impl TtyInput {
    fn new() -> std::io::Result<Self> {
        let editor = rustyline::DefaultEditor::new()
            .map_err(|e| std::io::Error::other(format!("terminal input: {e}")))?;
        Ok(TtyInput { editor })
    }
}

impl LineSource for TtyInput {
    fn read(&mut self, prompt: &str, _out: &mut dyn Write) -> std::io::Result<Option<String>> {
        match self.editor.readline(prompt) {
            Ok(line) => {
                let _ = self.editor.add_history_entry(line.trim());
                Ok(Some(line))
            }
            Err(rustyline::error::ReadlineError::Interrupted)
            | Err(rustyline::error::ReadlineError::Eof) => Ok(None),
            Err(e) => Err(std::io::Error::other(format!("terminal input: {e}"))),
        }
    }
}

/// Runs the debugger loop with piped input (tests, scripting): plain cooked
/// reads, zero terminal control codes.
pub fn run_repl(
    m: &mut Machine,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    let mut source = Piped { input };
    run_loop(m, &mut source, out)
}

/// The tty entrypoint: up-arrow history and line editing.
pub fn run_repl_tty(m: &mut Machine) -> std::io::Result<()> {
    let mut source = TtyInput::new()?;
    let mut out = std::io::stdout();
    run_loop(m, &mut source, &mut out)
}

fn run_loop(
    m: &mut Machine,
    source: &mut dyn LineSource,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    let mut last: Option<Command> = None;
    // Breakpoint addresses are tracked REPL-side; the machine only stores
    // the set and has no listing API.
    let mut breaks: Vec<u32> = Vec::new();
    writeln!(
        out,
        "Interactive debugger. Enter steps; help lists commands."
    )?;
    loop {
        let Some(line) = source.read("riscfree> ", out)? else {
            writeln!(out, " quit")?;
            return Ok(());
        };
        let line = line.trim();
        let cmd = if line.is_empty() {
            match last.clone() {
                Some(c) => c,
                None => continue,
            }
        } else {
            match parse(line) {
                Ok(Some(c)) => c,
                Ok(None) => continue,
                Err(e) => {
                    writeln!(out, "{e}")?;
                    continue;
                }
            }
        };
        let again = line.is_empty();
        if matches!(cmd, Command::Quit) {
            return Ok(());
        }
        last = if again { last } else { Some(cmd.clone()) };
        execute(&cmd, m, &mut breaks, out)?;
        out.flush()?;
    }
}

fn execute(
    cmd: &Command,
    m: &mut Machine,
    breaks: &mut Vec<u32>,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    match cmd {
        Command::Step => {
            if matches!(
                m.halt_reason(),
                Some(
                    rvm::Halt::Exit { .. }
                        | rvm::Halt::DroppedOff
                        | rvm::Halt::Error { .. }
                        | rvm::Halt::Limit
                )
            ) {
                writeln!(out, "The program has exited; reset to run again.")?;
                return Ok(());
            }
            let before = m.pc();
            let stmt = m
                .program()
                .statement_at(before)
                .map(|s| (s.basic_text.to_string(), s.source.line));
            let outcome = m.step();
            if outcome.executed {
                let (text, _) = stmt.unwrap_or(("<unknown>".into(), 0));
                let line = m
                    .program()
                    .statement_at(before)
                    .map(|s| s.source.line)
                    .unwrap_or(0);
                let _ = line;
                writeln!(
                    out,
                    "{}",
                    narration::step_done(Verbosity::Brief, &text, &outcome.changes)
                        .unwrap_or_default()
                )?;
            } else {
                writeln!(out, "Nothing executed (the program is not running).")?;
            }
            print_halts(m, &outcome.events, out)?;
        }
        Command::Run => {
            // A debugger pause continues past the same spot once (the GUI's
            // F5 behavior); a finished program needs reset first.
            match m.halt_reason() {
                None => {}
                Some(
                    rvm::Halt::Breakpoint
                    | rvm::Halt::Ebreak
                    | rvm::Halt::Watchpoint { .. }
                    | rvm::Halt::Memcheck { .. }
                    | rvm::Halt::CallingConvention { .. },
                ) => m.continue_after_stop(),
                Some(_) => {
                    writeln!(out, "The program has finished; reset to run again.")?;
                    return Ok(());
                }
            }
            let events = m.run(None);
            print_halts(m, &events, out)?;
        }
        Command::Back => {
            let pc_after = m.pc();
            if m.backstep() {
                let text = m
                    .program()
                    .statement_at(m.pc())
                    .map(|s| s.basic_text.to_string())
                    .unwrap_or_else(|| "<unknown>".into());
                let _ = pc_after;
                writeln!(
                    out,
                    "{}",
                    narration::backstep_done(Verbosity::Brief, &text, &[]).unwrap_or_default()
                )?;
            } else {
                writeln!(out, "Nothing to undo.")?;
            }
        }
        Command::Reset => {
            m.reset();
            breaks.clear();
            writeln!(out, "Program reset. Breakpoints cleared.")?;
        }
        Command::Break(where_) => match resolve_where(m.program(), where_) {
            Some((addr, desc)) => {
                m.set_breakpoint(addr, true);
                breaks.push(addr);
                writeln!(out, "Breakpoint on at {desc} (0x{addr:08x}).")?;
                if addr < m.pc() {
                    writeln!(
                        out,
                        "The pc is already past it (0x{:08x}); reset to run from the top.",
                        m.pc()
                    )?;
                }
            }
            None => writeln!(out, "No line, address, or label matches '{where_}'.")?,
        },
        Command::Unbreak(where_) => match resolve_where(m.program(), where_) {
            Some((addr, desc)) => {
                m.set_breakpoint(addr, false);
                breaks.retain(|b| *b != addr);
                writeln!(out, "Breakpoint off at {desc} (0x{addr:08x}).")?;
            }
            None => writeln!(out, "No line, address, or label matches '{where_}'.")?,
        },
        Command::Breaks => {
            if breaks.is_empty() {
                writeln!(out, "No breakpoints set.")?;
            }
            for addr in breaks.iter() {
                let where_ = describe_addr(m, *addr);
                writeln!(out, "0x{addr:08x}  {where_}")?;
            }
        }
        Command::Watch(arg) => {
            let Some(addr) = parse_hex(arg) else {
                writeln!(out, "'{arg}' is not a hexadecimal address.")?;
                return Ok(());
            };
            let id = m.add_mem_watchpoint(addr, 4, false, true);
            writeln!(out, "Watchpoint {id} on writes at 0x{addr:08x}.")?;
        }
        Command::Unwatch(arg) => match arg.trim().parse::<u32>() {
            Ok(id) => {
                if m.remove_watchpoint(id) {
                    writeln!(out, "Watchpoint {id} removed.")?;
                } else {
                    writeln!(out, "No watchpoint {id}.")?;
                }
            }
            Err(_) => writeln!(out, "'{arg}' is not a watchpoint id (see watches).")?,
        },
        Command::Watches => {
            let watches = m.watchpoints();
            if watches.is_empty() {
                writeln!(out, "No watchpoints set.")?;
            }
            for (id, spec) in watches {
                writeln!(out, "{id}: {}", describe_spec(spec))?;
            }
        }
        Command::Regs => {
            for idx in 0..32 {
                let v = m.reg(idx);
                if v != 0 {
                    writeln!(
                        out,
                        "x{:<2} ({}) = {} (0x{:016x})",
                        idx,
                        narration::register_name(idx),
                        v as i64,
                        v
                    )?;
                }
            }
        }
        Command::Reg(name) => match resolve_reg(name) {
            Some(idx) => {
                let v = m.reg(idx);
                writeln!(
                    out,
                    "x{idx:<2} ({}) = {} (0x{:016x})",
                    narration::register_name(idx),
                    v as i64,
                    v
                )?;
            }
            None => writeln!(out, "No register named '{name}'.")?,
        },
        Command::Mem { addr, len } => {
            let len = (*len).clamp(1, 4096);
            let mut buf = vec![0u8; len as usize];
            if let Err(e) = m.peek_bytes(*addr, &mut buf) {
                writeln!(out, "Cannot read 0x{addr:08x}: {e}.")?;
                return Ok(());
            }
            for (chunk, offset) in buf.chunks(16).zip((0u32..).step_by(16)) {
                let hex: String = chunk.iter().map(|b| format!("{b:02x} ")).collect();
                let ascii: String = chunk
                    .iter()
                    .map(|b| {
                        if b.is_ascii_graphic() || *b == b' ' {
                            *b as char
                        } else {
                            '.'
                        }
                    })
                    .collect();
                writeln!(
                    out,
                    "0x{:08x}  {:<48} {}",
                    addr + offset,
                    hex.trim_end(),
                    ascii
                )?;
            }
        }
        Command::Pc => {
            let pc = m.pc();
            let where_ = describe_addr(m, pc);
            writeln!(out, "pc 0x{pc:08x}  {where_}  {} executed", m.instret())?;
        }
        Command::Disasm(count) => {
            let count = *count;
            let lines: Vec<String> = m
                .program()
                .statements
                .iter()
                .skip_while(|st| st.addr < m.pc())
                .take(count)
                .map(|st| format!("0x{:08x}  {}", st.addr, st.basic_text))
                .collect();
            if lines.is_empty() {
                writeln!(out, "pc is past the last instruction.")?;
            }
            for l in lines {
                writeln!(out, "{l}")?;
            }
        }
        Command::Help => writeln!(out, "{HELP}")?,
        Command::Quit => unreachable!("handled by the caller"),
    }
    Ok(())
}

fn describe_addr(m: &Machine, addr: u32) -> String {
    let label = m.program().symbols.name_at(addr);
    let line = m.program().statement_at(addr).map(|s| s.source.line);
    match (label, line) {
        (Some(l), Some(n)) => format!("{l}, line {n}"),
        (Some(l), None) => l.to_string(),
        (None, Some(n)) => format!("line {n}"),
        (None, None) => String::new(),
    }
}

fn describe_spec(spec: rvm::WatchSpec) -> String {
    match spec {
        rvm::WatchSpec::Mem {
            addr,
            len,
            on_read,
            on_write,
        } => {
            let direction: &str = match (on_read, on_write) {
                (true, true) => "reads and writes",
                (true, false) => "reads",
                (false, true) => "writes",
                _ => "accesses",
            };
            format!("memory 0x{addr:08x} ({len} bytes) on {direction}")
        }
        rvm::WatchSpec::Reg { index } => {
            format!("register x{} ({})", index, narration::register_name(index))
        }
    }
}

fn resolve_reg(name: &str) -> Option<usize> {
    if let Some(t) = name.strip_prefix('x') {
        return t.parse::<usize>().ok().filter(|i| *i < 32);
    }
    (0..32).find(|i| narration::register_name(*i) == name)
}

fn print_halts(m: &Machine, events: &[rvm::Event], out: &mut dyn Write) -> std::io::Result<()> {
    for e in events {
        if let rvm::Event::Halted(halt) = e {
            let location = m
                .program()
                .statement_at(m.pc())
                .map(|s| format!("line {}", s.source.line));
            writeln!(
                out,
                "{}",
                narration::halted(Verbosity::Brief, halt, m.instret(), location.as_deref())
                    .unwrap_or_default()
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvm::StdHost;

    fn machine_for(src: &str) -> Machine {
        let files = vec![rvasm::InputFile {
            name: "t.s".into(),
            source: src.into(),
        }];
        let r = rvasm::assemble(&files, &rvasm::AsmConfig::default());
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        Machine::new(
            r.program.unwrap(),
            Box::new(StdHost::default()),
            rvm::MachineConfig::default(),
        )
    }

    fn scripted(m: &mut Machine, input: &str) -> String {
        let mut in_buf = input.as_bytes();
        let mut out_buf: Vec<u8> = Vec::new();
        run_repl(m, &mut in_buf, &mut out_buf).unwrap();
        String::from_utf8(out_buf).unwrap()
    }

    #[test]
    fn parse_aliases_and_arguments() {
        assert_eq!(parse("s").unwrap(), Some(Command::Step));
        assert_eq!(parse("run").unwrap(), Some(Command::Run));
        assert_eq!(parse("").unwrap(), None);
        assert_eq!(
            parse("mem 10010000 64").unwrap(),
            Some(Command::Mem {
                addr: 0x1001_0000,
                len: 64
            })
        );
        assert_eq!(
            parse("break 10").unwrap(),
            Some(Command::Break("10".into()))
        );
        assert!(parse("frobnicate").unwrap_err().contains("unknown command"));
        assert!(parse("break").unwrap_err().contains("needs a"));
    }

    #[test]
    fn resolve_where_covers_line_address_and_label() {
        let m = machine_for("loop:\n    j loop\n");
        // The machine owns the program; resolve through a borrowed handle.
        let program = m.program();
        // Line 2 holds the only statement; line 1 is the bare label.
        assert_eq!(
            resolve_where(program, "2").map(|(a, _)| a),
            Some(program.text_base)
        );
        assert_eq!(
            resolve_where(program, "loop").map(|(a, _)| a),
            Some(program.text_base)
        );
        assert_eq!(
            resolve_where(program, "0x40"),
            Some((0x40, "0x00000040".into()))
        );
        assert_eq!(resolve_where(program, "99"), None);
    }

    #[test]
    fn steps_then_repeats_then_reports_halt() {
        let mut m = machine_for("addi a0, zero, 5\naddi a0, a0, 2\nli a7, 10\necall\n");
        let out = scripted(&mut m, "step\n\nregs\nrun\nquit\n");
        assert!(out.contains("addi a0, zero, 5. a0 is 5"), "{out}");
        // The empty line repeated step: a0 advanced 5 -> 7.
        assert!(out.contains("a0 is 7"), "{out}");
        assert!(out.contains("Program finished"), "{out}");
        // The halt announcement counts the two earlier steps too.
        assert!(out.contains("3 instructions executed"), "{out}");
    }

    #[test]
    fn breakpoint_stops_a_run() {
        let mut m =
            machine_for("addi a0, zero, 1\naddi a0, a0, 1\naddi a0, a0, 1\nli a7, 10\necall\n");
        let out = scripted(&mut m, "break 3\nrun\nregs\nquit\n");
        assert!(out.contains("Breakpoint on at line 3"), "{out}");
        assert!(out.contains("Stopped at breakpoint"), "{out}");
        // a0 executed exactly two increments before the stop.
        assert!(out.contains("= 2 ("), "{out}");
    }

    #[test]
    fn break_by_line_snaps_past_directives_and_comments() {
        // Line 5 is ".globl main"; line 6 is the bare label "main:"; the
        // first instruction is on line 7. A breakpoint on any of those
        // lines lands on that instruction.
        let mut m = machine_for(
            "# comment
# another
# third
.text
.globl main
main:
    li a0, 5
    li a7, 10
    ecall
",
        );
        let out = scripted(
            &mut m,
            "break 5
run
quit
",
        );
        assert!(out.contains("Breakpoint on at line 7"), "{out}");
        assert!(out.contains("Stopped at breakpoint, line 7"), "{out}");
        // Beyond the last instruction there is nothing to snap to.
        let out = scripted(
            &mut m,
            "break 99
quit
",
        );
        assert!(
            out.contains("No line, address, or label matches '99'"),
            "{out}"
        );
    }

    #[test]
    fn run_at_a_breakpoint_continues_past_it() {
        // The GUI's F5 behavior: a debugger pause continues, a finished
        // program refuses.
        let mut m = machine_for(
            "addi a0, zero, 1
addi a0, a0, 1
addi a0, a0, 1
li a7, 10
ecall
",
        );
        let out = scripted(
            &mut m,
            "break 3
run
run
regs
quit
",
        );
        assert!(out.contains("Stopped at breakpoint, line 3"), "{out}");
        // The second run continued past the same breakpoint and finished.
        assert!(out.contains("Program finished"), "{out}");
        assert!(out.contains("= 3 ("), "{out}");
    }

    #[test]
    fn backstep_announces_the_undo() {
        let mut m = machine_for("addi a0, zero, 5\nli a7, 10\necall\n");
        let out = scripted(&mut m, "step\nback\nquit\n");
        assert!(out.contains("Backstepped."), "{out}");
    }

    #[test]
    fn mem_and_pc_read_back() {
        let mut m = machine_for("li t0, 0x1234\nsw t0, 0(sp)\nli a7, 10\necall\n");
        let out = scripted(&mut m, "pc\ndisasm 2\nquit\n");
        assert!(out.contains("pc 0x"), "{out}");
        assert!(out.contains("line 1"), "{out}");
        assert!(out.contains("0x00400000"), "{out}");
    }
}
