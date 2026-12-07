//! UI state, key handling and the render loop.

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind};
use ie_host::{Host, HostEvent};
use ie_protocol::{Command, PeopleSort, PersonRow, Speed, TextBundle, View, ViewRequest, ViewSet};
use ie_types::{DAY, HOUR, PersonId};

use crate::fmt;
use crate::ui;

const LOG_LIMIT: usize = 400;
const PEOPLE_LIMIT: u16 = 1500;
const SEARCH_LIMIT: u16 = 4000;

/// Which main screen is showing.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Screen {
    /// People list, person card and recent events.
    People,
    /// Family tree of the selected person.
    Family,
    /// Full event history.
    History,
    /// Why the selected person acts as they do.
    Why,
    /// Settlements.
    Places,
    /// Everything recorded about the selected person.
    Legend,
}

/// Input mode.
#[derive(Clone, Eq, PartialEq, Debug)]
pub enum Mode {
    /// Keys are shortcuts.
    Normal,
    /// Typing a name filter.
    Search,
    /// Typing a `:` command.
    Command(String),
    /// Asking whether to save before quitting.
    ConfirmQuit,
}

/// What the loop must do after a key.
#[derive(Clone, Eq, PartialEq, Debug)]
pub enum Effect {
    /// Send a command to the host.
    Send(Command),
    /// Leave the UI.
    Quit,
}

/// One line of the event log.
#[derive(Clone, Debug)]
pub struct LogLine {
    /// Date text.
    pub when: String,
    /// What happened.
    pub text: String,
    /// Importance, for coloring.
    pub importance: u8,
}

/// Everything the UI remembers. Pure data: tested without a running simulation.
#[derive(Debug)]
pub struct Model {
    /// Display text.
    pub text: TextBundle,
    /// Current screen.
    pub screen: Screen,
    /// Input mode.
    pub mode: Mode,
    /// Name filter.
    pub search: String,
    /// Selected person.
    pub selected: Option<PersonId>,
    /// Cursor row in the people list.
    pub cursor: usize,
    /// Cursor row in the family tree.
    pub tree_cursor: usize,
    /// Event log, newest last.
    pub log: VecDeque<LogLine>,
    /// Scroll offset (lines from the newest) in the history screen.
    pub history_scroll: usize,
    /// Latest host message.
    pub notice: Option<String>,
    /// Whether the help overlay is up.
    pub help: bool,
}

impl Model {
    /// A fresh model.
    #[must_use]
    pub fn new(text: TextBundle) -> Self {
        Model {
            text,
            screen: Screen::People,
            mode: Mode::Normal,
            search: String::new(),
            selected: None,
            cursor: 0,
            tree_cursor: 0,
            log: VecDeque::new(),
            history_scroll: 0,
            notice: None,
            help: false,
        }
    }

    /// The views this UI wants right now.
    #[must_use]
    pub fn wanted(&self) -> Vec<ViewRequest> {
        let searching = !self.search.is_empty();
        let mut v = vec![
            ViewRequest::Summary,
            ViewRequest::People {
                sort: PeopleSort::Age,
                include_dead: searching,
                limit: if searching {
                    SEARCH_LIMIT
                } else {
                    PEOPLE_LIMIT
                },
            },
        ];
        v.push(ViewRequest::Choices);
        if self.screen == Screen::Places {
            v.push(ViewRequest::Places);
        }
        if let Some(id) = self.selected {
            v.push(ViewRequest::PersonCard(id));
            if self.screen == Screen::Why {
                v.push(ViewRequest::Explain(id));
            }
            if self.screen == Screen::Legend {
                v.push(ViewRequest::Legend(id));
            }
            if self.screen == Screen::Family {
                v.push(ViewRequest::FamilyTree {
                    root: id,
                    up: 2,
                    down: 3,
                });
            }
        }
        v
    }

    /// The people list after applying the name filter.
    #[must_use]
    pub fn rows(&self, views: &ViewSet) -> Vec<PersonRow> {
        let searching = !self.search.is_empty();
        let key = ViewRequest::People {
            sort: PeopleSort::Age,
            include_dead: searching,
            limit: if searching {
                SEARCH_LIMIT
            } else {
                PEOPLE_LIMIT
            },
        };
        let Some(View::People(rows)) = views.get(&key) else {
            return Vec::new();
        };
        let q = self.search.to_lowercase();
        rows.iter()
            .filter(|r| q.is_empty() || fmt::row_name(&self.text, r).to_lowercase().contains(&q))
            .cloned()
            .collect()
    }

    /// The storylet choice waiting for the possessed person, if any.
    #[must_use]
    pub fn prompt(&self, views: &ViewSet) -> Option<ie_protocol::ChoicePrompt> {
        match views.get(&ViewRequest::Choices) {
            Some(View::Choices(v)) => v.first().cloned(),
            _ => None,
        }
    }

    /// Keep the cursor and selection consistent with the latest rows.
    pub fn sync(&mut self, views: &ViewSet) {
        if self.screen == Screen::Family {
            let n = ui::tree_lines(self, views).len();
            self.tree_cursor = self.tree_cursor.min(n.saturating_sub(1));
            return;
        }
        let rows = self.rows(views);
        if let Some(i) = self
            .selected
            .and_then(|s| rows.iter().position(|r| r.id == s))
        {
            self.cursor = i;
        } else if !rows.is_empty() {
            self.cursor = self.cursor.min(rows.len() - 1);
            self.selected = Some(rows[self.cursor].id);
        }
    }

    /// Add host events to the log.
    pub fn absorb(&mut self, events: Vec<HostEvent>, views: &ViewSet) {
        for e in events {
            match e {
                HostEvent::Notice(n) => self.notice = Some(n),
                HostEvent::Domain(d) => {
                    let when = ui::date_of(self, views, d.time);
                    self.log.push_back(LogLine {
                        when,
                        text: fmt::event_text(&self.text, &d),
                        importance: d.importance,
                    });
                    if self.log.len() > LOG_LIMIT {
                        self.log.pop_front();
                    }
                }
            }
        }
    }

    fn move_cursor(&mut self, views: &ViewSet, delta: isize) {
        match self.screen {
            Screen::People => {
                let rows = self.rows(views);
                if rows.is_empty() {
                    return;
                }
                let next = self.cursor.saturating_add_signed(delta).min(rows.len() - 1);
                self.cursor = next;
                self.selected = Some(rows[next].id);
            }
            Screen::Family => {
                let n = ui::tree_lines(self, views).len();
                self.tree_cursor = self
                    .tree_cursor
                    .saturating_add_signed(delta)
                    .min(n.saturating_sub(1));
            }
            Screen::History => {
                self.history_scroll = self
                    .history_scroll
                    .saturating_add_signed(-delta)
                    .min(self.log.len().saturating_sub(1));
            }
            Screen::Why | Screen::Places | Screen::Legend => {}
        }
    }

    /// Handle one key press.
    pub fn on_key(&mut self, key: KeyEvent, views: &ViewSet) -> Vec<Effect> {
        if key.kind == KeyEventKind::Release {
            return Vec::new();
        }
        match self.mode.clone() {
            Mode::Search => {
                match key.code {
                    KeyCode::Esc => {
                        self.search.clear();
                        self.mode = Mode::Normal;
                    }
                    KeyCode::Enter => self.mode = Mode::Normal,
                    KeyCode::Backspace => {
                        self.search.pop();
                    }
                    KeyCode::Char(c) => self.search.push(c),
                    _ => {}
                }
                self.cursor = 0;
                self.selected = None;
                Vec::new()
            }
            Mode::Command(mut line) => match key.code {
                KeyCode::Esc => {
                    self.mode = Mode::Normal;
                    Vec::new()
                }
                KeyCode::Backspace => {
                    line.pop();
                    self.mode = Mode::Command(line);
                    Vec::new()
                }
                KeyCode::Char(c) => {
                    line.push(c);
                    self.mode = Mode::Command(line);
                    Vec::new()
                }
                KeyCode::Enter => {
                    self.mode = Mode::Normal;
                    self.run_command(line.trim())
                }
                _ => Vec::new(),
            },
            Mode::ConfirmQuit => match key.code {
                KeyCode::Char('y' | 'Y') => vec![Effect::Send(Command::Save), Effect::Quit],
                KeyCode::Char('n' | 'N') => vec![Effect::Quit],
                _ => {
                    self.mode = Mode::Normal;
                    Vec::new()
                }
            },
            Mode::Normal => self.normal_key(key, views),
        }
    }

    fn run_command(&mut self, line: &str) -> Vec<Effect> {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("save" | "w") => vec![Effect::Send(Command::Save)],
            Some("quit" | "q") => vec![Effect::Quit],
            Some("wq") => vec![Effect::Send(Command::Save), Effect::Quit],
            Some("goto") => {
                match parts.next().and_then(|n| n.parse::<u64>().ok()) {
                    Some(n) => {
                        self.selected = Some(PersonId(n));
                        self.search.clear();
                    }
                    None => self.notice = Some("usage: :goto <person number>".into()),
                }
                Vec::new()
            }
            Some("possess") => {
                let who = parts
                    .next()
                    .and_then(|n| n.parse::<u64>().ok())
                    .map(PersonId)
                    .or(self.selected);
                match who {
                    Some(id) => vec![Effect::Send(Command::Possess(Some(id)))],
                    None => {
                        self.notice = Some("usage: :possess [person number]".into());
                        Vec::new()
                    }
                }
            }
            Some("unpossess") => vec![Effect::Send(Command::Possess(None))],
            Some("watch") => self
                .selected
                .map(|id| vec![Effect::Send(Command::Watch(id))])
                .unwrap_or_default(),
            Some("unwatch") => self
                .selected
                .map(|id| vec![Effect::Send(Command::Unwatch(id))])
                .unwrap_or_default(),
            Some("nudge") => {
                let name = parts.next().unwrap_or("");
                let action = self
                    .text
                    .actions
                    .iter()
                    .position(|a| a.eq_ignore_ascii_case(name))
                    .and_then(|i| u16::try_from(i).ok());
                let target = parts
                    .next()
                    .and_then(|n| n.parse::<u64>().ok())
                    .map(PersonId);
                match (self.selected, action) {
                    (Some(person), Some(action)) => vec![Effect::Send(Command::Nudge {
                        person,
                        action,
                        target,
                    })],
                    _ => {
                        self.notice = Some(format!(
                            "usage: :nudge <action> [target id]; actions: {}",
                            self.text.actions.join(", ")
                        ));
                        Vec::new()
                    }
                }
            }
            Some("help" | "?") => {
                self.help = true;
                Vec::new()
            }
            Some(other) => {
                self.notice = Some(format!("unknown command: {other} (try :help)"));
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    fn normal_key(&mut self, key: KeyEvent, views: &ViewSet) -> Vec<Effect> {
        if self.help {
            self.help = false;
            return Vec::new();
        }
        let speed = |s| vec![Effect::Send(Command::SetSpeed(s))];
        if let (KeyCode::Char(c @ '1'..='9'), Some(p)) = (key.code, self.prompt(views)) {
            let n = c as usize - '1' as usize;
            if n < p.options.len()
                && let Ok(choice) = u8::try_from(n)
            {
                return vec![Effect::Send(Command::ChooseStoryletOption {
                    instance: p.instance,
                    choice,
                })];
            }
            return Vec::new();
        }
        match key.code {
            KeyCode::Char(' ') => {
                let cmd = if views.clock.paused {
                    Command::Resume
                } else {
                    Command::Pause
                };
                vec![Effect::Send(cmd)]
            }
            KeyCode::Char('1') => speed(Speed::X1),
            KeyCode::Char('2') => speed(Speed::X10),
            KeyCode::Char('3') => speed(Speed::X100),
            KeyCode::Char('4') => speed(Speed::X1000),
            KeyCode::Char('5') => speed(Speed::Max),
            KeyCode::Char('.') => vec![Effect::Send(Command::StepFor(DAY))],
            KeyCode::Char(',') => vec![Effect::Send(Command::StepFor(HOUR))],
            KeyCode::Char('p' | 'P') => {
                self.screen = Screen::People;
                Vec::new()
            }
            KeyCode::Char('f' | 'F') => {
                self.screen = Screen::Family;
                self.tree_cursor = 0;
                Vec::new()
            }
            KeyCode::Char('w' | 'W') => {
                self.screen = Screen::Why;
                Vec::new()
            }
            KeyCode::Char('l' | 'L') => {
                self.screen = Screen::Places;
                Vec::new()
            }
            KeyCode::Char('g' | 'G') => {
                self.screen = Screen::Legend;
                Vec::new()
            }
            KeyCode::Char('h' | 'H') => {
                self.screen = Screen::History;
                self.history_scroll = 0;
                Vec::new()
            }
            KeyCode::Tab => {
                self.screen = match self.screen {
                    Screen::People => Screen::Family,
                    Screen::Family => Screen::Why,
                    Screen::Why => Screen::Legend,
                    Screen::Legend => Screen::Places,
                    Screen::Places => Screen::History,
                    Screen::History => Screen::People,
                };
                self.tree_cursor = 0;
                Vec::new()
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_cursor(views, 1);
                Vec::new()
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_cursor(views, -1);
                Vec::new()
            }
            KeyCode::PageDown => {
                self.move_cursor(views, 10);
                Vec::new()
            }
            KeyCode::PageUp => {
                self.move_cursor(views, -10);
                Vec::new()
            }
            KeyCode::Enter => {
                match self.screen {
                    Screen::People => {
                        self.screen = Screen::Family;
                        self.tree_cursor = 0;
                    }
                    Screen::Family => {
                        if let Some((id, ..)) = ui::tree_lines(self, views).get(self.tree_cursor) {
                            self.selected = Some(*id);
                            self.tree_cursor = 0;
                        }
                    }
                    _ => {}
                }
                Vec::new()
            }
            KeyCode::Esc => {
                if !self.search.is_empty() {
                    self.search.clear();
                } else {
                    self.screen = Screen::People;
                }
                Vec::new()
            }
            KeyCode::Char('/') => {
                self.mode = Mode::Search;
                self.screen = Screen::People;
                Vec::new()
            }
            KeyCode::Char(':') => {
                self.mode = Mode::Command(String::new());
                Vec::new()
            }
            KeyCode::Char('?') => {
                self.help = true;
                Vec::new()
            }
            KeyCode::Char('q' | 'Q') => {
                self.mode = Mode::ConfirmQuit;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

/// Owns the model and the host handle.
#[derive(Debug)]
pub struct App {
    host: Host,
    /// The UI state.
    pub model: Model,
}

impl App {
    /// Wrap a running host.
    #[must_use]
    pub fn new(host: Host, text: TextBundle) -> Self {
        App {
            host,
            model: Model::new(text),
        }
    }

    /// Give the host back (to shut it down).
    #[must_use]
    pub fn into_host(self) -> Host {
        self.host
    }
}

/// Run the terminal UI until the user quits. The terminal is restored on exit and on panic.
pub fn run(host: Host, text: TextBundle) -> io::Result<Host> {
    let mut app = App::new(host, text);
    let mut terminal = ratatui::init();
    let result = event_loop(&mut app, &mut terminal);
    ratatui::restore();
    result?;
    Ok(app.into_host())
}

fn event_loop(app: &mut App, terminal: &mut ratatui::DefaultTerminal) -> io::Result<()> {
    let mut subs: Vec<ViewRequest> = Vec::new();
    let mut last_version = u64::MAX;
    let mut dirty = true;
    loop {
        let views = app.host.views();
        let events = app.host.drain_events();
        if !events.is_empty() {
            app.model.absorb(events, &views);
            dirty = true;
        }
        app.model.sync(&views);
        let wanted = app.model.wanted();
        if wanted != subs {
            app.host.subscribe(wanted.clone());
            subs = wanted;
            dirty = true;
        }
        if dirty || views.version != last_version {
            terminal.draw(|f| ui::draw(f, &app.model, &views))?;
            last_version = views.version;
            dirty = false;
        }
        if event::poll(Duration::from_millis(33))? {
            if let Event::Key(key) = event::read()? {
                dirty = true;
                for effect in app.model.on_key(key, &views) {
                    match effect {
                        Effect::Send(c) => app.host.send(c),
                        Effect::Quit => return Ok(()),
                    }
                }
            } else {
                dirty = true;
            }
        }
        if app.host.is_finished() {
            return Ok(());
        }
    }
}
