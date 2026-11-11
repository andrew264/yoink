use super::app::{App, AppMode, EditList, InputPurpose};
use crate::config;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Position, Rect, Spacing},
    style::{Style, Stylize},
    symbols::merge::MergeStrategy,
    text::{Line, Span},
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph},
};
use unicode_width::UnicodeWidthChar;

pub fn ui(frame: &mut Frame, app: &mut App) {
    let size = frame.area();
    let [header_area, body_area, footer_area] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Fill(1),
        Constraint::Length(3),
    ])
    .spacing(Spacing::Overlap(1))
    .areas(size);

    let [profiles_area, edit_area] =
        Layout::horizontal([Constraint::Length(30), Constraint::Fill(1)])
            .spacing(Spacing::Overlap(1))
            .areas(body_area);

    render_header(frame, header_area, app);
    render_profiles(frame, profiles_area, app);
    render_edit_pane(frame, edit_area, app);
    render_footer(frame, footer_area, app);
    render_popups(frame, size, app);
}

fn pane_block() -> Block<'static> {
    Block::bordered().merge_borders(MergeStrategy::Exact)
}

fn focused_border_style(focused: bool) -> Style {
    if focused {
        Style::new().cyan()
    } else {
        Style::new().dark_gray()
    }
}

fn highlight_style(focused: bool) -> Style {
    if focused {
        Style::new().black().on_cyan().bold()
    } else {
        Style::new().black().on_dark_gray().bold()
    }
}

fn render_header(frame: &mut Frame, area: Rect, app: &App) {
    let explicit_bound = app.bound_profile_name();
    let fallback_bound = if explicit_bound.is_none() && !app.profiles.is_empty() {
        app.profiles.first()
    } else {
        None
    };
    let bound_name = explicit_bound
        .or(fallback_bound)
        .map(String::as_str)
        .unwrap_or("None");

    let header_line = Line::from(vec![
        Span::raw(" Dir: ").dark_gray(),
        Span::raw(app.path.as_str()).white().bold(),
        Span::raw("  |  Default Profile: ").dark_gray(),
        Span::styled(format!("[{bound_name}]"), Style::new().cyan().bold()),
    ]);

    // Border remains dark gray so focus accent isn't stolen from the active pane
    frame.render_widget(
        Paragraph::new(header_line)
            .block(
                pane_block()
                    .title(Line::from(" yoink manage ").cyan().bold())
                    .border_style(Style::new().dark_gray()),
            )
            .alignment(Alignment::Center),
        area,
    );
}

fn render_profiles(frame: &mut Frame, area: Rect, app: &mut App) {
    let explicit_bound = app.bound_profile_name();
    let fallback_bound = if explicit_bound.is_none() && !app.profiles.is_empty() {
        app.profiles.first()
    } else {
        None
    };
    let is_focused = app.mode == AppMode::ProfileList || app.mode == AppMode::ConfirmDelete;
    let items = app
        .profiles
        .iter()
        .map(|profile| {
            let suffix = if Some(profile) == explicit_bound {
                " (bound)"
            } else if Some(profile) == fallback_bound {
                " (default)"
            } else {
                ""
            };
            ListItem::new(format!("{profile}{suffix}"))
        })
        .collect::<Vec<_>>();

    let list = List::new(items)
        .block(
            pane_block()
                .title(" Profiles ")
                .border_style(focused_border_style(is_focused)),
        )
        .highlight_style(highlight_style(is_focused))
        .highlight_symbol("> ");

    frame.render_stateful_widget(list, area, &mut app.profile_state);
}

fn render_edit_pane(frame: &mut Frame, area: Rect, app: &mut App) {
    let is_focused = app.mode == AppMode::EditProfile;
    let default_profile = config::Profile::default();
    let selected_profile = app
        .selected_profile_name()
        .and_then(|name| {
            app.config
                .projects
                .get(&app.path)
                .and_then(|project| project.profiles.get(name))
        })
        .unwrap_or(&default_profile);

    let max_size = selected_profile
        .max_file_size
        .map(|size| format!("{size}B"))
        .unwrap_or_else(|| "10MB".to_owned());
    let depth = selected_profile
        .depth
        .map(|d| d.to_string())
        .unwrap_or_else(|| "∞".to_owned());
    let comments = if selected_profile.strip_comments {
        "ON"
    } else {
        "OFF"
    };

    let [exclude_area, include_only_area, include_hidden_area] =
        Layout::vertical([Constraint::Fill(1); 3])
            .spacing(Spacing::Overlap(1))
            .areas(area);

    let lists = [
        (
            EditList::Exclude,
            exclude_area,
            " Exclude ",
            &selected_profile.exclude,
            Some(format!(
                " [s] Max: {max_size} | [d] Depth: {depth} | [c] Strip comments: {comments} "
            )),
        ),
        (
            EditList::IncludeOnly,
            include_only_area,
            " Include Only ",
            &selected_profile.include_only,
            None,
        ),
        (
            EditList::IncludeHidden,
            include_hidden_area,
            " Include Hidden ",
            &selected_profile.include_hidden,
            None,
        ),
    ];

    for (kind, list_area, title, items, settings_title) in lists {
        let is_active = is_focused && app.edit_list == kind;
        let state = is_active.then_some(&mut app.edit_state);
        render_edit_list(
            frame,
            list_area,
            title,
            items,
            is_active,
            state,
            settings_title.as_deref(),
        );
    }
}

fn render_edit_list(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    items: &[String],
    is_active: bool,
    state: Option<&mut ListState>,
    right_title: Option<&str>,
) {
    let mut block = pane_block()
        .title(title)
        .border_style(focused_border_style(is_active));

    if let Some(rt) = right_title {
        block = block.title(Line::from(rt).right_aligned().dark_gray());
    }

    let list = if items.is_empty() {
        let placeholder = if is_active {
            "  (empty — press 'a' to add)"
        } else {
            "  (empty)"
        };
        List::new(vec![ListItem::new(placeholder).dark_gray().italic()]).block(block)
    } else {
        List::new(
            items
                .iter()
                .map(|item| ListItem::new(item.as_str()))
                .collect::<Vec<_>>(),
        )
        .block(block)
        .highlight_style(highlight_style(is_active))
        .highlight_symbol("> ")
    };

    if let Some(state) = state {
        frame.render_stateful_widget(list, area, state);
    } else {
        frame.render_widget(list, area);
    }
}

fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
    let text = match app.mode {
        AppMode::ProfileList => {
            "[↑/↓] Nav  [n] New  [r] Rename  [c] Clone  [Del/x] Del  [Space] Toggle Bind  [→/Enter] Edit  [q] Quit"
        }
        AppMode::EditProfile => {
            "[↑/↓] Sel  [Tab] Switch  [s] Size  [d] Depth  [c] Comments  [a] Add  [Enter/e] Edit  [Del/x] Del  [←/Esc] Back"
        }
        AppMode::Input => "[Enter] Save  [Esc] Cancel  [←/→] Move  [Home/End] Jump",
        AppMode::ConfirmDelete => "[y] Yes  [n/Esc] Cancel",
    };
    frame.render_widget(
        Paragraph::new(text)
            .block(pane_block().border_style(Style::new().dark_gray()))
            .alignment(Alignment::Center)
            .gray(),
        area,
    );
}

fn render_popups(frame: &mut Frame, size: Rect, app: &App) {
    match app.mode {
        AppMode::Input => render_input_popup(frame, size, app),
        AppMode::ConfirmDelete => render_delete_confirmation(frame, size, app),
        AppMode::ProfileList | AppMode::EditProfile => {}
    }
}

fn render_input_popup(frame: &mut Frame, size: Rect, app: &App) {
    let area = size.centered(Constraint::Percentage(50), Constraint::Length(3));
    let title = match &app.input_purpose {
        Some(InputPurpose::NewProfile) => " New Profile Name ",
        Some(InputPurpose::RenameProfile(_)) => " Rename Profile ",
        Some(InputPurpose::DuplicateProfile(_)) => " Clone Profile ",
        Some(InputPurpose::AddExclude) => " Add Exclude ",
        Some(InputPurpose::AddIncludeOnly) => " Add Include Only ",
        Some(InputPurpose::AddIncludeHidden) => " Add Include Hidden ",
        Some(InputPurpose::EditExclude(_)) => " Edit Exclude ",
        Some(InputPurpose::EditIncludeOnly(_)) => " Edit Include Only ",
        Some(InputPurpose::EditIncludeHidden(_)) => " Edit Include Hidden ",
        Some(InputPurpose::EditMaxSize) => " Max Size in bytes (Empty for default) ",
        Some(InputPurpose::EditDepth) => " Max Depth (Empty for unlimited) ",
        None => " Input ",
    };
    let input = Paragraph::new(app.input.as_str())
        .block(
            Block::bordered()
                .title(title)
                .border_style(Style::new().cyan()),
        )
        .white();

    frame.render_widget(Clear, area);
    frame.render_widget(input, area);

    let offset_x = app
        .input
        .chars()
        .take(app.cursor_position)
        .map(|character| character.width().unwrap_or(0))
        .sum::<usize>()
        .min(u16::MAX.into()) as u16;
    let visual_x = offset_x.min(area.width.saturating_sub(2));
    frame.set_cursor_position(Position::new(
        area.x.saturating_add(1).saturating_add(visual_x),
        area.y.saturating_add(1),
    ));
}

fn render_delete_confirmation(frame: &mut Frame, size: Rect, app: &App) {
    let area = size.centered(Constraint::Length(50), Constraint::Length(7));
    let name = app.selected_profile_name().cloned().unwrap_or_default();
    let text = format!(
        "\nAre you sure you want to delete profile '{name}'?\n\nPress 'y' to confirm or 'n' to cancel."
    );
    let confirmation = Paragraph::new(text)
        .block(
            Block::bordered()
                .title(" Confirm Delete ")
                .border_style(Style::new().red()),
        )
        .alignment(Alignment::Center)
        .white();

    frame.render_widget(Clear, area);
    frame.render_widget(confirmation, area);
}
