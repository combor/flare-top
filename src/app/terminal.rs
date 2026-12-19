//! The terminal: entering and leaving full-screen mode, one write per frame,
//! the panic hook, and the input and signal threads.
//!
//! The terminal is restored exactly once, by whichever path gets there first:
//! `Screen`'s `Drop`, the panic hook, or normal exit.

use std::{
    fs::File,
    io::{self, Write},
    mem::ManuallyDrop,
    os::fd::AsFd,
    panic::{self, PanicHookInfo},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    thread::{self, ThreadId},
};

use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    crossterm::{
        event::{self, Event, KeyEventKind},
        terminal as raw,
    },
};
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM},
    iterator::Signals,
};

use super::Msg;

/// Starts a synchronized update (DEC private mode 2026).
const SYNC_BEGIN: &[u8] = b"\x1b[?2026h";
/// Ends a synchronized update.
const SYNC_END: &[u8] = b"\x1b[?2026l";
/// Enter the alternate screen, hide the cursor and clear the screen. Clearing
/// here, not with `Terminal::clear`, avoids its cursor-position query, which
/// blocks for 2 s on a terminal that does not answer.
const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[2J";
/// End any synchronized update, leave the alternate screen, show the cursor,
/// reset attributes. Raw mode is disabled after these bytes are written.
pub const RESTORE: &[u8] = b"\x1b[?2026l\x1b[?1049l\x1b[?25h\x1b[0m";

/// Set while the terminal is in full-screen mode; `restore` clears it.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The thread that owns the terminal; a panic there restores and exits.
static UI_THREAD: OnceLock<ThreadId> = OnceLock::new();
/// The last panic on another thread, for the hint bar.
static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

/// Collects everything written for one frame and sends it with a single
/// `write_all` on `flush`, inside a synchronized update, so the terminal never
/// shows half a frame.
pub struct FrameWriter<W: Write> {
    out: W,
    frame: Vec<u8>,
}

impl<W: Write> FrameWriter<W> {
    /// Wraps `out`; the frame buffer starts at 64 KiB and grows as needed.
    pub fn new(out: W) -> FrameWriter<W> {
        FrameWriter {
            out,
            frame: Vec::with_capacity(64 * 1024),
        }
    }

    /// The wrapped writer.
    pub fn get_ref(&self) -> &W {
        &self.out
    }
}

impl<W: Write> Write for FrameWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        if self.frame.is_empty() {
            self.frame.extend_from_slice(SYNC_BEGIN);
        }
        self.frame.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.frame.is_empty() {
            self.frame.extend_from_slice(SYNC_END);
            let sent = self.out.write_all(&self.frame);
            self.frame.clear();
            sent?;
        }
        self.out.flush()
    }
}

type Backend = CrosstermBackend<FrameWriter<File>>;

/// The full-screen terminal. Dropping it restores the terminal.
pub struct Screen {
    // ratatui's own `Drop` writes a show-cursor sequence, which would land after
    // the alternate screen is left; `restore` does that job instead.
    terminal: ManuallyDrop<Terminal<Backend>>,
}

impl Screen {
    /// Enters raw mode and the alternate screen, cleared. On failure the
    /// terminal is restored before the error is returned.
    pub fn enter() -> io::Result<Screen> {
        // A duplicate of stdout's descriptor, unbuffered: stdout's own line
        // buffering could split a frame into several writes.
        let out = File::from(io::stdout().as_fd().try_clone_to_owned()?);
        raw::enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        Self::start(out).inspect_err(|_| restore())
    }

    fn start(out: File) -> io::Result<Screen> {
        let mut writer = FrameWriter::new(out);
        writer.write_all(ENTER)?;
        writer.flush()?;
        let terminal = Terminal::new(CrosstermBackend::new(writer))?;
        Ok(Screen {
            terminal: ManuallyDrop::new(terminal),
        })
    }

    /// Draws one frame: ratatui sends only the cells that changed, as one write.
    pub fn draw(&mut self, render: impl FnOnce(&mut Frame)) -> io::Result<()> {
        self.terminal.draw(render).map(|_| ())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        restore();
    }
}

/// Puts the terminal back if it is in full-screen mode; later calls do nothing.
pub fn restore() {
    if ACTIVE.swap(false, Ordering::SeqCst) {
        let mut out = io::stdout();
        let _ = out.write_all(RESTORE);
        let _ = out.flush();
        let _ = raw::disable_raw_mode();
    }
}

/// Installs the panic hook; call it on the UI thread before `Screen::enter`.
///
/// A panic on the UI thread, or while the terminal is not in full-screen mode,
/// restores the terminal and then runs the default hook, which prints the
/// message. A panic on any other thread while the screen is up is kept for the
/// hint bar instead: the default hook would print onto the live screen.
pub fn install_panic_hook() {
    let _ = UI_THREAD.set(thread::current().id());
    let default = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let on_ui_thread = UI_THREAD.get() == Some(&thread::current().id());
        if on_ui_thread || !ACTIVE.load(Ordering::SeqCst) {
            restore();
            default(info);
        } else if let Ok(mut last) = LAST_PANIC.lock() {
            let name = thread::current().name().unwrap_or("a thread").to_owned();
            *last = Some(format!("{name} panicked: {}", panic_message(info)));
        }
    }));
}

/// The last panic on a thread other than the UI thread, if any.
pub fn last_panic() -> Option<String> {
    LAST_PANIC.lock().ok().and_then(|last| last.clone())
}

fn panic_message(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".to_owned())
}

/// Starts the thread that turns key presses and resizes into messages. It ends
/// when the receiver is gone; if input fails it asks the app to quit.
pub fn spawn_input(tx: SyncSender<Msg>) -> io::Result<()> {
    thread::Builder::new()
        .name("input".to_owned())
        .spawn(move || {
            loop {
                let msg = match event::read() {
                    Ok(Event::Key(key)) if key.kind != KeyEventKind::Release => Msg::Key(key),
                    Ok(Event::Resize(width, height)) => Msg::Resize(width, height),
                    Ok(_) => continue,
                    Err(_) => {
                        let _ = tx.send(Msg::Quit);
                        return;
                    }
                };
                if tx.send(msg).is_err() {
                    return;
                }
            }
        })?;
    Ok(())
}

/// Starts the thread that turns SIGTERM, SIGHUP and SIGINT into `Msg::Quit`.
pub fn spawn_signals(tx: SyncSender<Msg>) -> io::Result<()> {
    let mut signals = Signals::new([SIGTERM, SIGHUP, SIGINT])?;
    thread::Builder::new()
        .name("signals".to_owned())
        .spawn(move || {
            for _ in signals.forever() {
                if tx.send(Msg::Quit).is_err() {
                    return;
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records each `write` call separately.
    #[derive(Default)]
    struct Calls(Vec<Vec<u8>>);

    impl Write for Calls {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.0.push(data.to_vec());
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_frame_is_one_write_inside_a_synchronized_update() {
        let mut writer = FrameWriter::new(Calls::default());
        writer.write_all(b"\x1b[1;1Hab").unwrap();
        writer.write_all(b"\x1b[2;1Hcd").unwrap();
        assert!(
            writer.get_ref().0.is_empty(),
            "nothing is sent before flush"
        );
        writer.flush().unwrap();
        assert_eq!(
            writer.get_ref().0,
            vec![b"\x1b[?2026h\x1b[1;1Hab\x1b[2;1Hcd\x1b[?2026l".to_vec()]
        );
    }

    #[test]
    fn an_empty_flush_sends_nothing() {
        let mut writer = FrameWriter::new(Calls::default());
        writer.flush().unwrap();
        writer.write_all(b"").unwrap();
        writer.flush().unwrap();
        assert!(writer.get_ref().0.is_empty());
    }

    #[test]
    fn each_flush_is_its_own_frame() {
        let mut writer = FrameWriter::new(Calls::default());
        for text in [b"one".as_slice(), b"two"] {
            writer.write_all(text).unwrap();
            writer.flush().unwrap();
        }
        let calls = &writer.get_ref().0;
        assert_eq!(calls.len(), 2);
        assert!(
            calls
                .iter()
                .all(|c| c.starts_with(SYNC_BEGIN) && c.ends_with(SYNC_END))
        );
    }
}
