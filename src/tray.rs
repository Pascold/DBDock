//! Icon in the system tray: closing the window hides DBDock there, and its
//! menu starts and stops databases.
//!
//! Windows and macOS use `tray-icon`. Linux speaks the StatusNotifierItem
//! D-Bus protocol directly (KDE, Xfce, Cinnamon, GNOME with the AppIndicator
//! extension), so no GTK is needed; where no tray host runs, the window
//! closes as before.

/// What the user picked in the tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    StartAll,
    StopAll,
    /// Start the database if it is down, stop it if it runs.
    Toggle(String),
}

/// One database in the tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayEntry {
    pub id: String,
    pub name: String,
    pub running: bool,
    /// Disabled databases are listed greyed out.
    pub enabled: bool,
}

/// Texts of the menu, in the current language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayTexts {
    pub show: String,
    pub start_all: String,
    pub stop_all: String,
    pub quit: String,
    pub tooltip: String,
}

#[cfg(any(windows, target_os = "macos"))]
pub use imp::Tray;

#[cfg(any(windows, target_os = "macos"))]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, Receiver};
    use std::sync::Arc;

    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    use super::{TrayCommand, TrayEntry, TrayTexts};

    const SHOW: &str = "dbdock-show";
    const QUIT: &str = "dbdock-quit";
    const START_ALL: &str = "dbdock-start-all";
    const STOP_ALL: &str = "dbdock-stop-all";
    const DB_PREFIX: &str = "dbdock-db:";

    pub struct Tray {
        icon: TrayIcon,
        commands: Receiver<TrayCommand>,
        /// Set by "Quit": the next close request really closes the window.
        quit: Arc<AtomicBool>,
        /// The menu as last built, to rebuild it only when it changes.
        shown: Option<(Vec<TrayEntry>, TrayTexts)>,
    }

    /// Shows and focuses the window (from any thread).
    fn show_window(ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    impl Tray {
        /// Creates the icon. The event handlers talk to the window directly,
        /// so "Show" and "Quit" work while the window is hidden.
        pub fn new(ctx: &egui::Context, png: &[u8], tooltip: &str) -> Option<Self> {
            let image = eframe::icon_data::from_png_bytes(png).ok()?;
            let icon = Icon::from_rgba(image.rgba, image.width, image.height).ok()?;
            let icon = TrayIconBuilder::new()
                .with_icon(icon)
                .with_tooltip(tooltip)
                .with_menu(Box::new(Menu::new()))
                .with_menu_on_left_click(false)
                .build()
                .ok()?;

            let (tx, commands) = channel();
            let quit = Arc::new(AtomicBool::new(false));
            let menu_ctx = ctx.clone();
            let menu_quit = quit.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                let id = event.id.0.as_str();
                let command = match id {
                    SHOW => {
                        show_window(&menu_ctx);
                        None
                    }
                    QUIT => {
                        menu_quit.store(true, Ordering::SeqCst);
                        menu_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        None
                    }
                    START_ALL => Some(TrayCommand::StartAll),
                    STOP_ALL => Some(TrayCommand::StopAll),
                    other => other
                        .strip_prefix(DB_PREFIX)
                        .map(|db| TrayCommand::Toggle(db.to_owned())),
                };
                if let Some(command) = command {
                    let _ = tx.send(command);
                }
                menu_ctx.request_repaint();
            })));
            let click_ctx = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                let open = matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick { .. }
                );
                if open {
                    show_window(&click_ctx);
                }
            }));
            Some(Self {
                icon,
                commands,
                quit,
                shown: None,
            })
        }

        /// True after "Quit" in the menu.
        pub fn quitting(&self) -> bool {
            self.quit.load(Ordering::SeqCst)
        }

        /// True while the icon is shown (always, once created).
        pub fn available(&self) -> bool {
            true
        }

        /// Hides the window; the icon brings it back.
        pub fn hide_window(&self, ctx: &egui::Context) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        /// Commands picked since the last call.
        pub fn commands(&self) -> Vec<TrayCommand> {
            self.commands.try_iter().collect()
        }

        /// Rebuilds the menu if the databases, their state or the language
        /// changed.
        pub fn update(&mut self, entries: &[TrayEntry], texts: &TrayTexts) {
            if self
                .shown
                .as_ref()
                .is_some_and(|(e, t)| e == entries && t == texts)
            {
                return;
            }
            let menu = Menu::new();
            let _ = menu.append(&MenuItem::with_id(SHOW, &texts.show, true, None));
            let _ = menu.append(&PredefinedMenuItem::separator());
            for entry in entries {
                let item = CheckMenuItem::with_id(
                    format!("{DB_PREFIX}{}", entry.id),
                    &entry.name,
                    entry.enabled,
                    entry.running,
                    None,
                );
                let _ = menu.append(&item);
            }
            if !entries.is_empty() {
                let _ = menu.append(&PredefinedMenuItem::separator());
            }
            let _ = menu.append(&MenuItem::with_id(START_ALL, &texts.start_all, true, None));
            let _ = menu.append(&MenuItem::with_id(STOP_ALL, &texts.stop_all, true, None));
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&MenuItem::with_id(QUIT, &texts.quit, true, None));
            self.icon.set_menu(Some(Box::new(menu)));
            let _ = self.icon.set_tooltip(Some(&texts.tooltip));
            self.shown = Some((entries.to_vec(), texts.clone()));
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::Tray;

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::Arc;

    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::{CheckmarkItem, StandardItem};
    use ksni::{MenuItem, OfflineReason, ToolTip};

    use super::{TrayCommand, TrayEntry, TrayTexts};

    /// What the tray host sees; lives on the ksni service thread.
    struct Item {
        ctx: egui::Context,
        commands: Sender<TrayCommand>,
        quit: Arc<AtomicBool>,
        /// A tray host (StatusNotifierWatcher) shows the icon.
        online: Arc<AtomicBool>,
        icon: ksni::Icon,
        entries: Vec<TrayEntry>,
        texts: TrayTexts,
    }

    impl Item {
        fn send(&self, command: TrayCommand) {
            let _ = self.commands.send(command);
            self.ctx.request_repaint();
        }
    }

    /// Shows and focuses the window (from any thread).
    fn show_window(ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            "dbdock".into()
        }

        fn title(&self) -> String {
            "DBDock".into()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            vec![self.icon.clone()]
        }

        fn tool_tip(&self) -> ToolTip {
            ToolTip {
                title: self.texts.tooltip.clone(),
                ..Default::default()
            }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            show_window(&self.ctx);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let mut menu: Vec<MenuItem<Self>> = vec![
                StandardItem {
                    label: self.texts.show.clone(),
                    activate: Box::new(|item: &mut Self| show_window(&item.ctx)),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
            ];
            for entry in &self.entries {
                let id = entry.id.clone();
                menu.push(
                    CheckmarkItem {
                        label: entry.name.clone(),
                        enabled: entry.enabled,
                        checked: entry.running,
                        activate: Box::new(move |item: &mut Self| {
                            item.send(TrayCommand::Toggle(id.clone()));
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }
            if !self.entries.is_empty() {
                menu.push(MenuItem::Separator);
            }
            menu.push(
                StandardItem {
                    label: self.texts.start_all.clone(),
                    activate: Box::new(|item: &mut Self| item.send(TrayCommand::StartAll)),
                    ..Default::default()
                }
                .into(),
            );
            menu.push(
                StandardItem {
                    label: self.texts.stop_all.clone(),
                    activate: Box::new(|item: &mut Self| item.send(TrayCommand::StopAll)),
                    ..Default::default()
                }
                .into(),
            );
            menu.push(MenuItem::Separator);
            menu.push(
                StandardItem {
                    label: self.texts.quit.clone(),
                    activate: Box::new(|item: &mut Self| {
                        item.quit.store(true, Ordering::SeqCst);
                        // A hidden window gets no close request otherwise.
                        show_window(&item.ctx);
                        item.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }),
                    ..Default::default()
                }
                .into(),
            );
            menu
        }

        fn watcher_online(&self) {
            self.online.store(true, Ordering::SeqCst);
        }

        fn watcher_offline(&self, _reason: OfflineReason) -> bool {
            self.online.store(false, Ordering::SeqCst);
            // A host may still start (a panel restarts): keep waiting.
            true
        }
    }

    pub struct Tray {
        handle: Handle<Item>,
        commands: Receiver<TrayCommand>,
        quit: Arc<AtomicBool>,
        online: Arc<AtomicBool>,
        shown: Option<(Vec<TrayEntry>, TrayTexts)>,
    }

    impl Tray {
        /// Registers the icon on the session bus. `None` without a session
        /// bus; without a tray host the icon waits for one, see
        /// [`Self::available`].
        pub fn new(ctx: &egui::Context, png: &[u8], tooltip: &str) -> Option<Self> {
            let image = eframe::icon_data::from_png_bytes(png).ok()?;
            // ARGB32 in network byte order.
            let data = image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[3], p[0], p[1], p[2]])
                .collect();
            let icon = ksni::Icon {
                width: i32::try_from(image.width).ok()?,
                height: i32::try_from(image.height).ok()?,
                data,
            };
            let (tx, commands) = channel();
            let quit = Arc::new(AtomicBool::new(false));
            let online = Arc::new(AtomicBool::new(false));
            let item = Item {
                ctx: ctx.clone(),
                commands: tx,
                quit: quit.clone(),
                online: online.clone(),
                icon,
                entries: Vec::new(),
                texts: TrayTexts {
                    show: String::new(),
                    start_all: String::new(),
                    stop_all: String::new(),
                    quit: String::new(),
                    tooltip: tooltip.to_owned(),
                },
            };
            let handle = item.spawn().ok()?;
            Some(Self {
                handle,
                commands,
                quit,
                online,
                shown: None,
            })
        }

        /// True after "Quit" in the menu.
        pub fn quitting(&self) -> bool {
            self.quit.load(Ordering::SeqCst)
        }

        /// True while a tray host shows the icon. Without one, closing the
        /// window quits as before.
        pub fn available(&self) -> bool {
            self.online.load(Ordering::SeqCst)
        }

        /// Hides the window. Wayland does not let a program hide its own
        /// window, so there it is minimized.
        pub fn hide_window(&self, ctx: &egui::Context) {
            let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty());
            if wayland {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }

        /// Commands picked since the last call.
        pub fn commands(&self) -> Vec<TrayCommand> {
            self.commands.try_iter().collect()
        }

        /// Updates the menu if the databases, their state or the language
        /// changed.
        pub fn update(&mut self, entries: &[TrayEntry], texts: &TrayTexts) {
            if self
                .shown
                .as_ref()
                .is_some_and(|(e, t)| e == entries && t == texts)
            {
                return;
            }
            let (new_entries, new_texts) = (entries.to_vec(), texts.clone());
            self.handle.update(move |item: &mut Item| {
                item.entries = new_entries;
                item.texts = new_texts;
            });
            self.shown = Some((entries.to_vec(), texts.clone()));
        }
    }
}

/// Stand-in where there is no tray icon.
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub struct Tray;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
impl Tray {
    pub fn new(_ctx: &egui::Context, _png: &[u8], _tooltip: &str) -> Option<Self> {
        None
    }
    pub fn quitting(&self) -> bool {
        false
    }
    pub fn available(&self) -> bool {
        false
    }
    pub fn hide_window(&self, _ctx: &egui::Context) {}
    pub fn commands(&self) -> Vec<TrayCommand> {
        Vec::new()
    }
    pub fn update(&mut self, _entries: &[TrayEntry], _texts: &TrayTexts) {}
}

/// Starting DBDock with the system (Windows: the user's Run key, macOS: a
/// launch agent, Linux: an autostart entry). It starts hidden in the tray
/// where there is one.
pub mod autostart {
    /// Argument DBDock gets when the system starts it.
    pub const HIDDEN_ARG: &str = "--minimized";

    fn launcher() -> Option<auto_launch::AutoLaunch> {
        let exe = std::env::current_exe().ok()?;
        let mut builder = auto_launch::AutoLaunchBuilder::new();
        builder
            .set_app_name("DBDock")
            .set_app_path(&exe.to_string_lossy())
            .set_args(&[HIDDEN_ARG]);
        #[cfg(windows)]
        builder.set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser);
        builder.build().ok()
    }

    /// Whether DBDock starts with the system (`None`: unknown here).
    pub fn enabled() -> Option<bool> {
        launcher()?.is_enabled().ok()
    }

    /// Turns starting with the system on or off.
    pub fn set(enable: bool) -> Result<(), String> {
        let launcher = launcher().ok_or_else(|| "unsupported".to_owned())?;
        let result = if enable {
            launcher.enable()
        } else {
            launcher.disable()
        };
        result.map_err(|e| e.to_string())
    }
}
