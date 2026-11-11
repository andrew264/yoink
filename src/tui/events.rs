use super::app::{App, AppMode, EditList, InputPurpose};
use crossterm::event::{KeyCode, KeyEvent};

pub fn handle_key_events(key: KeyEvent, app: &mut App) {
    match app.mode {
        AppMode::ProfileList => match key.code {
            KeyCode::Char('q') | KeyCode::Esc => app.should_quit = true,
            KeyCode::Down | KeyCode::Char('j') => app.next_profile(),
            KeyCode::Up | KeyCode::Char('k') => app.prev_profile(),
            KeyCode::Char('n') => {
                app.open_input(InputPurpose::NewProfile, String::new());
            }
            KeyCode::Char('r') => {
                if let Some(name) = app.selected_profile_name().cloned() {
                    app.open_input(InputPurpose::RenameProfile(name.clone()), name);
                }
            }
            KeyCode::Char('c') => {
                if let Some(name) = app.selected_profile_name().cloned() {
                    app.open_input(
                        InputPurpose::DuplicateProfile(name.clone()),
                        format!("{}_copy", name),
                    );
                }
            }
            KeyCode::Char('x') | KeyCode::Delete if app.selected_profile_name().is_some() => {
                app.mode = AppMode::ConfirmDelete;
            }
            KeyCode::Char(' ') => {
                if let Some(name) = app.selected_profile_name().cloned() {
                    let proj = app.config.projects.entry(app.path.clone()).or_default();
                    if proj.bound_profile.as_ref() == Some(&name) {
                        proj.bound_profile = None;
                    } else {
                        proj.bound_profile = Some(name);
                    }
                    app.save();
                }
            }
            KeyCode::Right | KeyCode::Enter | KeyCode::Char('e') if !app.profiles.is_empty() => {
                app.mode = AppMode::EditProfile;
                app.edit_list = EditList::Exclude;
                let len = app.current_edit_list_len();
                app.edit_state.select(if len > 0 { Some(0) } else { None });
            }
            _ => {}
        },
        AppMode::EditProfile => match key.code {
            KeyCode::Char('c') => {
                if let Some(name) = app.selected_profile_name().cloned()
                    && let Some(profile) = app
                        .config
                        .projects
                        .get_mut(&app.path)
                        .and_then(|project| project.profiles.get_mut(&name))
                {
                    profile.strip_comments = !profile.strip_comments;
                    app.save();
                }
            }
            KeyCode::Left | KeyCode::Esc => app.mode = AppMode::ProfileList,
            KeyCode::Down | KeyCode::Char('j') => app.next_edit_item(),
            KeyCode::Up | KeyCode::Char('k') => app.prev_edit_item(),
            KeyCode::Tab => app.cycle_edit_list(true),
            KeyCode::BackTab => app.cycle_edit_list(false),
            KeyCode::Char('s') => {
                let initial_text = if let Some(p) = app.selected_profile_name().cloned()
                    && let Some(prof) = app
                        .config
                        .projects
                        .get(&app.path)
                        .and_then(|pc| pc.profiles.get(&p))
                {
                    prof.max_file_size
                        .map(|s| s.to_string())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                app.open_input(InputPurpose::EditMaxSize, initial_text);
            }
            KeyCode::Char('d') => {
                let initial_text = if let Some(p) = app.selected_profile_name().cloned()
                    && let Some(prof) = app
                        .config
                        .projects
                        .get(&app.path)
                        .and_then(|pc| pc.profiles.get(&p))
                {
                    prof.depth.map(|d| d.to_string()).unwrap_or_default()
                } else {
                    String::new()
                };
                app.open_input(InputPurpose::EditDepth, initial_text);
            }
            KeyCode::Char('a') => {
                let purpose = match app.edit_list {
                    EditList::Exclude => InputPurpose::AddExclude,
                    EditList::IncludeOnly => InputPurpose::AddIncludeOnly,
                    EditList::IncludeHidden => InputPurpose::AddIncludeHidden,
                };
                app.open_input(purpose, String::new());
            }
            KeyCode::Enter | KeyCode::Char('e') => {
                if let Some(prof_name) = app.selected_profile_name().cloned()
                    && let Some(idx) = app.edit_state.selected()
                    && let Some(p) = app
                        .config
                        .projects
                        .get(&app.path)
                        .and_then(|pc| pc.profiles.get(&prof_name))
                {
                    let (val, purpose) = match app.edit_list {
                        EditList::Exclude => {
                            (p.exclude.get(idx).cloned(), InputPurpose::EditExclude(idx))
                        }
                        EditList::IncludeOnly => (
                            p.include_only.get(idx).cloned(),
                            InputPurpose::EditIncludeOnly(idx),
                        ),
                        EditList::IncludeHidden => (
                            p.include_hidden.get(idx).cloned(),
                            InputPurpose::EditIncludeHidden(idx),
                        ),
                    };
                    if let Some(v) = val {
                        app.open_input(purpose, v);
                    }
                }
            }
            KeyCode::Char('x') | KeyCode::Delete => app.delete_selected_edit_item(),
            _ => {}
        },
        AppMode::ConfirmDelete => match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                app.delete_selected_profile();
                app.mode = AppMode::ProfileList;
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                app.mode = AppMode::ProfileList;
            }
            _ => {}
        },
        AppMode::Input => match key.code {
            KeyCode::Enter => app.submit_input(),
            KeyCode::Esc => app.cancel_input(),
            KeyCode::Left => app.move_cursor_left(),
            KeyCode::Right => app.move_cursor_right(),
            KeyCode::Home => app.move_cursor_home(),
            KeyCode::End => app.move_cursor_end(),
            KeyCode::Backspace => app.delete_char_before_cursor(),
            KeyCode::Delete => app.delete_char_at_cursor(),
            KeyCode::Char(c) => app.insert_char(c),
            _ => {}
        },
    }
}
