mod process;

use std::io;
use std::time::{Duration, Instant};

use color_eyre::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState},
};

use process::{ClaudeInstance, InstanceStatus};

struct App {
    instances: Vec<ClaudeInstance>,
    table_state: TableState,
    last_refresh: Instant,
    should_quit: bool,
}

impl App {
    fn new() -> Self {
        let instances = process::discover_instances();
        let mut table_state = TableState::default();
        if !instances.is_empty() {
            table_state.select(Some(0));
        }

        Self {
            instances,
            table_state,
            last_refresh: Instant::now(),
            should_quit: false,
        }
    }

    fn refresh(&mut self) {
        let selected = self.table_state.selected();
        self.instances = process::discover_instances();
        self.last_refresh = Instant::now();

        // Preserve selection if possible
        if let Some(idx) = selected {
            if idx < self.instances.len() {
                self.table_state.select(Some(idx));
            } else if !self.instances.is_empty() {
                self.table_state.select(Some(self.instances.len() - 1));
            } else {
                self.table_state.select(None);
            }
        }
    }

    fn next(&mut self) {
        if self.instances.is_empty() {
            return;
        }
        let i = match self.table_state.selected() {
            Some(i) => (i + 1) % self.instances.len(),
            None => 0,
        };
        self.table_state.select(Some(i));
    }

    fn previous(&mut self) {
        if self.instances.is_empty() {
            return;
        }
        let i = match self.table_state.selected() {
            Some(i) => {
                if i == 0 {
                    self.instances.len() - 1
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.table_state.select(Some(i));
    }
}

fn main() -> Result<()> {
    color_eyre::install()?;

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Run app
    let mut app = App::new();
    let result = run_app(&mut terminal, &mut app);

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

fn run_app<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> Result<()> {
    let refresh_interval = Duration::from_secs(2);

    loop {
        terminal.draw(|f| ui(f, app))?;

        // Auto-refresh every 2 seconds
        if app.last_refresh.elapsed() >= refresh_interval {
            app.refresh();
        }

        // Poll for events with timeout
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => app.should_quit = true,
                        KeyCode::Char('r') => app.refresh(),
                        KeyCode::Down | KeyCode::Char('j') => app.next(),
                        KeyCode::Up | KeyCode::Char('k') => app.previous(),
                        _ => {}
                    }
                }
            }
        }

        if app.should_quit {
            return Ok(());
        }
    }
}

fn ui(frame: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Title
            Constraint::Min(10),   // Table
            Constraint::Length(3), // Status bar
        ])
        .split(frame.area());

    // Title
    let title = Paragraph::new(" 🤖 Claude Code Instance Monitor")
        .style(Style::default().fg(Color::Cyan).bold())
        .block(Block::default().borders(Borders::ALL));
    frame.render_widget(title, chunks[0]);

    // Instance table
    let header = Row::new(vec![
        Cell::from("Status").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("PID").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Repo").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Branch/Worktree").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("CPU %").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Mem (MB)").style(Style::default().fg(Color::Yellow).bold()),
        Cell::from("Path").style(Style::default().fg(Color::Yellow).bold()),
    ])
    .height(1);

    let rows: Vec<Row> = app
        .instances
        .iter()
        .map(|instance| {
            let repo = instance
                .repo_name
                .as_deref()
                .unwrap_or("-");
            let branch = instance
                .branch_name
                .as_deref()
                .unwrap_or("-");

            // Truncate path for display
            let path = instance.cwd.to_string_lossy();
            let display_path = if path.len() > 50 {
                format!("...{}", &path[path.len() - 47..])
            } else {
                path.to_string()
            };

            // Status indicator with color
            let (status_text, status_color) = match instance.status {
                InstanceStatus::Active => (format!("{} Active", instance.status.symbol()), Color::Green),
                InstanceStatus::Waiting => (format!("{} Waiting", instance.status.symbol()), Color::Yellow),
                InstanceStatus::Unknown => (format!("{} Unknown", instance.status.symbol()), Color::DarkGray),
            };

            Row::new(vec![
                Cell::from(status_text).style(Style::default().fg(status_color)),
                Cell::from(instance.pid.to_string()),
                Cell::from(repo.to_string()).style(Style::default().fg(Color::Cyan)),
                Cell::from(branch.to_string()).style(Style::default().fg(Color::Magenta)),
                Cell::from(format!("{:.1}", instance.cpu_usage)),
                Cell::from(format!("{:.1}", instance.memory_mb)),
                Cell::from(display_path).style(Style::default().fg(Color::DarkGray)),
            ])
        })
        .collect();

    let widths = [
        Constraint::Length(10), // Status
        Constraint::Length(8),  // PID
        Constraint::Length(20), // Repo
        Constraint::Length(25), // Branch
        Constraint::Length(8),  // CPU
        Constraint::Length(10), // Mem
        Constraint::Min(20),    // Path
    ];

    let table = Table::new(rows, widths)
        .header(header)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Instances "),
        )
        .row_highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White))
        .highlight_symbol("▶ ");

    frame.render_stateful_widget(table, chunks[1], &mut app.table_state);

    // Status bar with counts
    let active_count = app.instances.iter().filter(|i| i.status == InstanceStatus::Active).count();
    let waiting_count = app.instances.iter().filter(|i| i.status == InstanceStatus::Waiting).count();

    let status = format!(
        " {} instance(s) │ ● {} active │ ○ {} waiting │ Last refresh: {}s ago │ [↑/↓/j/k] Navigate │ [r] Refresh │ [q] Quit",
        app.instances.len(),
        active_count,
        waiting_count,
        app.last_refresh.elapsed().as_secs()
    );
    let status_bar = Paragraph::new(status)
        .style(Style::default().fg(Color::White))
        .block(Block::default().borders(Borders::ALL));
    frame.render_widget(status_bar, chunks[2]);
}
