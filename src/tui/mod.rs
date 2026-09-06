use anyhow::Result;
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::DefaultTerminal;
use std::time::Duration;

pub mod app;
pub mod events;
pub mod ui;

use app::App;
use events::handle_key_events;
use ui::ui;

pub fn run(path: String) -> Result<()> {
    install_panic_hook();
    let mut app = App::new(path)?;
    ratatui::run(|terminal| run_app(terminal, &mut app))
}

fn install_panic_hook() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic_info| {
            ratatui::restore();
            default_hook(panic_info);
        }));
    });
}

fn run_app(terminal: &mut DefaultTerminal, app: &mut App) -> Result<()> {
    while !app.should_quit {
        terminal.draw(|f| ui(f, app))?;

        if event::poll(Duration::from_millis(50))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            handle_key_events(key, app);
        }
    }
    Ok(())
}
