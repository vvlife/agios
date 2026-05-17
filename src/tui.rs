use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::ExecutableCommand;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, List, ListItem, Paragraph, Wrap};
use ratatui::Frame;
use tracing::info;

use crate::llm::OpenAIProvider;
use crate::provider::ProviderOptions;
use crate::runtime::AgentRuntime;
use crate::storage::Storage;
use crate::types::AgentConfig;

#[derive(Clone)]
pub struct ChatEntry {
    pub role: String,
    pub content: String,
}

pub struct TuiState {
    pub entries: Vec<ChatEntry>,
    pub input: String,
    pub status: String,
    pub session_id: String,
    pub steps: u32,
    pub tokens: u32,
    pub scroll: usize,
    pub error: Option<String>,
}

pub enum TuiCmd {
    Run(String),
    Save,
    Stats,
    Exit,
}

pub enum AgentEvent {
    Done(String),
    Error(String),
    Stats(u32, u32),
    Saved(String),
}

pub fn spawn_tui(
    state: Arc<Mutex<TuiState>>,
    cmd_tx: mpsc::Sender<TuiCmd>,
    evt_rx: mpsc::Receiver<AgentEvent>,
) -> std::thread::JoinHandle<Result<()>> {
    std::thread::spawn(move || -> Result<()> {
        enable_raw_mode()?;
        std::io::stdout().execute(EnterAlternateScreen)?;
        let mut terminal = ratatui::init();
        let result = Ok(());
        loop {
            terminal.draw(|f| render(f, &state.lock().unwrap()))?;
            if event::poll(Duration::from_millis(100))? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        match key.code {
                            KeyCode::Esc => {
                                cmd_tx.send(TuiCmd::Exit).ok();
                                break;
                            }
                            KeyCode::Enter => {
                                let task = state.lock().unwrap().input.clone();
                                if !task.is_empty() {
                                    state.lock().unwrap().status = "🤔 Thinking...".into();
                                    state.lock().unwrap().input.clear();
                                    cmd_tx.send(TuiCmd::Run(task)).ok();
                                }
                            }
                            KeyCode::Char(c) => {
                                state.lock().unwrap().input.push(c);
                            }
                            KeyCode::Backspace => {
                                state.lock().unwrap().input.pop();
                            }
                            KeyCode::PageUp => {
                                let mut s = state.lock().unwrap();
                                s.scroll = s.scroll.saturating_add(5);
                            }
                            KeyCode::PageDown => {
                                let mut s = state.lock().unwrap();
                                s.scroll = s.scroll.saturating_sub(5);
                            }
                            KeyCode::Up => {
                                let mut s = state.lock().unwrap();
                                s.scroll = s.scroll.saturating_add(1);
                            }
                            KeyCode::Down => {
                                let mut s = state.lock().unwrap();
                                s.scroll = s.scroll.saturating_sub(1);
                            }
                            KeyCode::Home => {
                                state.lock().unwrap().scroll = usize::MAX;
                            }
                            KeyCode::End => {
                                state.lock().unwrap().scroll = 0;
                            }
                            _ => {}
                        }
                    }
                }
            }
            if let Ok(evt) = evt_rx.try_recv() {
                let mut s = state.lock().unwrap();
                match evt {
                    AgentEvent::Done(resp) => {
                        s.entries.push(ChatEntry { role: "assistant".into(), content: resp });
                        s.status = "Ready".into();
                        s.scroll = 0;
                    }
                    AgentEvent::Error(err) => {
                        s.error = Some(err.clone());
                        s.status = format!("Error: {}", &err[..err.len().min(60)]);
                    }
                    AgentEvent::Stats(steps, tokens) => {
                        s.steps = steps;
                        s.tokens = tokens;
                    }
                    AgentEvent::Saved(hash) => {
                        s.status = format!("✓ Saved: {}", &hash[..12]);
                    }
                }
            }
        }
        ratatui::restore();
        disable_raw_mode()?;
        std::io::stdout().execute(LeaveAlternateScreen)?;
        result
    })
}

fn render(frame: &mut Frame, state: &TuiState) {
    let area = frame.area();

    let main_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(3)])
        .split(area);

    let chat_area = main_layout[0];
    let input_area = main_layout[1];

    let chat_layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(chat_area);

    render_chat(frame, chat_layout[0], state);
    render_sidebar(frame, chat_layout[1], state);
    render_input(frame, input_area, state);
}

fn render_chat(frame: &mut Frame, area: Rect, state: &TuiState) {
    let title = format!(" AGIOS [{}] ", &state.session_id[..8]);
    let block = Block::default()
        .title(title)
        .title_style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::DarkGray));

    let lines: Vec<ListItem> = state
        .entries
        .iter()
        .rev()
        .skip(state.scroll)
        .take((area.height as usize).saturating_sub(2).max(5))
        .rev()
        .map(|entry| {
            let prefix = match entry.role.as_str() {
                "user" => Span::styled("◆ ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                "assistant" => Span::styled("◈ ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                "tool" => Span::styled("◇ ", Style::default().fg(Color::Yellow)),
                _ => Span::raw("  "),
            };
            let role_span = match entry.role.as_str() {
                "user" => Span::styled("You  ", Style::default().fg(Color::Green)),
                "assistant" => Span::styled("AGIOS", Style::default().fg(Color::Cyan)),
                "tool" => Span::styled("Tool ", Style::default().fg(Color::Yellow)),
                _ => Span::raw("     "),
            };
            let mut content = entry.content.replace('\r', "");
            if content.len() > 2000 {
                content = format!("{}... (truncated)", &content[..2000]);
            }
            let text = vec![
                Line::from(vec![prefix, role_span]),
                Line::from(Span::raw(format!("  {}", content))),
                Line::from(Span::styled("─".repeat((area.width as usize).saturating_sub(2)), Style::default().fg(Color::DarkGray))),
            ];
            ListItem::new(text)
        })
        .collect();

    let list = List::new(lines).block(block);
    frame.render_widget(list, area);
}

fn render_sidebar(frame: &mut Frame, area: Rect, state: &TuiState) {
    let block = Block::default()
        .title(" Status ")
        .title_style(Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::DarkGray));

    let status_style = if state.status.contains("Error") || state.error.is_some() {
        Style::default().fg(Color::Red)
    } else if state.status.contains("🤔") {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default().fg(Color::Green)
    };

    let lines = vec![
        Line::from(Span::styled(format!("Status: {}", state.status), status_style)),
        Line::from(Span::raw(format!("Steps:  {}", state.steps))),
        Line::from(Span::raw(format!("Tokens: {}", state.tokens))),
        Line::from(Span::raw(format!("Msgs:   {}", state.entries.len()))),
        Line::from(Span::raw("")),
        Line::from(Span::styled("Controls:", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled("↑↓  Scroll", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled("Esc  Exit", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled("Enter Send", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled("PgUp/PgDn", Style::default().fg(Color::DarkGray))),
    ];

    let paragraph = Paragraph::new(lines).block(block).wrap(Wrap { trim: false });
    frame.render_widget(paragraph, area);
}

fn render_input(frame: &mut Frame, area: Rect, state: &TuiState) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::DarkGray));

    let input_text = if state.input.is_empty() {
        Span::styled(" Type a task...", Style::default().fg(Color::DarkGray))
    } else {
        Span::raw(&state.input)
    };

    let paragraph = Paragraph::new(Line::from(input_text)).block(block);
    frame.render_widget(paragraph, area);
}

pub async fn run_tui_service(
    api_key: String, model: String, base_url: String, options: ProviderOptions, provider_name: String, max_steps: u32,
) -> Result<()> {
    let agios_dir = crate::cli::find_agios_dir();
    let storage = Arc::new(Storage::new(&agios_dir)?);
    let config = AgentConfig { model: model.clone(), max_steps, ..Default::default() };
    let provider = Box::new(OpenAIProvider::new(api_key, config.model.clone(), base_url, provider_name, options));
    let mut rt = AgentRuntime::new(config, provider, storage);

    let state = Arc::new(Mutex::new(TuiState {
        entries: vec![],
        input: String::new(),
        status: "Ready".into(),
        session_id: rt.session_id.clone(),
        steps: 0,
        tokens: 0,
        scroll: 0,
        error: None,
    }));

    let (cmd_tx, cmd_rx) = mpsc::channel::<TuiCmd>();
    let (evt_tx, evt_rx) = mpsc::channel::<AgentEvent>();

    let _tui_handle = spawn_tui(state.clone(), cmd_tx, evt_rx);

    loop {
        match cmd_rx.recv() {
            Ok(TuiCmd::Run(task)) => {
                state.lock().unwrap().entries.push(ChatEntry { role: "user".into(), content: task.clone() });
                match rt.run(&task).await {
                    Ok(resp) => {
                        let s = rt.stats();
                        let steps = s["steps"].as_u64().unwrap_or(0) as u32;
                        let tokens = s["tokens"]["total"].as_u64().unwrap_or(0) as u32;
                        evt_tx.send(AgentEvent::Stats(steps, tokens)).ok();
                        evt_tx.send(AgentEvent::Done(resp)).ok();
                    }
                    Err(e) => {
                        evt_tx.send(AgentEvent::Error(e.to_string())).ok();
                    }
                }
            }
            Ok(TuiCmd::Save) => {
                let data = serde_json::to_vec(&rt.messages).unwrap_or_default();
                match rt.storage.save_checkpoint(None, &rt.config.name, &rt.session_id, rt.step, &data) {
                    Ok(cp) => { evt_tx.send(AgentEvent::Saved(cp.hash)).ok(); }
                    Err(e) => { evt_tx.send(AgentEvent::Error(e.to_string())).ok(); }
                }
            }
            Ok(TuiCmd::Stats) => {
                let s = rt.stats();
                let steps = s["steps"].as_u64().unwrap_or(0) as u32;
                let tokens = s["tokens"]["total"].as_u64().unwrap_or(0) as u32;
                evt_tx.send(AgentEvent::Stats(steps, tokens)).ok();
            }
            Ok(TuiCmd::Exit) | Err(_) => break,
        }
    }
    info!("TUI session ended: {}", rt.session_id);
    Ok(())
}
