use crate::{
    app::{App, Mode},
    args::Command,
    event::EventHandler,
};
use arboard::Clipboard;
use color_eyre::Result;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io::{Stdout, stdout};

/// The text-based user interface.
#[derive(Debug)]
pub struct Tui {
    /// The terminal.
    terminal: Terminal<CrosstermBackend<Stdout>>,
    /// The application state.
    app: App,
    /// The event handler.
    event_handler: Option<EventHandler>,
}

impl Tui {
    /// Create a new [`Tui`] from the command.
    pub fn new(cmd: Command) -> Result<Self> {
        let backend = CrosstermBackend::new(stdout());
        let terminal = Terminal::new(backend)?;

        let app = match cmd {
            Command::New(args) => App::new(*args)?,
            Command::Load(args) => App::load(args)?,
        };

        let mut tui = Self {
            terminal,
            app,
            event_handler: None,
        };

        tui.init()?;

        Ok(tui)
    }

    /// Initialize the terminal.
    fn init(&mut self) -> Result<()> {
        enable_raw_mode()?;
        crossterm::execute!(
            self.terminal.backend_mut(),
            EnterAlternateScreen,
            EnableMouseCapture,
            EnableBracketedPaste
        )?;
        self.terminal.clear()?;
        self.terminal.hide_cursor()?;

        self.sync_terminal_area()?;
        self.draw()?;
        self.event_handler = Some(EventHandler::new());
        Ok(())
    }

    /// Cleanup the terminal.
    fn cleanup(&mut self) -> Result<()> {
        disable_raw_mode()?;
        crossterm::execute!(
            self.terminal.backend_mut(),
            DisableBracketedPaste,
            DisableMouseCapture,
            LeaveAlternateScreen
        )?;
        self.terminal.show_cursor()?;
        Ok(())
    }

    /// Draw the text-based user interface.
    fn draw(&mut self) -> Result<()> {
        self.terminal.draw(|f| self.app.render(f))?;
        Ok(())
    }

    /// Synchronize the app's transient UI state with the current terminal size.
    fn sync_terminal_area(&mut self) -> Result<()> {
        self.app.sync_terminal_area(self.terminal.size()?.into());
        Ok(())
    }

    /// Exit the text-based user interface.
    fn exit(&mut self) -> Result<()> {
        self.cleanup()?;
        self.app.print_solution();
        self.app.save()?;
        Ok(())
    }

    /// The main loop.
    pub fn run(&mut self) -> Result<()> {
        while !self.app.should_quit {
            self.sync_terminal_area()?;

            // If the application is running, do not block on the event handler.
            if self.app.mode == Mode::Running {
                self.app.step();
                if let Some(event) = self
                    .event_handler
                    .as_ref()
                    .expect("event handler must be initialized before run")
                    .try_recv()?
                {
                    self.app.update(event);
                }
            } else {
                let event = self
                    .event_handler
                    .as_ref()
                    .expect("event handler must be initialized before run")
                    .recv()?;
                self.app.update(event);
            }

            if self.app.should_copy {
                self.app.should_copy = false;
                let rle = self.app.current_rle();
                if let Ok(mut cb) = Clipboard::new() {
                    let _ = cb.set_text(&rle);
                }
            }

            if self.app.should_copy_apgcode {
                self.app.should_copy_apgcode = false;
                if let Some(apgcode) = self.app.current_apgcode() {
                    if let Ok(mut cb) = Clipboard::new() {
                        let _ = cb.set_text(&apgcode);
                    }
                } else {
                    self.app.error_message = Some("apgcode requires a two-state rule".to_string());
                }
            }

            self.draw()?;
        }

        Ok(())
    }
}

impl Drop for Tui {
    fn drop(&mut self) {
        self.exit().ok();
    }
}
