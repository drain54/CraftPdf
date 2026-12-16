//! Window chrome: tab strip (with the integrated macOS title bar), mode bar, right rail.

use craft_ui::panes::{Rail, RailItem, RailRequest};
use egui::{Align, Color32, CornerRadius, Layout, Rect, Sense, Stroke, vec2};

use crate::canvas::{DocView, Fit, PageLayout};
use crate::panes::{Place, TabDrop};
use crate::tab_context::Action;
use crate::theme::{self, ThemePreference, Tokens};
use crate::{Dialog, Mode, PdfCraftApp, PropsTab, QuickTool, RightPanel, icons, widgets, window_controls};

/// Height of the tab strip when it doubles as the macOS title bar (#789). AppKit draws the traffic
/// lights itself, centred in the standard 28 pt title-bar band at the top of the window, and moving
/// them takes AppKit calls the workspace forbids (`unsafe`). So on macOS the strip is that band:
/// the lights sit vertically centred in it, and the controls beside them shrink to fit, as in
/// WordCraft (storytold/wordcraft#255).
pub const MAC_TITLE_BAR: f32 = 28.0;
/// The traffic lights as AppKit lays them out: button diameter, centre-to-centre pitch and the
/// first button's left edge (8–10 pt depending on the macOS version; the larger value keeps the
/// gap after them from shrinking).
const MAC_LIGHT: f32 = 12.0;
const MAC_LIGHT_PITCH: f32 = 20.0;
const MAC_LIGHTS_LEFT: f32 = 10.0;
/// Where the strip's content starts to the right of the traffic lights: the end of the three
/// lights plus the same gap the lights keep from the top of the window. Mirrored, it is where the
/// content ends when the lights are at the right.
pub const MAC_CONTENT_LEFT: f32 = MAC_LIGHTS_LEFT + 2.0 * MAC_LIGHT_PITCH + MAC_LIGHT + (MAC_TITLE_BAR - MAC_LIGHT) / 2.0;

/// The strip and its controls everywhere else.
const TAB_STRIP: f32 = 38.0;
const TAB_HEIGHT: f32 = 30.0;
const STRIP_BUTTON: f32 = 28.0;

/// Whether AppKit lays the traffic lights out from the right end of the title bar, or `None` when
/// no window can say yet. It does when the system language is right-to-left, whatever PdfCraft's
/// own interface language is, so the window is asked rather than the interface language
/// (Apple: `NSWindow.windowTitlebarLayoutDirection`, for apps with controls under the title bar).
#[cfg(target_os = "macos")]
fn mac_lights_on_right() -> Option<bool> {
    use objc2_app_kit::{NSApplication, NSUserInterfaceLayoutDirection};
    // AppKit's window list is only for the main thread (where egui runs).
    let mtm = objc2::MainThreadMarker::new()?;
    let window = NSApplication::sharedApplication(mtm).windows().firstObject()?;
    Some(window.windowTitlebarLayoutDirection() == NSUserInterfaceLayoutDirection::RightToLeft)
}

#[cfg(not(target_os = "macos"))]
fn mac_lights_on_right() -> Option<bool> {
    None
}

/// Draw the window's tab strip: home and open controls, shrinkable and scrollable document tabs with drag
/// reordering, and platform window controls.
pub fn tab_strip(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    if crate::is_compact(ui.ctx()) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    // macOS: the strip is the 28 pt title bar, so the traffic lights are centred in it; tabs and
    // buttons shrink to keep a margin above and below.
    let mac = cfg!(target_os = "macos") && app.integrated_titlebar;
    if mac && app.titlebar_lights_right.is_none() {
        app.titlebar_lights_right = mac_lights_on_right();
    }
    // With the lights at the right (a right-to-left system language), the strip is the mirror
    // image of the usual one: Home beside the lights, the tabs and Open after it, and the
    // Discord, shortcuts and theme buttons at the far end.
    let mirrored = mac && app.titlebar_lights_right == Some(true);
    let (left, right) = match (mac, mirrored) {
        (true, false) => (MAC_CONTENT_LEFT as i8, 10),
        (true, true) => (10, MAC_CONTENT_LEFT as i8),
        (false, _) => (8, 10),
    };
    let (row, far_end) = if mirrored {
        (Layout::right_to_left(Align::Center), Layout::left_to_right(Align::Center))
    } else {
        (Layout::left_to_right(Align::Center), Layout::right_to_left(Align::Center))
    };
    let (tab_h, button) = if mac { (MAC_TITLE_BAR - 2.0, 24.0) } else { (TAB_HEIGHT, STRIP_BUTTON) };
    egui::Panel::top("tab_strip")
        .exact_size(if mac { MAC_TITLE_BAR } else { TAB_STRIP })
        .frame(egui::Frame::NONE.fill(t.titlebar).inner_margin(egui::Margin { left, right, top: 0, bottom: 0 }))
        .show(ui, |ui| {
            let full = ui.max_rect();
            app.panes.main_strip = Some(full);
            let drag = ui.interact(full, ui.scope_id().with("titledrag"), Sense::click_and_drag());
            if drag.drag_started() {
                window_controls::desktop_grab(ui.ctx(), egui::ViewportCommand::StartDrag);
            }
            if drag.double_clicked() {
                let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            // GNOME on Wayland: the strip is the header bar, with the window buttons at its ends.
            let fullscreen = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
            let controls = app
                .window_controls
                .clone()
                .filter(|_| app.draws_window_frame() && !fullscreen)
                .unwrap_or_else(|| window_controls::Layout { left: Vec::new(), right: Vec::new() });
            ui.allocate_ui_with_layout(ui.available_size_before_wrap(), row, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if !controls.left.is_empty() {
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        window_controls::buttons(ui, &controls.left);
                    });
                    ui.add_space(window_controls::SIDE_GAP - 4.0);
                }
                if icons::button(ui, "house", button, app.active.is_none() && !app.combine_showing(), tl!("Home")).clicked() {
                    // Web portal deployment: Home goes back to the portal landing page in
                    // this tab. Desktop keeps the in-app Home tab behaviour.
                    #[cfg(target_arch = "wasm32")]
                    app.open_url_same_tab("/");
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        app.active = None;
                        app.combine_tab.focused = false;
                    }
                }
                // Reserve the three icon buttons, Discord and their gaps outside the scrolling tabs.
                let controls_width = 3.0 * button + 30.0 + window_controls::width(&controls.right);
                // Open stays in sight after the tabs: its icon, text and padding, and the gaps around it.
                let open_width = ui.fonts_mut(|f| f.layout_no_wrap(tl!("Open").into(), theme::medium(13.0), t.text).size().x) + 38.0 + 12.0;
                let mut tabs_width = (ui.available_width() - controls_width - open_width).max(0.0);
                // Tabs shrink to share the strip (names end in "…") and scroll only once they reach
                // their narrowest; then arrows either side say so and step through them.
                let mut natural: Vec<f32> = Vec::with_capacity(app.views.len() + 1);
                // (The main pane's tabs: split view's second pane has a strip of its own.)
                for i in app.tabs_in(Place::Main) {
                    if let Some(name) = crate::canvas::tab_label(app, i) {
                        natural.push(tab_natural_width(ui, &t, &name));
                    }
                }
                if app.combine_tab.open {
                    natural.push(tab_natural_width(ui, &t, tl!("Combine files")));
                }
                let gap = ui.spacing().item_spacing.x;
                let overflow = tabs_overflow(&natural, tabs_width, gap, TAB_MIN_WIDTH);
                if overflow {
                    tabs_width = (tabs_width - 2.0 * (TAB_ARROW + gap)).max(0.0);
                }
                let cap = tab_cap(&natural, tabs_width, gap, TAB_MIN_WIDTH);
                // Where the tabs were scrolled to last frame, and how far they can go.
                let scroll_id = ui.scope_id().with("tab_scroll");
                let (offset, max_offset) = ui.data(|d| d.get_temp::<(f32, f32)>(scroll_id)).unwrap_or((0.0, 0.0));
                let scroll_left = |ui: &mut egui::Ui| overflow && arrow(ui, "chevron-left", offset > 0.5, tl!("Scroll tabs left"));
                let scroll_right = |ui: &mut egui::Ui| overflow && arrow(ui, "chevron-right", offset < max_offset - 0.5, tl!("Scroll tabs right"));
                // The arrows keep their sides: the one laid out first is at the row's start.
                let (mut left_clicked, mut right_clicked) = (false, false);
                if mirrored {
                    right_clicked = scroll_right(ui);
                } else {
                    left_clicked = scroll_left(ui);
                }
                // Keyed by document, not index: a tab dragged past the active one moves it without
                // the strip jumping to it.
                let state = (app.active_ids().map(|(_, id)| id), app.views.len(), app.combine_showing());
                let changed = ui.data_mut(|data| {
                    let id = ui.scope_id().with("active_tab");
                    let changed = data.get_temp::<(Option<pdfcraft_engine::DocId>, usize, bool)>(id) != Some(state);
                    data.insert_temp(id, state);
                    changed
                });
                // Mirrored, the tabs' reading start is the scroll area's far end: the strip goes
                // there once when it starts to scroll, and the active tab is brought back in view.
                let start_id = scroll_id.with("reading_start");
                let (start, started) = mirrored_start(mirrored, max_offset, ui.data(|d| d.get_temp::<bool>(start_id)).unwrap_or(false));
                ui.data_mut(|d| d.insert_temp(start_id, started));
                let changed = changed || start.is_some();
                let mut action = None;
                let mut close = None;
                // The pointer's x while a tab is dragged, for scrolling at the strip's edges.
                let mut drag_x = None;
                let show_tabs = |ui: &mut egui::Ui| {
                    ui.style_mut().always_scroll_the_only_direction = true;
                    let mut area = egui::ScrollArea::horizontal().id_salt("document_tabs").max_width(tabs_width).auto_shrink([true, true]);
                    if let Some(x) = ui.data_mut(|d| d.remove_temp::<f32>(scroll_id.with("to"))).or(start) {
                        area = area.horizontal_scroll_offset(x);
                    }
                    let out = area.show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            // Each document tab's index and rect, and the one being dragged
                            // (with whether it was just released).
                            let mut slots = Vec::with_capacity(app.views.len());
                            let mut dragged = None;
                            // Mirrored, the tabs read from the right: the first is beside Home.
                            let mut order = app.tabs_in(Place::Main);
                            if mirrored {
                                order.reverse();
                                combine_tab(app, ui, &t, cap, tab_h, changed);
                            }
                            for i in order {
                                let Some(doc) = app.session.get(app.views[i].id) else { continue };
                                let Some(name) = crate::canvas::tab_label(app, i) else { continue };
                                let dirty = doc.dirty;
                                // A tab showing the document's title names its file on hover.
                                let file = (name != doc.name).then_some(doc.name.as_str());
                                let response = tab(
                                    ui,
                                    TabSpec {
                                        id: ui.scope_id().with(("document-tab", app.views[i].id)),
                                        theme: &t,
                                        icon: "file-text",
                                        name: &name,
                                        file,
                                        dirty,
                                        active: app.pane_front(Place::Main) == Some(i),
                                        index: i,
                                        cap,
                                        height: tab_h,
                                        draggable: true,
                                    },
                                    &mut close,
                                );
                                slots.push((i, response.rect));
                                if response.dragged() || response.drag_stopped() {
                                    dragged = Some((i, response.drag_stopped()));
                                }
                                if changed && app.active == Some(i) && !app.combine_showing() {
                                    response.scroll_to_me(Some(Align::Center));
                                }
                                response.context_menu(|ui| tab_menu(app, ui, i, &mut action));
                                // Double-clicking the tab's name renames its file, as in Finder and File Explorer.
                                if response.double_clicked() && cfg!(not(target_arch = "wasm32")) && doc.path.is_some() {
                                    action = Some(crate::tab_context::Action::Rename(app.views[i].id));
                                }
                                if response.clicked() {
                                    app.active = Some(i);
                                }
                                // A middle click closes the tab, as in Acrobat and browsers (#1853);
                                // unsaved changes ask first, as the close button does.
                                if response.middle_clicked() {
                                    close = Some(i);
                                }
                            }
                            drag_x = tab_drag(app, ui, &slots, dragged, Place::Main, close.is_some() || action.is_some(), mirrored);
                            if let Some(i) = close
                                && let Some(view) = app.views.get(i)
                            {
                                action.get_or_insert(Action::Close(view.view_key()));
                            }
                            if let Some(action) = action {
                                app.tab_action(action);
                            }
                            if !mirrored {
                                combine_tab(app, ui, &t, cap, tab_h, changed);
                            }
                        });
                    });
                    let max = (out.content_size.x - out.inner_rect.width()).max(0.0);
                    ui.data_mut(|d| d.insert_temp(scroll_id, (out.state.clamped_offset().x, max)));
                    // The strip just started to scroll: the next frame takes it to its reading start.
                    if mirrored_start(mirrored, max, started).0.is_some() {
                        ui.ctx().request_repaint();
                    }
                    // A tab dragged to either edge of a strip that scrolls brings the hidden tabs in.
                    if let Some(x) = drag_x
                        && max > 0.0
                    {
                        let step = if x < out.inner_rect.left() + TAB_DRAG_EDGE {
                            -TAB_DRAG_STEP
                        } else if x > out.inner_rect.right() - TAB_DRAG_EDGE {
                            TAB_DRAG_STEP
                        } else {
                            0.0
                        };
                        if step != 0.0 {
                            ui.data_mut(|d| d.insert_temp(scroll_id.with("to"), (out.state.clamped_offset().x + step).clamp(0.0, max)));
                            ui.ctx().request_repaint();
                        }
                    }
                };
                if mirrored {
                    // egui scrolls only content that runs left to right, so mirrored the tabs sit in
                    // a box that runs that way, exactly as wide as they are, beside Home.
                    let width = tabs_shown_width(&natural, cap, gap).min(tabs_width);
                    ui.allocate_ui_with_layout(vec2(width, ui.available_height()), Layout::left_to_right(Align::Center), show_tabs);
                } else {
                    ui.scope(show_tabs);
                }
                if mirrored {
                    left_clicked = scroll_left(ui);
                } else {
                    right_clicked = scroll_right(ui);
                }
                let mut scroll_to = None;
                if left_clicked {
                    scroll_to = Some((offset - (TAB_MIN_WIDTH + gap)).max(0.0));
                }
                if right_clicked {
                    scroll_to = Some((offset + TAB_MIN_WIDTH + gap).min(max_offset));
                }
                if let Some(x) = scroll_to {
                    ui.data_mut(|d| d.insert_temp(scroll_id.with("to"), x));
                    ui.ctx().request_repaint();
                }
                ui.add_space(4.0);
                let tip = crate::commands::command_tip(ui.ctx(), tl!("Open a PDF ({key})"), "file.open");
                if widgets::ghost_button_sized(ui, "plus", tl!("Open"), tab_h).on_hover_text(tip).clicked() {
                    app.open_dialog();
                }
                ui.with_layout(far_end, |ui| {
                    if !controls.right.is_empty() {
                        // Laid out left to right inside the right-to-left run, so they read in
                        // the desktop's order.
                        let size = egui::vec2(window_controls::width(&controls.right) - window_controls::SIDE_GAP, window_controls::BUTTON);
                        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            window_controls::buttons(ui, &controls.right);
                        });
                        ui.add_space(window_controls::SIDE_GAP - 4.0);
                    }
                    if icons::button(ui, "settings", button, false, tl!("Preferences")).clicked() {
                        app.execute("app.preferences");
                    }
                    let (icon, label) = match app.theme_preference {
                        ThemePreference::System => ("monitor", tl!("Use system setting")),
                        ThemePreference::Light => ("sun", tl!("Light gray")),
                        ThemePreference::Dark => ("moon", tl!("Dark gray")),
                    };
                    let tip = format!("{}: {label}", tl!("Display theme"));
                    let response = icons::button(ui, icon, button, false, &tip);
                    // A click cycles System, Light, Dark; a right-click opens the menu.
                    if response.clicked() {
                        app.execute(match app.theme_preference {
                            ThemePreference::System => "view.theme.light",
                            ThemePreference::Light => "view.theme.dark",
                            ThemePreference::Dark => "view.theme.system",
                        });
                    }
                    egui::Popup::context_menu(&response).id(response.id.with("theme_menu")).show(|ui| appearance_menu(app, ui));
                    if icons::button(ui, "circle-help", button, false, tl!("Keyboard shortcuts")).clicked() {
                        app.dialog = Some(Dialog::Shortcuts);
                    }
                });
            });
        });
}

/// The Combine files tab, when it is open: after the document tabs in reading order (drawn first
/// when they read from the right). Its index can't clash with theirs.
fn combine_tab(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, cap: Option<f32>, height: f32, changed: bool) {
    if !app.combine_tab.open {
        return;
    }
    let mut close = None;
    let response = tab(
        ui,
        TabSpec {
            id: ui.scope_id().with("combine-tab"),
            theme: t,
            icon: "files",
            name: tl!("Combine files"),
            file: None,
            dirty: false,
            active: app.combine_showing(),
            index: usize::MAX,
            cap,
            height,
            draggable: false,
        },
        &mut close,
    );
    if changed && app.combine_showing() {
        response.scroll_to_me(Some(Align::Center));
    }
    if response.clicked() {
        app.open_combine_tab();
    }
    // A middle click closes it too, as it does a document tab (#1853).
    if close.is_some() || response.middle_clicked() {
        app.close_combine_tab();
    }
}

/// The right-click menu on the title bar's theme button.
fn appearance_menu(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    if ui.button(tl!("Appearance settings…")).clicked() {
        app.dialog = Some(Dialog::Preferences);
        ui.close();
    }
}

/// A document tab's right-click menu, in any strip: the choice is left in `action`.
fn tab_menu(app: &PdfCraftApp, ui: &mut egui::Ui, index: usize, action: &mut Option<Action>) {
    let Some(view) = app.views.get(index) else { return };
    let (tab, id) = (view.view_key(), view.id);
    if ui.button(tl!("Close Tab")).clicked() {
        *action = Some(Action::Close(tab));
        ui.close();
    }
    if ui.add_enabled(!app.closed_tabs.is_empty(), egui::Button::new(tl!("Reopen Closed Tab"))).clicked() {
        *action = Some(Action::Reopen);
        ui.close();
    }
    ui.separator();
    // Split view (view.split-window).
    if ui.button(tl!("Split right")).clicked() {
        *action = Some(Action::Split { tab, down: false });
        ui.close();
    }
    if ui.button(tl!("Split down")).clicked() {
        *action = Some(Action::Split { tab, down: true });
        ui.close();
    }
    ui.separator();
    let reveal = cfg!(not(target_arch = "wasm32")) && app.session.get(id).is_some_and(|d| d.path.is_some());
    let label = if cfg!(target_os = "macos") { tl!("Reveal in Finder") } else { tl!("Reveal in File Explorer") };
    if ui.add_enabled(reveal, egui::Button::new(label)).clicked() {
        *action = Some(Action::Reveal(id));
        ui.close();
    }
    if ui.add_enabled(reveal, egui::Button::new(tl!("Rename…"))).clicked() {
        *action = Some(Action::Rename(id));
        ui.close();
    }
}

/// A tab of `place`'s strip (its tabs `slots`) being dragged (`dragged`: its index, and whether it
/// was let go this frame). It moves the tab along the strip (#1537): a line marks the gap it will
/// land in, and letting go drops it there. Over the right half of a page area that isn't split, or
/// over split view's other pane, a hint shows where it would go instead, and letting go puts it
/// there (`crate::panes`). `busy` is a close or menu choice this frame, which wins. Returns the
/// pointer's x while the tab moves along the strip, for scrolling at the strip's edges.
fn tab_drag(
    app: &mut PdfCraftApp,
    ui: &egui::Ui,
    slots: &[(usize, Rect)],
    dragged: Option<(usize, bool)>,
    place: Place,
    busy: bool,
    mirrored: bool,
) -> Option<f32> {
    let (from, released) = dragged?;
    let pos = ui.ctx().pointer_latest_pos()?;
    match app.drop_target(pos, place) {
        TabDrop::Strip => {
            let x = pos.x;
            // Reading order, with x flipped when the tabs read from the right.
            let slots = reading_order(slots, mirrored);
            let flip = |x: f32| if mirrored { -x } else { x };
            let to = drop_index(&slots, from, flip(x));
            if released {
                if !busy {
                    app.move_tab_in_strip(from, &slots, to);
                }
                return None;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if let Some(marker) = drop_marker(&slots, from, to, ui.spacing().item_spacing.x).map(flip) {
                let t = Tokens::get(ui.ctx());
                let span = slots.first().map_or(ui.max_rect().y_range(), |(_, r)| r.y_range());
                // In front of the first tab the gap lies outside the scroll area's clip rect
                // (#2225): keep the whole line inside it.
                let clip = ui.clip_rect();
                let marker = marker.clamp(clip.left() + 1.0, (clip.right() - 1.0).max(clip.left() + 1.0));
                ui.painter().vline(marker, span.shrink(4.0), Stroke::new(2.0, t.accent));
            }
            Some(x)
        }
        target => {
            if !released {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                app.panes.drop_hint = app.drop_hint_rect(target);
            } else if !busy {
                app.drop_tab(from, target);
            }
            None
        }
    }
}

/// The tab strip of split view's second pane, in `strip`: its tabs share the width and, once they
/// reach their narrowest, scroll with arrows either side as in the main strip. They are clicked,
/// closed, moved along and dragged to the other pane as there.
pub(crate) fn pane_tab_strip(app: &mut PdfCraftApp, ui: &mut egui::Ui, strip: Rect, place: Place) {
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_filled(strip, 0.0, t.titlebar);
    ui.painter().hline(strip.x_range(), strip.bottom() - 0.5, Stroke::new(1.0, t.divider));
    let tabs = app.tabs_in(place);
    let front = app.pane_front(place);
    let inner = Rect::from_min_max(strip.min + vec2(6.0, 2.0), strip.max - vec2(6.0, 0.0));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Max)).id_salt(("tab-row", place)));
    let gap = 4.0;
    row.spacing_mut().item_spacing.x = gap;
    let natural: Vec<f32> = tabs.iter().filter_map(|&i| crate::canvas::tab_label(app, i)).map(|name| tab_natural_width(&row, &t, &name)).collect();
    let mut tabs_width = row.available_width();
    let overflow = tabs_overflow(&natural, tabs_width, gap, TAB_MIN_WIDTH);
    if overflow {
        tabs_width = (tabs_width - 2.0 * (TAB_ARROW + gap)).max(0.0);
    }
    let cap = tab_cap(&natural, tabs_width, gap, TAB_MIN_WIDTH);
    // Where the tabs were scrolled to last frame, and how far they can go.
    let scroll_id = row.scope_id().with("pane_tab_scroll");
    let (offset, max_offset) = row.data(|d| d.get_temp::<(f32, f32)>(scroll_id)).unwrap_or((0.0, 0.0));
    let left_clicked = overflow && arrow(&mut row, "chevron-left", offset > 0.5, tl!("Scroll tabs left"));
    // Keyed by document: the front tab is brought into view when it, or the tab count, changes.
    let state = (front.and_then(|i| app.views.get(i)).map(|v| v.id), tabs.len());
    let changed = row.data_mut(|data| {
        let id = scroll_id.with("front");
        let changed = data.get_temp::<(Option<pdfcraft_engine::DocId>, usize)>(id) != Some(state);
        data.insert_temp(id, state);
        changed
    });
    let mut close = None;
    let mut action = None;
    let mut area = egui::ScrollArea::horizontal().id_salt(("pane-tabs", place)).max_width(tabs_width).auto_shrink([true, true]);
    if let Some(x) = row.data_mut(|d| d.remove_temp::<f32>(scroll_id.with("to"))) {
        area = area.horizontal_scroll_offset(x);
    }
    row.style_mut().always_scroll_the_only_direction = true;
    let out = area.show(&mut row, |ui| {
        ui.horizontal_centered(|ui| {
            let mut slots = Vec::with_capacity(tabs.len());
            let mut dragged = None;
            for &i in &tabs {
                let Some(view) = app.views.get(i) else { continue };
                let Some(doc) = app.session.get(view.id) else { continue };
                let Some(name) = crate::canvas::tab_label(app, i) else { continue };
                let dirty = doc.dirty;
                let file = (name != doc.name).then(|| doc.name.clone());
                let id = ui.scope_id().with(("pane-tab", view.view_key()));
                let spec = TabSpec {
                    id,
                    theme: &t,
                    icon: "file-text",
                    name: &name,
                    file: file.as_deref(),
                    dirty,
                    active: front == Some(i),
                    index: i,
                    cap,
                    height: inner.height(),
                    draggable: true,
                };
                let response = tab(ui, spec, &mut close);
                slots.push((i, response.rect));
                if response.dragged() || response.drag_stopped() {
                    dragged = Some((i, response.drag_stopped()));
                }
                if changed && front == Some(i) {
                    response.scroll_to_me(Some(Align::Center));
                }
                response.context_menu(|ui| tab_menu(app, ui, i, &mut action));
                if response.clicked() {
                    app.active = Some(i);
                    app.combine_tab.focused = false;
                }
                // A middle click closes the tab, as in the main strip (#1853).
                if response.middle_clicked() {
                    close = Some(i);
                }
            }
            tab_drag(app, ui, &slots, dragged, place, close.is_some() || action.is_some(), false);
        });
    });
    let max = (out.content_size.x - out.inner_rect.width()).max(0.0);
    row.data_mut(|d| d.insert_temp(scroll_id, (out.state.clamped_offset().x, max)));
    let right_clicked = overflow && arrow(&mut row, "chevron-right", offset < max_offset - 0.5, tl!("Scroll tabs right"));
    let mut scroll_to = None;
    if left_clicked {
        scroll_to = Some((offset - (TAB_MIN_WIDTH + gap)).max(0.0));
    }
    if right_clicked {
        scroll_to = Some((offset + TAB_MIN_WIDTH + gap).min(max_offset));
    }
    if let Some(x) = scroll_to {
        row.data_mut(|d| d.insert_temp(scroll_id.with("to"), x));
        row.ctx().request_repaint();
    }
    if let Some(i) = close
        && let Some(view) = app.views.get(i)
    {
        action.get_or_insert(Action::Close(view.view_key()));
    }
    if let Some(action) = action {
        app.tab_action(action);
    }
}

/// A tab's chrome around its name: the icon on the left, the close button on the right.
const TAB_CHROME: f32 = 64.0;
/// The narrowest a tab shrinks to before the strip scrolls: room for most of a name.
const TAB_MIN_WIDTH: f32 = 180.0;
/// The arrows either side of tabs that don't fit.
const TAB_ARROW: f32 = 24.0;

/// Whether tabs of `natural` widths, `gap` apart, are wider than `budget` even at `min` each.
fn tabs_overflow(natural: &[f32], budget: f32, gap: f32, min: f32) -> bool {
    let narrowest: f32 = natural.iter().map(|w| w.min(min)).sum();
    narrowest + gap * natural.len().saturating_sub(1) as f32 > budget
}

/// How close to either end of a scrolling strip a dragged tab scrolls it, and how far per frame.
const TAB_DRAG_EDGE: f32 = 24.0;
const TAB_DRAG_STEP: f32 = 8.0;

/// Where the tab at `from` lands when dropped with the pointer at `x`: past every other tab
/// whose centre is left of the pointer. `slots` are the tabs' indices and rects, in order.
fn drop_index(slots: &[(usize, Rect)], from: usize, x: f32) -> usize {
    slots.iter().filter(|(i, r)| *i != from && r.center().x < x).count()
}

/// The x of the line marking where the tab at `from` drops at `to`: in the gap before the other
/// tab it lands in front of, or after the last. `None` when it would stay where it is.
fn drop_marker(slots: &[(usize, Rect)], from: usize, to: usize, gap: f32) -> Option<f32> {
    if slots.iter().position(|(i, _)| *i == from) == Some(to) {
        return None;
    }
    let mut others = slots.iter().filter(|(i, _)| *i != from).map(|(_, r)| r);
    match to.checked_sub(1) {
        None => others.next().map(|r| r.left() - gap / 2.0),
        Some(before) => others.nth(before).map(|r| r.right() + gap / 2.0),
    }
}

/// The tabs' slots in reading order, in a space where reading runs left to right: when the tabs
/// read from the right (`mirrored`), their order is reversed and x flipped, so `drop_index` and
/// `drop_marker` serve both directions.
fn reading_order(slots: &[(usize, Rect)], mirrored: bool) -> Vec<(usize, Rect)> {
    if !mirrored {
        return slots.to_vec();
    }
    slots.iter().rev().map(|(i, r)| (*i, Rect::from_x_y_ranges(-r.right()..=-r.left(), r.y_range()))).collect()
}

/// Where a mirrored strip that has just started to scroll goes (`max_offset`, the far end of a
/// scroll area that runs left to right, is where its tabs start to read), and whether it has gone
/// there. Once only, so the user's own scrolling stands; a strip that stops scrolling starts again.
fn mirrored_start(mirrored: bool, max_offset: f32, started: bool) -> (Option<f32>, bool) {
    if !mirrored || max_offset.is_nan() || max_offset <= 0.5 {
        return (None, false);
    }
    if started { (None, true) } else { (Some(max_offset), true) }
}

/// How wide tabs of `natural` widths, each at most `cap`, are laid out `gap` apart.
fn tabs_shown_width(natural: &[f32], cap: Option<f32>, gap: f32) -> f32 {
    let tabs: f32 = natural.iter().map(|w| cap.map_or(*w, |cap| w.min(cap))).sum();
    tabs + gap * natural.len().saturating_sub(1) as f32
}

/// A scroll arrow beside the tabs; dimmed (and inert) at its end. True when clicked.
fn arrow(ui: &mut egui::Ui, icon: &str, enabled: bool, tip: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| icons::button(ui, icon, TAB_ARROW, false, tip)).inner.clicked()
}

/// A tab name, at most 28 characters (longer names end in "…").
fn tab_name(name: &str) -> String {
    if name.chars().count() > 28 { format!("{}…", name.chars().take(27).collect::<String>()) } else { name.to_string() }
}

/// The width a tab takes when nothing has to shrink.
fn tab_natural_width(ui: &egui::Ui, t: &Tokens, name: &str) -> f32 {
    let label = tab_name(name);
    ui.fonts_mut(|f| f.layout_no_wrap(label, theme::medium(13.0), t.text).size().x) + TAB_CHROME
}

/// The widest any tab may be so that tabs of `natural` widths, `gap` apart, fit in `budget`:
/// narrow tabs keep their width and the rest share what is left equally (as browsers do).
/// `None` when every tab fits as it is; never below `min` (then the strip scrolls).
fn tab_cap(natural: &[f32], budget: f32, gap: f32, min: f32) -> Option<f32> {
    let n = natural.len();
    if n == 0 {
        return None;
    }
    let mut left = budget - gap * (n - 1) as f32;
    if natural.iter().sum::<f32>() <= left {
        return None;
    }
    let mut sorted = natural.to_vec();
    sorted.sort_by(f32::total_cmp);
    for (k, w) in sorted.iter().enumerate() {
        let share = left / (n - k) as f32;
        if *w > share {
            return Some(share.max(min));
        }
        left -= w;
    }
    None
}

/// Draw one tab with its icon, elided label, close button and unsaved dot; records a close request and
/// returns the tab response for drag handling.
struct TabSpec<'a> {
    id: egui::Id,
    theme: &'a Tokens,
    icon: &'a str,
    name: &'a str,
    file: Option<&'a str>,
    dirty: bool,
    active: bool,
    index: usize,
    cap: Option<f32>,
    height: f32,
    draggable: bool,
}

fn tab(ui: &mut egui::Ui, spec: TabSpec<'_>, close: &mut Option<usize>) -> egui::Response {
    let TabSpec { id, theme: t, icon, name, file, dirty, active, index, cap, height, draggable } = spec;
    let font = theme::medium(13.0);
    let mut label = tab_name(name);
    // A shrunk tab shows as much of its name as fits (the tooltip has all of it).
    if let Some(cap) = cap {
        let room = (cap - TAB_CHROME).max(0.0);
        label = crate::panels::ellipsized_prefix(&label, |s| crate::bidi::layout_ltr(ui, s.to_owned(), font.clone(), t.text).size().x <= room);
    }
    // Logical text, laid out explicitly left to right: the fork shapes and reorders it once,
    // and an Arabic file name keeps its extension at the visual end. AccessKit names stay logical.
    let label_color = if active { t.text } else { t.text_muted };
    let label_galley = crate::bidi::layout_ltr(ui, label.clone(), font.clone(), label_color);
    let text_w = label_galley.size().x;
    let width = cap.map_or(text_w + TAB_CHROME, |cap| (text_w + TAB_CHROME).min(cap));
    // Full strip height so the active tab sits on the mode bar instead of floating in the title bar.
    let height = ui.available_height().max(height);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let a11y = if dirty { format!("{name} (edited)") } else { name.to_string() };
    let sense = if draggable { Sense::click_and_drag() } else { Sense::click() };
    let resp = craft_ui::tabs::Tab::new(id, &a11y, active).sense(sense).focus_stroke(Stroke::new(1.0, t.accent)).show_at(ui, rect, |ui, resp| {
        let press = theme::Press::track(ui, resp);
        let bg = if active {
            press.fill(t.chrome, t.chrome.lerp_to_gamma(t.hover, 0.65), t.hover)
        } else {
            press.fill(Color32::TRANSPARENT, t.hover, t.pressed)
        };
        if bg.a() > 0 {
            ui.painter().rect_filled(rect, CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, bg);
        }
        icons::paint(
            ui,
            Rect::from_min_size(rect.min + vec2(6.0, (height - 16.0) / 2.0), vec2(16.0, 16.0)),
            icon,
            15.0,
            if active { t.accent } else { t.text_muted },
        );
        ui.painter().galley(rect.min + vec2(28.0, (rect.height() - label_galley.size().y) / 2.0), label_galley.clone(), label_color);
    });
    let x_rect = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), vec2(20.0, 20.0));
    let x = ui.interact(x_rect, id.with("close"), Sense::click());
    let x_press = theme::Press::track(ui, &x);
    x_press.wash(ui, x_rect, 4, false);
    // Unsaved changes: a dot where the close button sits, until the tab is hovered.
    if dirty && !resp.hovered() && !x.hovered() {
        ui.painter().circle_filled(x_rect.center(), 4.0, if active { t.text } else { t.text_muted });
    } else if active || resp.hovered() || x.hovered() {
        icons::paint(ui, x_rect.translate(x_press.offset()), "x", 13.0, t.text_muted);
    }
    if theme::hand(x).clicked() {
        *close = Some(index);
    }
    let shown = match file {
        Some(file) => format!("{name}\n{file}"),
        None => name.to_string(),
    };
    theme::hand(resp).on_hover_text(if dirty { crate::i18n::fmt(tl!("{name} — unsaved changes"), &[("name", &shown)]) } else { shown })
}

/// Width the buttons at the right of the mode bar and their gaps take: info, undo, redo, save,
/// print and the rail toggle, the 4 pt `item_spacing` after each, and the 8 pt spacer.
const MODE_BAR_RIGHT: f32 = 8.0 * 32.0 + 8.0 * 1.0 + 4.0;
/// Narrowest Find text field the mode bar shows; below it the field is left out.
const MODE_BAR_FIND_MIN: f32 = 110.0;
/// About what folding the navigation cluster saves: level 1 drops four buttons for one ⋯;
/// level 2 another three and a divider.
const NAV_FOLD_1: f32 = 3.0 * 29.0;
const NAV_FOLD_2: f32 = NAV_FOLD_1 + 3.0 * 29.0 + 9.0;
/// Where the page navigation cluster's measured width is kept between frames.
const NAV_WIDTH_KEY: &str = "pedeep-nav-cluster-width";
/// Whether the mode bar drew the Find text field this frame (the canvas then hides its own).
pub(crate) const TOP_FIND_KEY: &str = "pedeep-top-find";

/// The mode bar: menus, the workspace tabs, the page navigation cluster in the middle, the
/// split Find text | Find tools field, and the document buttons.
pub fn mode_bar(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    // The document in the active tab may hide the menu or the tools (`crate::viewer_prefs`).
    let hidden = app.hidden_interface();
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(TOP_FIND_KEY), false));
    if crate::is_compact(ui.ctx()) {
        compact_top_bar(app, ui, &t, hidden.toolbar);
        return;
    }
    egui::Panel::top("mode_bar")
        .exact_size(48.0)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(10, 0)).stroke(Stroke::new(1.0, t.divider)))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let row = ui.max_rect();
                ui.spacing_mut().item_spacing.x = 2.0;
                // The menus, unless the native macOS menu bar has them or the document hides them.
                if app.native_menu.is_none() && !hidden.menubar {
                    app.menu_bar_ui(ui);
                    ui.add_space(6.0);
                    ui.painter().vline(ui.cursor().left(), ui.max_rect().y_range().shrink(12.0), Stroke::new(1.0, t.divider));
                    ui.add_space(10.0);
                }
                if hidden.toolbar {
                    return;
                }
                let modes = [(Mode::AllTools, "All tools"), (Mode::Edit, "Edit"), (Mode::Convert, "Convert"), (Mode::Sign, "E-Sign")];
                let has_doc = app.active.is_some();
                // The cluster's full width (measured when last shown whole) and what folding saves.
                let nav_w = ui.data(|d| d.get_temp::<f32>(egui::Id::new(NAV_WIDTH_KEY))).unwrap_or(520.0);
                let nav_min = (nav_w - NAV_FOLD_2).max(200.0);
                // The cluster whole comes first: the Find text field shrinks, then goes, before it folds.
                let nav_need = if has_doc { nav_w + 12.0 } else { 0.0 };
                // A tab opens its panel; a second click on the tab already open closes the panel.
                let pick = |app: &mut PdfCraftApp, mode: Mode| {
                    if app.mode == mode && app.left_open {
                        app.left_open = false;
                    } else {
                        app.switch_mode(mode, true);
                        app.left_open = true;
                    }
                };
                // The four tabs always side by side (no folding into a menu).
                for (mode, label) in modes {
                    if widgets::mode_tab(ui, tl!(label), app.mode == mode).clicked() {
                        pick(app, mode);
                    }
                }
                let left = ui.available_width();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    ui.add_enabled_ui(has_doc, |ui| {
                        let tip = crate::commands::command_tip(ui.ctx(), tl!("Print ({key})"), "print.dialog");
                        // A document that forbids printing says so here, before the dialog (#2669).
                        let may_print = !has_doc || pdfcraft_engine::commands::command("print.dialog").is_some_and(|c| app.command_enabled(c));
                        let mut print = ui.add_enabled_ui(may_print, |ui| icons::button(ui, "printer", 32.0, false, &tip)).inner;
                        if !may_print {
                            print = print.on_disabled_hover_text(crate::print_refused());
                        }
                        if print.clicked() {
                            app.run_command("print.dialog");
                        }
                        let tip = crate::commands::command_tip(ui.ctx(), tl!("Save ({key})"), "file.save");
                        if icons::button(ui, "save", 32.0, false, &tip).clicked() {
                            app.run_command("file.save");
                        }
                        // Right to left: Redo first, so the row reads Undo, Redo, Save.
                        let tip = crate::commands::command_tip(ui.ctx(), tl!("Redo ({key})"), "edit.redo");
                        if icons::button(ui, "redo-2", 32.0, false, &tip).clicked() {
                            app.run_command("edit.redo");
                        }
                        let tip = crate::commands::command_tip(ui.ctx(), tl!("Undo ({key})"), "edit.undo");
                        if icons::button(ui, "undo-2", 32.0, false, &tip).clicked() {
                            app.run_command("edit.undo");
                        }
                        // The whole page in view goes to Paint; each save there updates it here.
                        let paint_tip = if cfg!(windows) { tl!("Edit page in Paint") } else { tl!("Edit page in image editor") };
                        if icons::button(ui, "brush", 32.0, false, paint_tip).clicked()
                            && let Some(page) = app.active.and_then(|i| app.views.get(i)).map(|v| v.current)
                        {
                            app.edit_page_externally(page);
                        }
                        // Edit page: into Edit (text & images), or out of it again.
                        let editing = app.mode == Mode::Edit;
                        let tip = if editing { tl!("Stop editing the page (Esc)") } else { tl!("Edit page") };
                        if icons::button(ui, "file-pen-line", 32.0, editing, tip).clicked() {
                            if editing {
                                if matches!(app.quick_tool, crate::QuickTool::EditText | crate::QuickTool::AddText) {
                                    app.put_down_edit_text();
                                }
                                app.switch_mode(Mode::AllTools, true);
                            } else {
                                app.switch_mode(Mode::Edit, true);
                                app.left_open = true;
                            }
                        }
                        let tip = crate::commands::command_tip(ui.ctx(), tl!("Document properties ({key})"), "file.properties");
                        if icons::button(ui, "info", 32.0, false, &tip).clicked() {
                            app.dialog = Some(Dialog::Properties(PropsTab::Description));
                        }
                    });
                    ui.add_space(4.0);
                    let search_w = (left - MODE_BAR_RIGHT - nav_need).clamp(0.0, 420.0);
                    // Find tools and commands: a button. Find text: a field, when there is room.
                    let tip = crate::commands::command_tip(ui.ctx(), tl!("Find tools and commands ({key})"), "view.palette");
                    if icons::button(ui, "search", 32.0, false, &tip).clicked() {
                        app.palette_open = true;
                    }
                    let find_w = (search_w - 36.0).min(150.0);
                    if find_w >= MODE_BAR_FIND_MIN {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(TOP_FIND_KEY), true));
                        find_box(app, ui, &t, find_w);
                    }
                    // The page navigation cluster, centred on the bar in the room that is left.
                    if has_doc {
                        let free = ui.available_rect_before_wrap();
                        let room = free.width() - 16.0;
                        let level = if room >= nav_w {
                            0
                        } else if room >= nav_w - NAV_FOLD_1 {
                            1
                        } else {
                            2
                        };
                        let nav_w = match level {
                            0 => nav_w,
                            1 => nav_w - NAV_FOLD_1,
                            _ => nav_min,
                        };
                        let lo = free.left() + 8.0;
                        let hi = (free.right() - 8.0 - nav_w).max(lo);
                        let x = (row.center().x - nav_w / 2.0).clamp(lo, hi);
                        let rect = Rect::from_min_size(egui::pos2(x, free.top()), vec2(nav_w.min((free.right() - x).max(0.0)), free.height()));
                        let shown = ui
                            .scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| {
                                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                                nav_cluster(app, ui, &t, level)
                            })
                            .inner;
                        if shown > 0.0 {
                            // Kept as the whole cluster's width, whatever level was shown.
                            let full = shown + [0.0, NAV_FOLD_1, NAV_FOLD_2][usize::from(level)];
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(NAV_WIDTH_KEY), full));
                        }
                    }
                });
            });
        });
}

/// Compact top bar (`< 700 px`): All tools button, ellipsized file name, Save, and a "⋯" menu for
/// navigation, Find text, Paint/image editor, and the remaining chrome actions.
fn compact_top_bar(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, hide_toolbar: bool) {
    let touch = crate::COMPACT_TOUCH;
    egui::Panel::top("mode_bar")
        .exact_size(52.0)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(8, 0)).stroke(Stroke::new(1.0, t.divider)))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if hide_toolbar {
                    return;
                }
                // All tools sits where the Menu button was. It shows the expanded All tools view
                // over the page (the side panes are not drawn in a window this narrow) and a
                // second press puts it away.
                let showing = app.mode == Mode::AllTools && app.all_tools_full;
                if widgets::compact_mode_tab(ui, tl!("All tools"), showing).clicked() {
                    if showing {
                        app.all_tools_full = false;
                    } else {
                        app.expand_all_tools();
                    }
                }
                let has_doc = app.active.is_some();
                let right_w = 2.0 * touch + 2.0 * ui.spacing().item_spacing.x;
                let name_w = (ui.available_width() - right_w).max(0.0);
                let doc_title = app
                    .active
                    .and_then(|i| {
                        let name = crate::canvas::tab_label(app, i)?;
                        let dirty = app.has_unsaved_work(i);
                        Some(if dirty { format!("{name} •") } else { name })
                    })
                    .or_else(|| app.combine_showing().then(|| tl!("Combine files").to_owned()))
                    .unwrap_or_else(|| "PeDeEp".to_owned());
                let font = theme::medium(14.0);
                let shown = crate::panels::ellipsized_prefix(&doc_title, |s| {
                    crate::bidi::layout_ltr(ui, s.to_owned(), font.clone(), t.text).size().x <= name_w
                });
                let galley = crate::bidi::layout_ltr(ui, shown, font, t.text);
                let (name_rect, _) = ui.allocate_exact_size(vec2(name_w, touch), Sense::hover());
                let text_pos = egui::pos2(name_rect.left(), name_rect.center().y - galley.size().y / 2.0);
                ui.painter().with_clip_rect(name_rect).galley(text_pos, galley, t.text);

                ui.add_enabled_ui(has_doc, |ui| {
                    let tip = crate::commands::command_tip(ui.ctx(), tl!("Save ({key})"), "file.save");
                    if icons::button(ui, "save", touch, false, &tip).clicked() {
                        app.run_command("file.save");
                    }
                });
                let more = icons::button(ui, "ellipsis", touch, false, tl!("More tools"));
                egui::Popup::menu(&more).show(|ui| {
                    ui.set_min_width(240.0);
                    compact_more_menu(app, ui, t);
                });
            });
        });
}

/// Overflow menu ("⋯") for the compact top bar: page navigation, zoom, display, Find text,
/// Paint/image editor, Undo/Redo, Print, Properties, Open, Home, and theme/preferences.
fn compact_more_menu(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let mut page_display: Option<&'static str> = None;
    let mut run_cmd: Option<&'static str> = None;
    let mut open_find = false;
    let mut edit_paint_page: Option<usize> = None;
    let mut open_props = false;

    if let Some((index, id)) = app.active_ids() {
        let page_count = app.session.get(id).map_or(0, |d| d.info.pages.len());
        if let Some(view) = app.views.get_mut(index) {
            let shown = if view.current < page_count { view.current + 1 } else { page_count };
            let page_header = crate::i18n::fmt(tl!("Page {p} of {n}"), &[("p", &shown.to_string()), ("n", &page_count.to_string())]);
            let zoom_pct = format!("{:.0}%", view.zoom * 100.0);
            ui.label(egui::RichText::new(format!("{page_header} · {zoom_pct}")).color(t.text_faint).small());
            if ui.button(tl!("Previous page")).clicked() {
                view.step_page(false);
                ui.close();
            }
            if ui.button(tl!("Next page")).clicked() {
                view.step_page(true);
                ui.close();
            }
            if ui.add_enabled(!view.back.is_empty(), egui::Button::new(tl!("Previous view"))).clicked() {
                view.view_history(false);
                ui.close();
            }
            if ui.add_enabled(!view.forward.is_empty(), egui::Button::new(tl!("Next view"))).clicked() {
                view.view_history(true);
                ui.close();
            }
            ui.separator();
            if ui.button(tl!("Zoom in")).clicked() {
                view.zoom_step(true);
                ui.close();
            }
            if ui.button(tl!("Zoom out")).clicked() {
                view.zoom_step(false);
                ui.close();
            }
            let fit_label = if view.fit == Fit::Width { tl!("Fit page") } else { tl!("Fit width") };
            if ui.button(fit_label).clicked() {
                view.fit = if view.fit == Fit::Width { Fit::Page } else { Fit::Width };
                view.goto = Some((view.current, 0.0));
                ui.close();
            }
            if ui.button(tl!("Rotate view clockwise")).clicked() {
                view.rotate_view(true);
                ui.close();
            }
            ui.menu_button(tl!("Page display"), |ui| {
                ui.set_min_width(220.0);
                if let Some(cmd) = rail_view_menu(ui, view) {
                    page_display = Some(cmd);
                }
            });
            ui.separator();
            if ui.add(egui::Button::selectable(app.quick_tool == QuickTool::Select, tl!("Select"))).clicked() {
                app.quick_tool = QuickTool::Select;
                ui.close();
            }
            if ui.add(egui::Button::selectable(app.quick_tool == QuickTool::Hand, tl!("Hand"))).clicked() {
                app.quick_tool = QuickTool::Hand;
                ui.close();
            }
            ui.separator();
            if ui.button(tl!("Find text")).clicked() {
                open_find = true;
                ui.close();
            }
            if ui.button(tl!("Find tools and commands")).clicked() {
                app.palette_open = true;
                ui.close();
            }
            ui.separator();
            let paint_label = if cfg!(windows) { tl!("Edit page in Paint") } else { tl!("Edit page in image editor") };
            if ui.button(paint_label).clicked() {
                edit_paint_page = Some(view.current);
                ui.close();
            }
            if ui.button(tl!("Undo")).clicked() {
                run_cmd = Some("edit.undo");
                ui.close();
            }
            if ui.button(tl!("Redo")).clicked() {
                run_cmd = Some("edit.redo");
                ui.close();
            }
            let may_print = pdfcraft_engine::commands::command("print.dialog").is_some_and(|c| app.command_enabled(c));
            if ui.add_enabled(may_print, egui::Button::new(tl!("Print"))).clicked() {
                run_cmd = Some("print.dialog");
                ui.close();
            }
            if ui.button(tl!("Document properties")).clicked() {
                open_props = true;
                ui.close();
            }
            ui.separator();
        }
    } else if ui.button(tl!("Find tools and commands")).clicked() {
        app.palette_open = true;
        ui.close();
    }

    if let Some(cmd) = page_display {
        app.execute(cmd);
    }
    if open_find && let Some(view) = app.active.and_then(|i| app.views.get_mut(i)) {
        view.find.get_or_insert_with(Default::default).focus = true;
    }
    if let Some(page) = edit_paint_page {
        app.edit_page_externally(page);
    }
    if let Some(cmd) = run_cmd {
        app.run_command(cmd);
    }
    if open_props {
        app.dialog = Some(Dialog::Properties(PropsTab::Description));
    }

    if ui.button(tl!("Open")).clicked() {
        app.open_dialog();
        ui.close();
    }
    if ui.button(tl!("Home")).clicked() {
        app.active = None;
        app.combine_tab.focused = false;
        ui.close();
    }
    if app.views.len() > 1 {
        ui.menu_button(tl!("Open files"), |ui| {
            let mut pick = None;
            for i in 0..app.views.len() {
                if let Some(name) = crate::canvas::tab_label(app, i)
                    && ui.add(egui::Button::selectable(app.active == Some(i), name)).clicked()
                {
                    pick = Some(i);
                    ui.close();
                }
            }
            if let Some(i) = pick {
                app.active = Some(i);
                app.combine_tab.focused = false;
            }
        });
    }
    if ui.button(tl!("Preferences")).clicked() {
        app.execute("app.preferences");
        ui.close();
    }
    let theme_label = match app.theme_preference {
        ThemePreference::System => tl!("Use system setting"),
        ThemePreference::Light => tl!("Light gray"),
        ThemePreference::Dark => tl!("Dark gray"),
    };
    if ui.button(format!("{}: {theme_label}", tl!("Display theme"))).clicked() {
        app.execute(match app.theme_preference {
            ThemePreference::System => "view.theme.light",
            ThemePreference::Light => "view.theme.dark",
            ThemePreference::Dark => "view.theme.system",
        });
        ui.close();
    }
}

/// Compact bottom bar (`< 700 px`): the view controls in one centred row, each at least as tall
/// compact: fit page / fit width, zoom out, the zoom field and its presets, zoom in,
/// previous view, previous page, the page field, next page, next view, and a zoom slider. The row
/// scrolls sideways when the window is narrower than it.
pub fn compact_bottom_bar(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    // With no document there is nothing to steer.
    let Some((index, id)) = app.active_ids() else { return };
    let Some(doc) = app.session.get(id) else { return };
    let page_count = doc.info.pages.len();
    let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
    egui::Panel::bottom("compact_mode_bar")
        .exact_size(40.0)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(6, 3)).stroke(Stroke::new(1.0, t.divider)))
        .show(ui, |ui| {
            let Some(view) = app.views.get_mut(index) else { return };
            // The row's width as last drawn: what is left of the bar, halved, goes in front.
            let width_key = egui::Id::new("pedeep-compact-view-row-width");
            let avail = ui.available_width();
            let known = ui.data(|d| d.get_temp::<f32>(width_key));
            if known.is_none() {
                ui.ctx().request_repaint();
            }
            let row_w = known.unwrap_or(avail);
            ui.style_mut().always_scroll_the_only_direction = true;
            egui::ScrollArea::horizontal()
                .id_salt("compact_mode_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        const B: f32 = 30.0;
                        ui.spacing_mut().item_spacing.x = 0.0;
                        // The fields and the slider's handle share one height, below the buttons'.
                        const FIELD_H: f32 = 20.0;
                        // The slider's handle is 0.8 of its height across.
                        ui.spacing_mut().interact_size.y = FIELD_H * 1.25;
                        let divider = |ui: &mut egui::Ui| {
                            ui.add_space(5.0);
                            ui.painter().vline(ui.cursor().left(), ui.max_rect().y_range().shrink(8.0), Stroke::new(1.0, t.divider));
                            ui.add_space(6.0);
                        };
                        ui.add_space(((avail - row_w) / 2.0).max(0.0));
                        let start = ui.cursor().left();
                        // Not `columns-2` while fitting the page: that is the two-page view's icon.
                        let fit_icon = if view.fit == Fit::Width { "maximize" } else { "maximize-2" };
                        if icons::button(ui, fit_icon, B, false, tl!("Toggle fit page / fit width")).clicked() {
                            view.fit = if view.fit == Fit::Width { Fit::Page } else { Fit::Width };
                            view.goto = Some((view.current, 0.0));
                        }
                        divider(ui);
                        let tip = crate::commands::key_tip(ui.ctx(), tl!("Zoom out ({key})"), crate::commands::ZOOM_OUT);
                        if icons::button(ui, "zoom-out", B, false, &tip).clicked() {
                            view.zoom_step(false);
                        }
                        zoom_field(ui, &t, view, FIELD_H);
                        let tip = crate::commands::key_tip(ui.ctx(), tl!("Zoom in ({key})"), crate::commands::ZOOM_IN);
                        if icons::button(ui, "zoom-in", B, false, &tip).clicked() {
                            view.zoom_step(true);
                        }
                        divider(ui);
                        let tip = format!("{} ({})", tl!("Previous view"), crate::commands::shortcut_label(ui.ctx(), crate::commands::PREV_VIEW));
                        if ui.add_enabled_ui(!view.back.is_empty(), |ui| icons::button(ui, "chevron-left", B, false, &tip)).inner.clicked() {
                            view.view_history(false);
                        }
                        if icons::button(ui, "chevron-up", B, false, tl!("Previous page")).clicked() {
                            view.step_page(false);
                        }
                        page_field(ui, &t, view, &labels, page_count, FIELD_H);
                        if icons::button(ui, "chevron-down", B, false, tl!("Next page")).clicked() {
                            view.step_page(true);
                        }
                        let tip = format!("{} ({})", tl!("Next view"), crate::commands::shortcut_label(ui.ctx(), crate::commands::NEXT_VIEW));
                        if ui.add_enabled_ui(!view.forward.is_empty(), |ui| icons::button(ui, "chevron-right", B, false, &tip)).inner.clicked() {
                            view.view_history(true);
                        }
                        divider(ui);
                        // Zoom slider: 10 % to 800 %, evenly spread by ratio like the zoom steps.
                        let mut zoom = view.zoom.clamp(0.1, 8.0);
                        ui.spacing_mut().slider_width = 110.0;
                        let slider = ui.add(egui::Slider::new(&mut zoom, 0.1..=8.0).logarithmic(true).show_value(false));
                        ui.ctx().accesskit_node_builder(slider.id, |node| node.set_label(tl!("Zoom")));
                        if slider.changed() {
                            view.set_zoom(zoom);
                        }
                        let width = ui.cursor().left() - start;
                        ui.data_mut(|d| d.insert_temp(width_key, width));
                    });
                });
        });
}

/// The Find text field in a rounded box `width` wide.
fn find_box(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(16), t.field, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let inner = Rect::from_min_max(rect.min + vec2(10.0, 0.0), rect.max - vec2(6.0, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    find_text_field(app, &mut child, t);
}

/// The Find text field of the mode bar, bound to the active tab's search: typing searches, Enter
/// and Shift+Enter step through the matches, Escape ends the search.
fn find_text_field(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens) {
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.add(icons::image("file-search", 15.0, t.text_muted));
    let Some(index) = app.active else {
        let mut none = String::new();
        ui.add_enabled(
            false,
            egui::TextEdit::singleline(&mut none).hint_text(tl!("Find text")).frame(egui::Frame::NONE).desired_width(ui.available_width()),
        );
        return;
    };
    let pages = app.active_ids().and_then(|(_, id)| app.session.get(id)).map_or(0, |d| d.info.pages.len());
    let Some(view) = app.views.get_mut(index) else { return };
    let searched = view.texts.len() + view.text_failed.len();
    let status = match view.find.as_ref() {
        Some(f) if !f.query.trim().is_empty() => {
            if f.matches.is_empty() {
                if searched < pages { tl!("Searching…").to_string() } else { tl!("No matches").to_string() }
            } else {
                let more = if searched < pages { "+" } else { "" };
                format!("{}/{}{more}", f.current.map_or(0, |c| c + 1), f.matches.len())
            }
        }
        _ => String::new(),
    };
    let font = theme::regular(11.5);
    let status_w = if status.is_empty() { 0.0 } else { widgets::text_width(ui, &status, &font) + 4.0 };
    let id = view.find_input_id();
    let mut query = view.find.as_ref().map_or_else(String::new, |f| f.query.clone());
    let edit = egui::TextEdit::singleline(&mut query)
        .id(id)
        .hint_text(tl!("Find text"))
        .frame(egui::Frame::NONE)
        .desired_width((ui.available_width() - status_w - 26.0).max(30.0));
    let r = ui.add(edit).accessible_name(tl!("Find text"));
    if let Some(f) = view.find.as_mut() {
        widgets::focus_selecting_all(ui, &r, &f.query, &mut f.focus);
    }
    if r.changed() {
        view.find.get_or_insert_with(Default::default).query = query.clone();
    }
    let mut step = None;
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !query.trim().is_empty() {
        view.find.get_or_insert_with(Default::default);
        step = Some(!ui.input(|i| i.modifiers.shift));
        r.request_focus();
    }
    if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        view.find = None;
    }
    if !status.is_empty() {
        ui.label(egui::RichText::new(status).font(font).color(t.text_muted));
    }
    if let Some(f) = view.find.as_mut() {
        let opts = icons::button(ui, "settings-2", 22.0, f.case_sensitive || f.whole_words, tl!("Find options"));
        egui::Popup::menu(&opts).show(|ui| {
            let a = ui.add(widgets::checkbox(&mut f.whole_words, tl!("Whole words only"))).changed();
            let b = ui.add(widgets::checkbox(&mut f.case_sensitive, tl!("Case-sensitive"))).changed();
            if a || b {
                // Search again with the new options.
                f.case_query.clear();
            }
        });
    }
    if view.find.as_ref().is_some_and(|f| f.query != f.case_query) {
        view.rerun_find();
    }
    if let Some(forward) = step {
        view.find_step(forward);
    }
}

/// The page tools that were at the foot of the rail, in a row: Select and Hand, page display, rotate,
/// fit | zoom | view history and page navigation. Returns the width it took.
/// `level` folds it for narrower windows: 0 shows everything; 1 drops the zoom −/+ and the view
/// history buttons (the zoom field and its presets stay); 2 also moves page display, rotate and
/// fit into a ⋯ menu, with the view history.
/// The zoom field (type a percentage and press Enter) and its presets menu.
fn zoom_field(ui: &mut egui::Ui, t: &Tokens, view: &mut DocView, field_h: f32) {
    let zoom_id = egui::Id::unique("zoom-input");
    let draft = zoom_id.with("draft");
    let mut typed = ui.data(|d| d.get_temp::<String>(draft)).unwrap_or_else(|| format!("{:.0}%", view.zoom * 100.0));
    let edit = egui::TextEdit::singleline(&mut typed)
        .id(zoom_id)
        .align(egui::Align2::CENTER_CENTER)
        .font(theme::medium(12.0))
        .text_color(t.text)
        .frame(egui::Frame::NONE)
        .margin(RAIL_FIELD_MARGIN);
    let r = rail_field(ui, t, edit, field_h).on_hover_text(tl!("Zoom — type a percentage and press Enter"));
    ui.ctx().accesskit_node_builder(zoom_id, |node| node.set_label(tl!("Zoom")));
    if r.gained_focus() {
        let mut state = egui::TextEdit::load_state(ui.ctx(), zoom_id).unwrap_or_default();
        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(typed.chars().count()));
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), zoom_id);
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(draft, typed.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(draft));
        if r.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && let Some(zoom) = DocView::parse_zoom_percent(&typed)
        {
            view.set_zoom(zoom);
        }
    }
    // Zoom presets, with 80, 85 and 90 % among them.
    let presets = icons::button(ui, "chevron-down", 18.0, false, tl!("Zoom presets"));
    egui::Popup::menu(&presets).show(|ui| {
        ui.set_min_width(90.0);
        for pct in [50u16, 75, 80, 85, 90, 100, 110, 125, 150, 200, 300, 400] {
            let on = (view.zoom * 100.0).round() as u16 == pct;
            if ui.add(egui::Button::selectable(on, format!("{pct}%"))).clicked() {
                view.set_zoom(f32::from(pct) / 100.0);
                ui.close();
            }
        }
    });
}

/// The current page field, with the page count after it.
fn page_field(ui: &mut egui::Ui, t: &Tokens, view: &mut DocView, labels: &[String], page_count: usize, field_h: f32) {
    let page_input_id = view.page_input_id();
    // Consume replacement selection once, including when the editor has lost focus.
    let reselect = std::mem::take(&mut view.page_input_reselect);
    // Navigation updates the idle display, never the text being edited.
    if !ui.memory(|m| m.has_focus(page_input_id)) {
        view.page_input = view.current_page_label(labels.get(view.current).map(String::as_str));
    } else if reselect {
        let mut state = egui::TextEdit::load_state(ui.ctx(), page_input_id).unwrap_or_default();
        let end = egui::text::CCursor::new(view.page_input.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
        state.store(ui.ctx(), page_input_id);
    }
    let edit = egui::TextEdit::singleline(&mut view.page_input)
        .id(page_input_id)
        .align(egui::Align2::CENTER_CENTER)
        .font(theme::medium(12.0))
        .frame(egui::Frame::NONE)
        .margin(RAIL_FIELD_MARGIN);
    let r = rail_field(ui, t, edit, field_h)
        .on_hover_text(tl!("Current page — type a page number or label (such as iv) and press Enter"))
        .accessible_name(tl!("Current page"));
    if r.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            // A page label first (logical page numbers, as Acrobat), then a number.
            let typed = view.page_input.clone();
            view.go_to_typed(&typed, &labels);
        }
        view.page_input = view.current_page_label(labels.get(view.current).map(String::as_str));
    }
    let position = page_position(view.current, page_count, labels.get(view.current).map_or("", String::as_str));
    let shown = if view.current < page_count { view.current + 1 } else { page_count };
    let of = crate::i18n::fmt(tl!("Page {p} of {n}"), &[("p", &shown.to_string()), ("n", &page_count.to_string())]);
    let position = if position.contains('/') { format!("({position})") } else { format!("/ {position}") };
    ui.label(egui::RichText::new(position).font(theme::regular(12.0)).color(t.text_muted)).on_hover_text(of);
}

fn nav_cluster(app: &mut PdfCraftApp, ui: &mut egui::Ui, t: &Tokens, level: u8) -> f32 {
    let Some((index, id)) = app.active_ids() else { return 0.0 };
    let Some(doc) = app.session.get(id) else { return 0.0 };
    let page_count = doc.info.pages.len();
    let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
    let start = ui.cursor().left();
    let mut page_display = None;
    ui.spacing_mut().item_spacing.x = 1.0;
    // Show or hide the navigation rail; it stays reachable here when hidden.
    let on_right = app.side_panels.rail_on_right();
    let tip = if app.rail_hidden { tl!("Show navigation rail") } else { tl!("Hide navigation rail") };
    if icons::button(ui, if on_right { "panel-right" } else { "panel-left" }, 28.0, !app.rail_hidden, tip).clicked() {
        app.rail_hidden = !app.rail_hidden;
    }
    // Select and Hand, moved here from the rail.
    crate::hotbar::pointer_tool_buttons(ui, app, 28.0);
    ui.add_space(4.0);
    ui.painter().vline(ui.cursor().left(), ui.max_rect().y_range().shrink(14.0), Stroke::new(1.0, t.divider));
    ui.add_space(5.0);
    let Some(view) = app.views.get_mut(index) else { return 0.0 };
    let divider = |ui: &mut egui::Ui| {
        ui.add_space(4.0);
        ui.painter().vline(ui.cursor().left(), ui.max_rect().y_range().shrink(14.0), Stroke::new(1.0, t.divider));
        ui.add_space(5.0);
    };
    const B: f32 = 28.0;
    // Page navigation comes first, left of Page display: Previous view, Previous page, the page
    // field, Next page, Next view. History is distinct from stepping to the adjacent page, and
    // belongs to this tab.
    let tip = format!("{} ({})", tl!("Previous view"), crate::commands::shortcut_label(ui.ctx(), crate::commands::PREV_VIEW));
    if level == 0 && ui.add_enabled_ui(!view.back.is_empty(), |ui| icons::button(ui, "chevron-left", B, false, &tip)).inner.clicked() {
        view.view_history(false);
    }
    if icons::button(ui, "chevron-up", B, false, tl!("Previous page")).clicked() {
        view.step_page(false);
    }
    page_field(ui, t, view, &labels, page_count, RAIL_FIELD_SIZE[1]);
    if icons::button(ui, "chevron-down", B, false, tl!("Next page")).clicked() {
        view.step_page(true);
    }
    let tip = format!("{} ({})", tl!("Next view"), crate::commands::shortcut_label(ui.ctx(), crate::commands::NEXT_VIEW));
    if level == 0 && ui.add_enabled_ui(!view.forward.is_empty(), |ui| icons::button(ui, "chevron-right", B, false, &tip)).inner.clicked() {
        view.view_history(true);
    }
    divider(ui);
    if level < 2 {
        let tip = crate::i18n::fmt(tl!("Page display: {layout}"), &[("layout", tl!(view.layout.label()))]);
        let resp = icons::button(ui, view.layout.icon(), B, false, &tip);
        page_display = egui::Popup::menu(&resp)
            .show(|ui| {
                ui.set_min_width(220.0);
                rail_view_menu(ui, view)
            })
            .and_then(|r| r.inner)
            .or(page_display);
        let tip = crate::commands::key_tip(ui.ctx(), tl!("Rotate view clockwise ({key})"), crate::commands::ROTATE_CW);
        if icons::button(ui, "rotate-cw", B, false, &tip).clicked() {
            view.rotate_view(true);
        }
        // Not `columns-2` while fitting the page: that is the two-page view's icon.
        let fit_icon = if view.fit == Fit::Width { "maximize" } else { "maximize-2" };
        if icons::button(ui, fit_icon, B, false, tl!("Toggle fit page / fit width")).clicked() {
            view.fit = if view.fit == Fit::Width { Fit::Page } else { Fit::Width };
            view.goto = Some((view.current, 0.0));
        }
        divider(ui);
    }
    let tip = crate::commands::key_tip(ui.ctx(), tl!("Zoom out ({key})"), crate::commands::ZOOM_OUT);
    if level == 0 && icons::button(ui, "zoom-out", B, false, &tip).clicked() {
        view.zoom_step(false);
    }
    zoom_field(ui, t, view, RAIL_FIELD_SIZE[1]);
    let tip = crate::commands::key_tip(ui.ctx(), tl!("Zoom in ({key})"), crate::commands::ZOOM_IN);
    if level == 0 && icons::button(ui, "zoom-in", B, false, &tip).clicked() {
        view.zoom_step(true);
    }
    // Folded away: what no longer fits, in one menu.
    if level >= 1 {
        let more = icons::button(ui, "ellipsis", B, false, tl!("More view tools"));
        egui::Popup::menu(&more).show(|ui| {
            ui.set_min_width(220.0);
            if ui.add_enabled(!view.back.is_empty(), egui::Button::new(tl!("Previous view"))).clicked() {
                view.view_history(false);
            }
            if ui.add_enabled(!view.forward.is_empty(), egui::Button::new(tl!("Next view"))).clicked() {
                view.view_history(true);
            }
            if level >= 2 {
                ui.separator();
                if ui.button(tl!("Rotate view clockwise")).clicked() {
                    view.rotate_view(true);
                }
                let fit = if view.fit == Fit::Width { tl!("Fit page") } else { tl!("Fit width") };
                if ui.button(fit).clicked() {
                    view.fit = if view.fit == Fit::Width { Fit::Page } else { Fit::Width };
                    view.goto = Some((view.current, 0.0));
                }
                ui.separator();
                if let Some(id) = rail_view_menu(ui, view) {
                    page_display = Some(id);
                }
            }
        });
    }
    let width = ui.cursor().left() - start;
    if let Some(id) = page_display {
        app.execute(id);
    }
    width
}

/// The size of the page and zoom fields: wide enough for "6400%", the largest zoom, in the
/// 12 pt font.
const RAIL_FIELD_SIZE: [f32; 2] = [42.0, 22.0];
/// Padding inside the page and zoom fields.
const RAIL_FIELD_MARGIN: egui::Vec2 = egui::vec2(1.0, 4.0);

/// A field to type in: boxed, and the same size whatever it holds, so the page and zoom fields
/// match. Sized outright: a text field is at least a control wide.
fn rail_field(ui: &mut egui::Ui, t: &Tokens, edit: egui::TextEdit<'_>, height: f32) -> egui::Response {
    egui::Frame::NONE
        .fill(t.field)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(5))
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.x = 0.0;
            ui.add_sized([RAIL_FIELD_SIZE[0], height], edit)
        })
        .inner
}

/// Draw the navigation rail: the side panels at the top, the hotbar's tools below them.
pub fn right_rail(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let Some((_, id)) = app.active_ids() else { return };
    let Some(doc) = app.session.get(id) else { return };
    let has_signatures = doc.is_signed();
    let has_check = app.a11y.report.as_ref().is_some_and(|(d, _)| *d == id);
    let (has_comments, has_outline, has_fields, has_layers, has_files) = (
        !doc.info.annotations.is_empty(),
        !doc.info.outline.is_empty(),
        !doc.info.fields.is_empty(),
        !doc.info.layers.is_empty(),
        !doc.info.attachments.is_empty(),
    );
    let item = |panel: RightPanel, icon: &str, label: &str, marker: Option<&str>| {
        let item = RailItem::new(panel, icons::source(icon), tl!(label)).marker(marker.is_some());
        match marker {
            Some(marker) => item.marker_label(tl!(marker)),
            None => item,
        }
    };
    let has = |has: bool, label: &'static str| has.then_some(label);
    let mut items = vec![
        item(RightPanel::Pages, "files", "Page thumbnails", None),
        item(RightPanel::Comments, "message-square-text", "Comments", has(has_comments, "Has comments")),
        item(RightPanel::Bookmarks, "bookmark", "Bookmarks", has(has_outline, "Has bookmarks")),
        item(RightPanel::Fields, "text-cursor-input", "Form fields", has(has_fields, "Has form fields")),
        item(RightPanel::Layers, "layers", "Layers", has(has_layers, "Has layers")),
        item(RightPanel::Attachments, "paperclip", "Attachments", has(has_files, "Has attachments")),
        item(RightPanel::Signatures, "signature", "Signatures", has(has_signatures, "Signed")),
    ];
    if has_check {
        items.push(item(RightPanel::Accessibility, "accessibility", "Accessibility Checker", None));
    }
    items.push(item(RightPanel::Tags, "tag", "Tags", None));
    let current = app.right;
    let on_right = app.side_panels.rail_on_right();
    let rail = Rail::new(egui::Id::unique("rail"))
        .edge(app.side_panels.rail_edge())
        .width(49.0)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(1, 8)).stroke(Stroke::new(1.0, t.divider)))
        .show(ui, &items, current.as_ref(), |ui| {
            // The hotbar lives here, under the panels, as a panel of its own so that in a short
            // window its buttons scroll instead of running into the ones above.
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                crate::hotbar::rail_section(app, ui, on_right);
            });
        });
    match rail.request {
        Some(RailRequest::Open(panel)) => app.choose_right_panel(Some(panel)),
        Some(RailRequest::Close(_)) => app.choose_right_panel(None),
        _ => {}
    }
}

/// What the rail shows under the page box: the page count, or, when the current page's label is
/// not its physical number (front matter numbered i, ii, …), its position as "3/180" (#2834).
fn page_position(current: usize, count: usize, label: &str) -> String {
    let number = current.saturating_add(1).to_string();
    if label.is_empty() || label == number || current >= count { count.to_string() } else { format!("{number}/{count}") }
}

/// The rail's Page display menu: the layouts and the cover page (also View ▸ Page display).
/// Returns the command a click asks for, for the caller to run.
fn page_display_menu(ui: &mut egui::Ui, view: &DocView) -> Option<&'static str> {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(tl!("Page display")).color(t.text_faint).small());
    let mut picked = None;
    for l in PageLayout::ORDER {
        if ui.add(widgets::radio(view.layout == l, tl!(l.label()))).clicked() {
            picked = Some(l.command());
        }
    }
    ui.separator();
    // Continuous scrolling is an independent checkbox over the base layout, as in Acrobat (#752).
    let mut continuous = view.continuous();
    if ui.add(widgets::checkbox(&mut continuous, tl!("Continuous scrolling"))).changed() {
        picked = Some("view.continuous");
    }
    let mut gaps = view.show_page_gaps;
    if ui.add(widgets::checkbox(&mut gaps, tl!("Show gaps between pages"))).changed() {
        picked = Some("view.page_gaps");
    }
    let mut cover = view.cover;
    if ui.add_enabled(view.cover_applies(), widgets::checkbox(&mut cover, tl!("Show cover page in two-page view"))).changed() {
        picked = Some("view.layout.cover");
    }
    if picked.is_some() {
        ui.close();
    }
    picked
}

/// The rail's Page display menu: Acrobat's view choices around the page display. Zoom changes
/// apply at once; the command a click asks for is returned for the caller to run.
fn rail_view_menu(ui: &mut egui::Ui, view: &mut DocView) -> Option<&'static str> {
    let mut picked = None;
    for (id, label) in [("view.fit_width_scrolling", "Fit to width scrolling"), ("view.fit_one_page", "Fit one full page")] {
        if ui.button(tl!(label)).clicked() {
            picked = Some(id);
        }
    }
    ui.separator();
    if ui.button(tl!("Actual size")).clicked() {
        view.set_zoom(1.0);
        ui.close();
    }
    if ui.button(tl!("Zoom to page level")).clicked() {
        view.set_fit(Fit::Page);
        ui.close();
    }
    if ui.button(tl!("Fit visible")).clicked() {
        picked = Some("view.fit_visible");
    }
    ui.separator();
    picked = page_display_menu(ui, view).or(picked);
    ui.separator();
    for (id, label) in [("view.read_mode", "Read mode"), ("view.full_screen", "Full screen mode")] {
        if ui.button(tl!(label)).clicked() {
            picked = Some(id);
        }
    }
    if picked.is_some() {
        ui.close();
    }
    picked
}

#[cfg(test)]
mod page_position_tests {
    use super::page_position;

    #[test]
    fn position_shows_only_when_the_label_is_not_the_page_number() {
        assert_eq!(page_position(0, 180, "i"), "1/180");
        assert_eq!(page_position(2, 180, "1"), "3/180");
        assert_eq!(page_position(2, 180, "3"), "180");
        assert_eq!(page_position(2, 180, ""), "180");
        assert_eq!(page_position(0, 0, "i"), "0");
        assert_eq!(page_position(usize::MAX, 3, "x"), "3");
    }
}

#[cfg(test)]
mod tab_widths {
    use super::{MAC_CONTENT_LEFT, MAC_LIGHT, MAC_LIGHT_PITCH, MAC_LIGHTS_LEFT, MAC_TITLE_BAR, tab_cap};

    /// Tabs that fit keep their own widths.
    #[test]
    fn tabs_that_fit_do_not_shrink() {
        assert_eq!(tab_cap(&[200.0, 150.0], 400.0, 4.0, 110.0), None);
        assert_eq!(tab_cap(&[], 0.0, 4.0, 110.0), None);
    }

    /// Too wide: narrow tabs keep their width, the wide ones share the rest equally, and
    /// together they fill the strip exactly.
    #[test]
    fn wide_tabs_share_what_narrow_ones_leave() {
        let natural = [120.0, 300.0, 300.0];
        let cap = tab_cap(&natural, 500.0, 4.0, 110.0).expect("must shrink");
        let used: f32 = natural.iter().map(|w| w.min(cap)).sum::<f32>() + 2.0 * 4.0;
        assert!((used - 500.0).abs() < 0.01, "{cap} uses {used}");
        assert!((cap - 186.0).abs() < 0.01, "{cap}");
    }

    /// Arrows appear only when the tabs can't fit even at their narrowest.
    #[test]
    fn arrows_only_when_the_narrowest_tabs_overflow() {
        use super::tabs_overflow;
        assert!(!tabs_overflow(&[250.0; 3], 600.0, 4.0, 180.0), "three shrunk tabs fit");
        assert!(tabs_overflow(&[250.0; 4], 600.0, 4.0, 180.0), "four don't, even at 180");
        assert!(!tabs_overflow(&[100.0; 5], 600.0, 4.0, 180.0), "narrow tabs fit as they are");
        assert!(!tabs_overflow(&[], 0.0, 4.0, 180.0));
    }

    /// Tabs never get narrower than the minimum: past it, the strip scrolls instead.
    #[test]
    fn tabs_stop_at_their_minimum() {
        assert_eq!(tab_cap(&[250.0; 12], 600.0, 4.0, 110.0), Some(110.0));
        assert_eq!(tab_cap(&[250.0; 3], 0.0, 4.0, 110.0), Some(110.0));
    }

    /// Three 100-wide tabs, 4 apart, starting at x = 0.
    fn three_slots() -> Vec<(usize, egui::Rect)> {
        (0..3).map(|i| (i, egui::Rect::from_min_size(egui::pos2(i as f32 * 104.0, 0.0), egui::vec2(100.0, 30.0)))).collect()
    }

    /// A dragged tab lands past every other tab whose centre the pointer has crossed.
    #[test]
    fn a_dragged_tab_drops_past_the_centres_it_crossed() {
        use super::drop_index;
        let slots = three_slots();
        // Centres at 50, 154 and 258.
        assert_eq!(drop_index(&slots, 0, 10.0), 0, "still over itself");
        assert_eq!(drop_index(&slots, 0, 160.0), 1, "past the middle tab's centre");
        assert_eq!(drop_index(&slots, 0, 900.0), 2, "past the end");
        assert_eq!(drop_index(&slots, 2, -50.0), 0, "before the start");
        assert_eq!(drop_index(&slots, 2, 100.0), 1, "between the first and middle centres");
        assert_eq!(drop_index(&[], 0, 100.0), 0);
    }

    /// The drop line sits in the gap the tab will land in, and not at all where it already is.
    #[test]
    fn the_drop_line_marks_the_gap_and_hides_when_nothing_moves() {
        use super::drop_marker;
        let slots = three_slots();
        assert_eq!(drop_marker(&slots, 0, 0, 4.0), None);
        assert_eq!(drop_marker(&slots, 1, 1, 4.0), None);
        // The first tab dropped at the end: after the last tab.
        assert_eq!(drop_marker(&slots, 0, 2, 4.0), Some(310.0));
        // The first tab dropped between the middle and the last: in the gap between them.
        assert_eq!(drop_marker(&slots, 0, 1, 4.0), Some(206.0));
        // The last tab dropped at the start: before the first tab.
        assert_eq!(drop_marker(&slots, 2, 0, 4.0), Some(-2.0));
        assert_eq!(drop_marker(&[], 0, 1, 4.0), None);
    }

    /// Mirrored, the slots come back in reading order with x flipped, so the drop helpers read
    /// the tabs from the right.
    #[test]
    fn mirrored_tabs_drop_in_their_reading_order() {
        use super::{drop_index, drop_marker, reading_order};
        // Drawn right to left: tab 0 at the right, tab 2 at the left.
        let drawn: Vec<_> = three_slots().into_iter().map(|(k, r)| (2 - k, r)).collect();
        let slots = reading_order(&drawn, true);
        assert_eq!(slots.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 1, 2]);
        // Tab 0 (drawn at 208..308, beside Home) dragged to the far left lands at the end.
        assert_eq!(drop_index(&slots, 0, -10.0), 2);
        // Its drop line, flipped back, sits left of the leftmost tab.
        assert_eq!(drop_marker(&slots, 0, 2, 4.0).map(|x| -x), Some(-2.0));
        // Unmirrored, nothing changes.
        assert_eq!(reading_order(&three_slots(), false), three_slots());
        assert!(reading_order(&[], true).is_empty());
    }

    /// A mirrored strip goes to its reading start (the far end) once when it starts to scroll,
    /// then leaves the offset to the user until it no longer scrolls.
    #[test]
    fn a_mirrored_strip_starts_at_its_reading_start_once() {
        use super::mirrored_start;
        assert_eq!(mirrored_start(true, 0.0, false), (None, false), "nothing to scroll");
        assert_eq!(mirrored_start(true, 240.0, false), (Some(240.0), true), "it just started to scroll");
        assert_eq!(mirrored_start(true, 240.0, true), (None, true), "once only");
        assert_eq!(mirrored_start(true, 0.0, true), (None, false), "it stopped scrolling: next time starts again");
        assert_eq!(mirrored_start(false, 240.0, false), (None, false), "unmirrored, the start is offset 0");
        assert_eq!(mirrored_start(true, f32::NAN, false), (None, false));
    }

    #[test]
    fn shown_tabs_take_their_capped_widths_and_the_gaps() {
        use super::tabs_shown_width;
        assert_eq!(tabs_shown_width(&[100.0, 200.0], None, 4.0), 304.0);
        assert_eq!(tabs_shown_width(&[100.0, 200.0], Some(150.0), 4.0), 254.0);
        assert_eq!(tabs_shown_width(&[], None, 4.0), 0.0);
    }

    #[test]
    fn the_mac_title_bar_centres_and_clears_the_traffic_lights() {
        // The lights are centred in the bar, and content keeps the same gap after them (#789).
        let margin = (MAC_TITLE_BAR - MAC_LIGHT) / 2.0;
        let lights_end = MAC_LIGHTS_LEFT + 2.0 * MAC_LIGHT_PITCH + MAC_LIGHT;
        assert_eq!(MAC_CONTENT_LEFT - lights_end, margin);
        // `egui::Margin` is in `i8`.
        assert!(MAC_CONTENT_LEFT <= f32::from(i8::MAX));
    }
}
