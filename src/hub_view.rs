//! Hub's native GPUI presentation. Commands are handled by the Windows worker, not the view.
use crate::{ID, catalog::products};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, IntoElement, KeyDownEvent, Render,
    SharedString, Subscription, TimedTransformation, Transformation, Window, div, prelude::*, px,
    svg,
};
use native_ui::gpui_kit::{
    AccentPicker, Badge, Banner, Button, Dialog, Empty, Frame, IconButton, InputEvent, InputState,
    Loading, Menu, MenuItem, NativeTheme, NavItem, Navigation, SettingsGroup, SettingsPage,
    SettingsRow, Switch, TextField, gpui_rgb, group, icon_in,
};
use native_ui::{Accent, ButtonKind, Icon, Profile, Rgb, ThemeMode};
use serde_json::{Value, json};
pub(crate) fn update_count(data: &Value) -> usize {
    let offers = &data["online"]["offers"];
    offers
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, o)| o["fresh"] != true)
        .count()
        + usize::from(data["path_switch"].is_object() && !offers["native.path"].is_object())
}

fn product_icon(id: &str) -> Icon {
    match id {
        "native.hub" => Icon::Home,
        "native.disk" => Icon::DataPie,
        "native.path" => Icon::Folder,
        "native.srez" => Icon::Cut,
        "native.clip" => Icon::ClipboardPaste,
        "native.flow" => Icon::ArrowSwap,
        "native.pack" => Icon::Archive,
        "native.run" => Icon::Play,
        "native.shell" => Icon::Desktop,
        "native.find" => Icon::Search,
        "native.peek" => Icon::Eye,
        "native.note" => Icon::Edit,
        "native.clean" => Icon::Delete,
        "native.dock" => Icon::Pin,
        _ => Icon::Grid,
    }
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}
fn core(change: Value) -> Value {
    json!({"cmd":"core","change":change})
}

type SendAction = Box<dyn Fn(Value)>;
// An animated sprite only while the matching check is visible. GPUI presents
// this transform without re-running app/list layout or starting a timer task.
fn update_spinner(size: f32, ink: Rgb, cx: &App) -> gpui::Svg {
    let ring = svg()
        .data(include_bytes!("../assets/hub-ui/update-spinner.svg"))
        .size(px(size))
        .flex_none()
        .text_color(gpui_rgb(ink));
    if updates_animate(cx) {
        ring.with_timed_transformation(
            TimedTransformation::rotation(
                std::time::Duration::from_millis(1150),
                Transformation::default(),
            )
            .with_max_fps(30.),
        )
    } else {
        ring
    }
}

fn updates_animate(cx: &App) -> bool {
    if cx.reduce_motion() {
        return false;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut enabled = 0i32;
        // Respect the current Windows Accessibility → Animation effects setting.
        // Fall back to the static icon if the preference is not readable.
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
        };
        return ok != 0 && enabled != 0;
    }
    #[cfg(not(windows))]
    true
}

type Updates = async_channel::Receiver<Value>;
pub(crate) type Start = Box<dyn FnOnce(usize) -> (SendAction, Updates)>;

/// The pages of the sidebar; Settings lives in its footer.
const PAGES: [(&str, &str, Icon); 4] = [
    ("main", "Все программы", Icon::AppsAddIn),
    ("installed", "Установленные", Icon::Desktop),
    ("available", "Доступные", Icon::ArrowDownload),
    ("updates", "Обновления", Icon::ArrowSync),
];

// Only the already released session-only window panel has this wording.
const SHELL_TEST_PANEL_VERSION: &str = "0.1.0";
const SHELL_TEST_PANEL_ACTION_WIDTH: f32 = 200.;

/// The Hub window. Workers publish state over channels; render() does no IO.
pub(crate) struct Desktop {
    data: Value,
    local: Value,
    /// The look shared by all applications, as last read or written.
    look: String,
    query: Entity<InputState>,
    page: String,
    search: String,
    section: usize,
    scroll: gpui::ScrollHandle,
    menu: Option<(String, gpui::Point<gpui::Pixels>)>,
    send: SendAction,
    _subscription: Subscription,
}

impl Desktop {
    pub(crate) fn new(start: Start, hwnd: usize, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new("Найти приложение", cx));
        let subscription = cx.subscribe(&query, |this: &mut Self, q, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.search = q.read(cx).value().to_string();
                this.reset_scroll();
                cx.notify();
            }
        });
        let (send, events) = start(hwnd);
        cx.spawn_in(w, async move |view, cx| {
            while let Ok(update) = events.recv().await {
                if view
                    .update_in(cx, |this, w, cx| {
                        this.receive(update, w, cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            data: json!({}),
            local: json!({}),
            look: native_ui::look(),
            query,
            page: "main".into(),
            search: String::new(),
            section: 0,
            scroll: gpui::ScrollHandle::new(),
            menu: None,
            send,
            _subscription: subscription,
        }
    }
    pub(crate) fn receive(&mut self, update: Value, _w: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = update.get("flowOnly") {
            self.data["flow"] = f.clone();
            return;
        }
        // Hub's own theme: it is kept in Hub's preferences and no other application reads it.
        let mode = match update["preferences"]["theme"].as_str() {
            Some("light") => ThemeMode::Light,
            Some("dark") => ThemeMode::Dark,
            _ => ThemeMode::System,
        };
        // An application may have changed its own accent since the last update.
        self.look = native_ui::look();
        self.apply(Some(mode), cx);
        self.local["catalog"] = Value::Array(products(&update));
        self.data = update;
    }
    /// Hub's own accent comes from the shared look; the theme stays Hub's own.
    fn apply(&self, mode: Option<ThemeMode>, cx: &mut Context<Self>) {
        let mut profile = NativeTheme::get(cx).profile;
        let before = profile;
        profile.accent = Profile::from_stored_for(&self.look, "hub").accent;
        if let Some(mode) = mode {
            profile.mode = mode;
        }
        if profile != before {
            NativeTheme::set_profile(profile, cx);
        }
    }
    /// `None` returns the application to the accent Design gives it.
    fn set_accent(&mut self, app: &str, accent: Option<Accent>, cx: &mut Context<Self>) {
        let saved = native_ui::edit_look(|look| Profile::with_app_accent(look, app, accent));
        self.local["accent_failed"] = json!(saved.is_err());
        if saved.is_ok() {
            self.look = Profile::with_app_accent(&self.look, app, accent);
            self.apply(None, cx);
        }
        cx.notify();
    }
    fn act(&mut self, a: Value, w: &mut Window, cx: &mut Context<Self>) {
        match a["ui"].as_str() {
            Some("download") if !self.update_busy() => {
                self.local["last_download"] = a["id"].clone();
                self.local["detail"] = Value::Null;
                self.menu = None;
                (self.send)(json!({"cmd":"download","id":a["id"],"version":a["version"]}));
            }
            Some("accent") => {
                self.local["accent_app"] = a["id"].clone();
            }
            Some("menu") => {
                let id = text(&a["id"]);
                if self.menu.as_ref().is_some_and(|(key, _)| *key == id) {
                    self.menu = None;
                } else {
                    let p = w.mouse_position();
                    self.menu = Some((id, gpui::point(p.x - px(172.), p.y + px(15.))));
                }
            }
            Some("batch") if !self.update_busy() && !self.batch().is_empty() => {
                self.local["confirm"] = json!({"cmd":"update_all"});
            }
            Some("planned") => {
                self.local["show_planned"] = json!(self.local["show_planned"] != true)
            }
            Some("clear") => {
                self.clear_search(w, cx);
                self.query.update(cx, |v, cx| v.focus(w, cx));
            }
            Some("page") => {
                self.page = text(&a["page"]);
                self.menu = None;
                self.local["show_planned"] = Value::Null;
                self.local["detail"] = Value::Null;
                self.local["key"] = Value::Null;
                self.local["confirm"] = Value::Null;
                self.clear_search(w, cx);
                // The search field leaves the window with the page; the frame takes the keys.
                if !self.searchable() && self.query.read(cx).is_focused(w) {
                    w.blur(cx);
                }
            }
            Some("detail") => self.local["detail"] = a["id"].clone(),
            Some("key") => self.local["key"] = a["id"].clone(),
            Some("ask") => {
                self.local["confirm"] = a["action"].clone();
                self.local["migration"] = a["migration"].clone();
            }
            Some("dismiss") => {
                if self.local["confirm"].is_null() {
                    self.local["detail"] = Value::Null;
                } else {
                    self.local["confirm"] = Value::Null;
                }
            }
            Some("accept") => {
                self.local["detail"] = Value::Null;
                let cmd = self.local["confirm"].take();
                if !cmd.is_null() {
                    if cmd["cmd"] == "update_all" {
                        self.page = "updates".into();
                        self.clear_search(w, cx);
                    }
                    (self.send)(cmd)
                }
            }
            None => {
                self.menu = None;
                if a["cmd"] == "shell_session" {
                    self.local["detail"] = Value::Null;
                }
                if a["cmd"] == "preferences" {
                    self.reset_scroll();
                }
                (self.send)(a)
            }
            _ => {}
        }
    }
    fn clear_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.search.clear();
        self.reset_scroll();
        self.query.update(cx, |v, cx| v.set_value("", w, cx));
    }
    fn searchable(&self) -> bool {
        self.page != "core"
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = e.keystroke.key.as_str();
        if e.keystroke.modifiers.control && k == "f" && self.searchable() {
            self.query.update(cx, |q, cx| q.focus(w, cx));
            return;
        }
        if e.keystroke.modifiers.control && k == "4" {
            self.act(json!({"ui":"page","page":"updates"}), w, cx);
            return;
        }
        if let Some(id) = self.local["key"].as_str() {
            if k == "escape" {
                self.local["key"] = Value::Null;
                return;
            }
            let key = match k {
                "backspace" | "delete" => Value::Null,
                s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
                    json!(s.to_ascii_uppercase())
                }
                _ => return,
            };
            (self.send)(core(json!({"kind":"shortcut","id":id,"key":key})));
            self.local["key"] = Value::Null;
        } else if k == "escape" {
            self.clear_search(w, cx)
        } else if k == "f5" {
            if !self.update_busy() {
                (self.send)(json!({"cmd":"check_updates"}));
            }
        } else if e.keystroke.modifiers.control && k == "r" {
            (self.send)(json!({"cmd":"refresh"}));
        }
    }
    /// A handler that performs `action`.
    fn on(
        action: Value,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &ClickEvent, w, cx| {
            this.act(action.clone(), w, cx);
            cx.notify();
        })
    }
    fn button(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        action: Value,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id.into(), label).on_click(Self::on(action, cx))
    }
    fn display_name(&self, id: &str) -> String {
        if id == ID {
            return "Hub".into();
        }
        self.local["catalog"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|app| app["id"] == id)
            .map(|app| text(&app["name"]))
            .unwrap_or_else(|| id.trim_start_matches("native.").to_owned())
    }
    fn settings(&self, cx: &mut Context<Self>) -> SettingsPage {
        let c = &self.data["core"];
        let settings = &c["settings"];
        let prefs = &settings["shared"];
        let broken = c["broken"] == true;
        let page = SettingsPage::new(
            "settings",
            vec![
                NavItem::new(Icon::Options, "Общие"),
                NavItem::new(Icon::Keyboard, "Запуск и клавиши"),
                NavItem::new(Icon::PaintBrush, "Цвета"),
            ],
            self.section,
            ["Общие", "Запуск и клавиши", "Цвета"][self.section.min(2)],
        )
        .on_section(cx.listener(|this, section: &usize, _, cx| {
            this.section = *section;
            this.local["key"] = Value::Null;
            this.local["accent_app"] = Value::Null;
            cx.notify();
        }));
        if self.section == 0 {
            let own = self.data["preferences"]["theme"]
                .as_str()
                .unwrap_or("system");
            let mut look = SettingsGroup::new("Оформление").row(
                SettingsRow::new("Тема")
                    .icon(Icon::PaintBrush)
                    .description("Только для Hub")
                    .control(group(
                        [
                            ("system", "Как в Windows"),
                            ("light", "Светлая"),
                            ("dark", "Тёмная"),
                        ]
                        .map(|(theme, label)| {
                            Self::button(theme, label, json!({"cmd":"theme","theme":theme}), cx)
                                .selected(own == theme)
                        }),
                        cx,
                    )),
            );
            if broken {
                look = look.row(
                    Banner::new(
                        "core-broken",
                        "Не удаётся прочитать профиль Core. Настройки сохранены.",
                    )
                    .error(),
                );
            } else {
                let on = prefs["notifications"] == true;
                look = look.row(
                    SettingsRow::new("Уведомления")
                        .icon(Icon::Alert)
                        .description("Сообщения о выполненных действиях")
                        .control(Switch::new("notifications", on).on_toggle(cx.listener(
                            |this, on: &bool, w, cx| {
                                this.act(core(json!({"kind":"notifications","enabled":on})), w, cx);
                                cx.notify();
                            },
                        ))),
                );
            }
            let tray = self.data["preferences"]["tray"] == true;
            let auto = self.data["preferences"]["automatic"] != false;
            let alpha = self.data["preferences"]["alphabetical"] == true;
            page.group(look)
                .group(SettingsGroup::new("Обновления").row(
                    SettingsRow::new("Проверять автоматически").icon(Icon::Clock)
                        .description("При запуске и раз в 6 часов, пока открыто окно")
                        .control(Switch::new("auto",auto).on_toggle(cx.listener(|this,on:&bool,w,cx| {
                            this.act(json!({"cmd":"auto_check","enabled":on}),w,cx);cx.notify();
                        })))))
                .group(SettingsGroup::new("Список").row(
                    SettingsRow::new("Сортировать по алфавиту").icon(Icon::ArrowSort)
                        .control(Switch::new("sort",alpha).on_toggle(cx.listener(|this,on:&bool,w,cx| {
                            this.act(json!({"cmd":"preferences","list":true,"alphabetical":on}),w,cx);cx.notify();
                        })))))
                .group(
                SettingsGroup::new("Hub")
                    .row(
                        SettingsRow::new("Значок native. в области уведомлений")
                            .icon(Icon::Pin)
                            .description(
                                "Один значок на все приложения. Hub остаётся в фоне после закрытия окна",
                            )
                            .control(Switch::new("tray", tray).on_toggle(cx.listener(
                                |this, on: &bool, w, cx| {
                                    this.act(json!({"cmd":"tray","enabled":on}), w, cx);
                                    cx.notify();
                                },
                            ))),
                    )
                    .row(
                        SettingsRow::new("Пропущено записей SDK")
                            .icon(Icon::Info)
                            .description("Манифесты приложений, которые Hub не смог прочитать")
                            .control(Badge::new(
                                self.data["rejected"].as_u64().unwrap_or_default().to_string(),
                            )),
                    ),
            )
        } else if self.section == 2 {
            let theme = NativeTheme::get(cx);
            let mut apps = SettingsGroup::new("Акцент каждого приложения");
            if self.local["accent_failed"] == true {
                apps = apps.row(Banner::new("accent-failed", "Не удалось сохранить цвет.").error());
            }
            let hub = json!({"name":"Hub","id":ID});
            for p in std::iter::once(&hub).chain(
                self.local["catalog"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|p| p["app"].is_object()),
            ) {
                let id = text(&p["id"]);
                let Some(app) = id.strip_prefix("native.").map(str::to_owned) else {
                    continue;
                };
                let own = Accent::of_app(&app);
                let chosen = Profile::app_accent(&self.look, &app);
                let accent = chosen.unwrap_or(own);
                let control = if self.local["accent_app"] == id {
                    AccentPicker::new(
                        SharedString::from(format!("accent-{id}")),
                        accent,
                        own,
                        "Кнопка",
                        "Выбранная строка",
                        "Цвет приложения",
                    )
                    .on_change(cx.listener(move |this, accent: &Accent, _, cx| {
                        let accent = (*accent != Accent::of_app(&app)).then_some(*accent);
                        this.set_accent(&app, accent, cx);
                    }))
                    .into_any_element()
                } else {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(f32::from(theme.tokens.metrics.gap_md)))
                        .child(
                            div()
                                .size(px(f32::from(theme.tokens.metrics.icon_size)))
                                .rounded_full()
                                .bg(gpui_rgb(accent.colors(theme.scheme).action)),
                        )
                        .child(Self::button(
                            format!("accent-open-{id}"),
                            "Изменить",
                            json!({"ui":"accent","id":id}),
                            cx,
                        ))
                        .into_any_element()
                };
                apps = apps.row(
                    SettingsRow::new(text(&p["name"]))
                        .icon(product_icon(&id))
                        .description(if chosen.is_some_and(|c| c != own) {
                            "Свой цвет"
                        } else {
                            "Цвет приложения"
                        })
                        .control(control),
                );
            }
            page.group(apps)
        } else {
            let mut apps = SettingsGroup::new("Ctrl + Alt + клавиша работает, пока запущен Hub");
            let hub = json!({"name":"Hub","id":ID});
            for p in std::iter::once(&hub).chain(
                self.local["catalog"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|p| p["app"].is_object()),
            ) {
                let id = text(&p["id"]);
                let key = settings["shortcuts"][&id].as_str();
                let picking = self.local["key"] == id;
                let busy = key.is_some()
                    && !c["active"]
                        .as_array()
                        .is_some_and(|ids| ids.contains(&p["id"]));
                let mut controls: Vec<AnyElement> = Vec::new();
                if id != ID
                    && id != "native.shell"
                    && !broken
                    && (p["app"]["enabled"] == true || key.is_some())
                {
                    controls.push(
                        Self::button(
                            format!("key-{id}"),
                            if picking {
                                "Нажмите клавишу".into()
                            } else if let Some(k) = key {
                                format!("Ctrl + Alt + {k}")
                            } else {
                                "Назначить клавишу".into()
                            },
                            json!({"ui":"key","id":id}),
                            cx,
                        )
                        .selected(picking)
                        .into_any_element(),
                    );
                }
                let startup = c["startup"][&id].as_bool();
                if let Some(on) = startup {
                    let id = id.clone();
                    controls.push(
                        Switch::new(SharedString::from(format!("start-{id}")), on)
                            .labels("Автозапуск", "Автозапуск")
                            .on_toggle(cx.listener(move |this, on: &bool, w, cx| {
                                this.act(
                                    core(json!({"kind":"startup","id":id,"enabled":on})),
                                    w,
                                    cx,
                                );
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                apps = apps.row(
                    SettingsRow::new(text(&p["name"]))
                        .icon(product_icon(&id))
                        .description(if picking {
                            "A–Z, 0–9   ·   Del снять   ·   Esc отменить".to_owned()
                        } else if busy {
                            "Сочетание недоступно".to_owned()
                        } else if id == "native.shell" {
                            "Только вручную, на текущий сеанс".to_owned()
                        } else if startup.is_none() {
                            "Автозапуск недоступен".to_owned()
                        } else if id == "native.clip" {
                            "Запуск в фоне".to_owned()
                        } else {
                            id.clone()
                        })
                        .control(group(controls, cx)),
                );
            }
            page.group(apps)
        }
    }
    fn dialog(&self, cx: &mut Context<Self>) -> Option<Dialog> {
        let confirm = &self.local["confirm"];
        if confirm["cmd"] == "update_all" {
            let mut list = String::from(
                "Hub загрузит и проверит установщики, затем применит обновления по очереди, без мастеров. Сохраните работу и закройте программы.",
            );
            for (id, offer) in self.batch() {
                list.push_str(&format!(
                    "\n{} · {} → {}",
                    self.display_name(id),
                    text(&self.data["versions"][id]),
                    text(&offer["version"])
                ));
            }
            list.push_str("\n\nСам Hub обновляется отдельно.");
            return Some(
                Dialog::new(
                    "batch-confirm",
                    "Обновить всё?",
                    format!("Обновить {}", self.batch().len()),
                )
                .text(list)
                .on_confirm(Self::on(json!({"ui":"accept"}), cx))
                .on_cancel(Self::on(json!({"ui":"dismiss"}), cx)),
            );
        }
        if confirm["cmd"] == "switch_path" {
            let from = text(&confirm["old_version"]);
            let version = text(&confirm["version"]);
            return Some(Dialog::new("path-switch", format!("Открывать Path {version} из Hub?"), "Переключить")
                .text(format!("Сейчас Hub открывает старый Path {from}. Path {version} уже установлен. Сменится только путь запуска в native. Установки, настройки и Проводник Windows останутся без изменений."))
                .on_confirm(Self::on(json!({"ui":"accept"}), cx))
                .on_cancel(Self::on(json!({"ui":"dismiss"}), cx)));
        }
        let asking = !confirm.is_null();
        let id = if asking {
            confirm["id"].as_str()?
        } else {
            self.local["detail"].as_str()?
        };
        let product = self.local["catalog"]
            .as_array()?
            .iter()
            .find(|p| p["id"] == id);
        let empty = Value::Null;
        let p = product.unwrap_or(&empty);
        let a = &p["app"];
        let installed = a.is_object() || id == ID;
        let enabled = a["enabled"] == true;
        let name = self.display_name(id);
        let online = &self.data["online"];
        let offer = &online["offers"][id];
        let version = if asking && confirm["version"].is_string() {
            text(&confirm["version"])
        } else if installed {
            text(&self.data["versions"][id])
        } else if offer.is_object() {
            text(&offer["version"])
        } else {
            String::new()
        };
        let subtitle = if version.is_empty() {
            text(&p["help"])
        } else if asking && confirm["cmd"] == "apply" {
            format!("Версия {version}  ·  SHA-256 проверен")
        } else {
            format!("{}  ·  {version}", text(&p["help"]))
        };
        let dismiss = Self::on(json!({"ui":"dismiss"}), cx);
        if asking && confirm["cmd"] == "remove" {
            return Some(
                Dialog::new("confirm", format!("Удалить {name}?"), "Удалить")
                    .text(format!(
                        "{subtitle}\n\nСохрани работу в {name}: он закроется без вопросов и будет удалён с этого компьютера. Остальные программы не изменятся."
                    ))
                    .destructive()
                    .on_confirm(Self::on(json!({"ui":"accept"}), cx))
                    .on_cancel(dismiss),
            );
        }
        if asking {
            let message = if self.local["migration"] == true && id == "native.pack" {
                "Актуальный Pack использует другой установщик. Оставь папку по умолчанию, чтобы не затронуть старую установку. Hub не удалит старый Pack."
            } else if self.local["migration"] == true {
                "Мастер установит актуальный Path отдельно. Старая установка и её настройки останутся на месте. Если Hub продолжит открывать старый Path, нажми «Переключить»."
            } else if id == ID {
                "Hub закроется и запустит мастер обновления. Остальные приложения останутся на месте."
            } else if id == "native.shell" && installed {
                "Hub закроет панель перед обновлением Shell. После обновления её можно снова открыть вручную."
            } else if id == "native.shell" && offer["version"] == SHELL_TEST_PANEL_VERSION {
                "Тестовая панель на текущий сеанс. Проводник и панель задач Windows останутся на месте. После установки нажми «Показать тестовую панель». Автозапуска нет."
            } else if id == "native.shell" {
                "Дополнительная панель рядом с Проводником Windows. Установка не заменит оболочку Windows и не включит автозапуск. После установки нажми «Включить»."
            } else if installed {
                "Сохраните работу и закройте приложение, в том числе в трее. Затем запустите мастер обновления."
            } else {
                "Откроется мастер установки. Остальные приложения из каталога установлены не будут."
            };
            let (title, label) = if self.local["migration"] == true {
                (format!("Установить актуальный {name}?"), "Установить")
            } else if installed {
                (format!("Обновить {name}?"), "Обновить")
            } else {
                (format!("Установить {name}?"), "Установить")
            };
            return Some(
                Dialog::new("confirm", title, label)
                    .text(format!("{subtitle}\n\n{message}"))
                    .on_confirm(Self::on(json!({"ui":"accept"}), cx))
                    .on_cancel(dismiss),
            );
        }
        let mut about = format!("{subtitle}\n\n{}", text(&p["about"]));
        if let Some(reason) = online["issues"][id].as_str() {
            about.push_str(&format!("\n\n{reason}"));
        }
        let main = if offer.is_object() && !self.update_busy() {
            Some((
                "Загрузить",
                json!({"ui":"download","id":id,"version":offer["version"]}),
            ))
        } else if id == "native.shell" {
            self.shell_button()
        } else if enabled {
            Some(("Открыть", json!({"cmd":"open","id":id})))
        } else {
            None
        };
        let mut dialog = match main {
            Some((label, action)) => Dialog::new("detail", name, label)
                .cancel_label("Закрыть")
                .on_confirm(cx.listener(move |this, _, w, cx| {
                    this.local["detail"] = Value::Null;
                    this.act(action.clone(), w, cx);
                    cx.notify();
                })),
            None => Dialog::notice("detail", name, "Закрыть"),
        }
        .text(about.trim().to_owned())
        .on_cancel(dismiss);
        // Everything the application offers is in sight here, not only in the row's menu.
        for (label, _, action) in self.actions(p).into_iter().skip(1) {
            dialog = dialog.action(label, Self::on(action, cx));
        }
        Some(dialog)
    }
}

fn glyph(id: &str, size: f32, ink: Rgb) -> gpui::Svg {
    macro_rules! product {
        ($name:literal) => {
            include_bytes!(concat!("../assets/hub-ui/", $name, ".svg")) as &'static [u8]
        };
    }
    let bytes = match id {
        "native.hub" => product!("hub"),
        "native.path" => product!("path"),
        "native.flow" => product!("flow"),
        "native.pack" => product!("pack"),
        "native.srez" => product!("srez"),
        "native.clip" => product!("clip"),
        "native.run" => product!("run"),
        "native.shell" => product!("shell"),
        "native.peek" => product!("peek"),
        "native.find" => product!("find"),
        "native.disk" => product!("disk"),
        "native.shift" => product!("shift"),
        "native.ctrl" => product!("ctrl"),
        "native.term" => product!("term"),
        "native.task" => product!("task"),
        "native.dock" => product!("dock"),
        "native.note" => product!("note"),
        "native.audio" => product!("audio"),
        "native.clean" => product!("clean"),
        _ => product!("extension"),
    };
    gpui::svg()
        .data(bytes)
        .size(px(size))
        .text_color(gpui_rgb(ink))
}

type Action = (&'static str, Icon, Value);

impl Desktop {
    fn reset_scroll(&self) {
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
    }

    fn queued(&self) -> bool {
        self.data["online"]["queue"]
            .as_array()
            .is_some_and(|q| !q.is_empty())
    }

    fn update_busy(&self) -> bool {
        let o = &self.data["online"];
        o["checking"] == true
            || !o["downloading"].is_null()
            || !o["ready"].is_null()
            || !self.data["installing"].is_null()
            || self.queued()
    }

    fn batch(&self) -> Vec<(&str, &Value)> {
        self.data["online"]["offers"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(id, o)| {
                *id != ID && *id != "native.shell" && o["fresh"] != true && o["migration"] != true
            })
            .map(|(id, o)| (id.as_str(), o))
            .collect()
    }

    fn shell_button(&self) -> Option<(&'static str, Value)> {
        if !self.data["removable"]
            .as_array()?
            .iter()
            .any(|id| id == "native.shell")
        {
            return None;
        }
        let running = self.data["shell_running"].as_bool()?;
        let label = match (
            self.data["versions"]["native.shell"] == SHELL_TEST_PANEL_VERSION,
            running,
        ) {
            (true, false) => "Показать тестовую панель",
            (true, true) => "Убрать тестовую панель",
            (false, false) => "Включить",
            (false, true) => "Отключить",
        };
        Some((label, json!({"cmd":"shell_session","enabled":!running})))
    }

    fn actions(&self, p: &Value) -> Vec<Action> {
        let id = p["id"].as_str().unwrap_or_default();
        let mut a = vec![("Подробности", Icon::Info, json!({"ui":"detail","id":id}))];
        if id == ID {
            return a;
        }
        let app = &p["app"];
        if !app.is_object() {
            if self.data["online"]["ready"] == id {
                a.push((
                    "Отменить загрузку",
                    Icon::Dismiss,
                    json!({"cmd":"cancel_download"}),
                ));
            }
            return a;
        }
        let linked = app["enabled"] == true;
        if linked {
            for action in app["actions"].as_array().into_iter().flatten() {
                match action.as_str() {
                    Some("srez.capture.open") => {
                        a.push(("Сделать снимок", Icon::Camera, json!({"cmd":"capture"})));
                        a.push(("Настройки Среза", Icon::Settings, json!({"cmd":"settings"})));
                    }
                    Some("clip.history.pause") => {
                        a.push((
                            "Приостановить историю",
                            Icon::Pause,
                            json!({"cmd":"pause","paused":true}),
                        ));
                        a.push((
                            "Возобновить историю",
                            Icon::Play,
                            json!({"cmd":"pause","paused":false}),
                        ));
                    }
                    _ => {}
                }
            }
        }
        if self.data["online"]["ready"] == id {
            a.push((
                "Отменить загрузку",
                Icon::Dismiss,
                json!({"cmd":"cancel_download"}),
            ));
        }
        if id == "native.shell" {
            if let Some((label, action)) = self.shell_button() {
                a.push((label, Icon::Desktop, action));
            }
        } else if linked {
            a.push(("Открыть", Icon::Open, json!({"cmd":"open","id":id})));
        }
        a.push((
            "Открыть папку",
            Icon::FolderOpen,
            json!({"cmd":"folder","id":id}),
        ));
        if id != "native.shell" {
            a.push((
                if linked {
                    "Отключить связь"
                } else {
                    "Включить связь"
                },
                Icon::Link,
                json!({"cmd":"link","id":id,"enabled":!linked}),
            ));
        }
        let direct = self.data["removable"]
            .as_array()
            .is_some_and(|r| r.contains(&p["id"]));
        if direct {
            if !self.update_busy() {
                a.push((
                    "Удалить",
                    Icon::Delete,
                    json!({"ui":"ask","action":{"cmd":"remove","id":id}}),
                ));
            }
        } else {
            a.push((
                "Удалить в Windows",
                Icon::Delete,
                json!({"cmd":"installed_apps"}),
            ));
        }
        a
    }

    fn menu_overlay(&self, cx: &mut Context<Self>) -> Option<Menu> {
        let (id, point) = self.menu.as_ref()?;
        let h = json!({"id":ID});
        let p = if id == ID {
            &h
        } else {
            self.local["catalog"]
                .as_array()?
                .iter()
                .find(|p| p["id"] == *id)?
        };
        let items = self
            .actions(p)
            .into_iter()
            .map(|(label, icon, action)| {
                MenuItem::new(label)
                    .icon(icon)
                    .on_click(Self::on(action, cx))
            })
            .collect();
        Some(
            Menu::new(SharedString::from(format!("menu-{id}")), items)
                .at(*point)
                .on_close(cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                })),
        )
    }

    fn row(
        &self,
        p: &Value,
        narrow: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let c = NativeTheme::get(cx).tokens.colors;
        let id = p["id"].as_str().unwrap_or_default();
        let app = &p["app"];
        let installed = app.is_object() || id == ID;
        let enabled = app["enabled"] == true;
        let o = &self.data["online"];
        let offer = &o["offers"][id];
        let last = &self.local["last_download"];
        let version = if id == ID {
            env!("CARGO_PKG_VERSION")
        } else {
            self.data["versions"][id].as_str().unwrap_or("")
        };
        let working = self.data["installing"] == id;
        let fetching = o["downloading"] == id;
        let staged = o["ready"] == id;
        let queued = o["queue"].as_array().is_some_and(|q| q.contains(&p["id"]));
        let busy = self.update_busy();
        let failure = o["failures"][id].as_str().or_else(|| {
            if last == id && !fetching && !staged && !working {
                o["error"].as_str()
            } else {
                None
            }
        });
        let (status, control): (AnyElement, Option<(&str, Value, bool, bool)>) = if working {
            (
                div()
                    .child(if self.data["removing"] == true {
                        "Удаляем…"
                    } else {
                        "Устанавливаем…"
                    })
                    .into_any_element(),
                None,
            )
        } else if fetching {
            let percent = o["percent"].as_f64().unwrap_or_default().clamp(0., 100.) as f32;
            let name = if percent >= 100. {
                "Проверяем SHA-256".into()
            } else {
                format!("Загрузка · {percent:.0} %")
            };
            let bar = div()
                .w_full()
                .h(px(4.))
                .rounded(px(2.))
                .bg(gpui_rgb(c.edge))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(percent / 100.))
                        .rounded(px(2.))
                        .bg(gpui_rgb(c.ink)),
                );
            (
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().truncate().child(name))
                    .child(bar)
                    .into_any_element(),
                (!self.queued())
                    .then(|| ("Отменить", json!({"cmd":"cancel_download"}), false, false)),
            )
        } else if staged && !self.queued() {
            (
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(gpui_rgb(c.success))
                    .child(icon_in(Icon::CheckmarkCircle, c.success, cx))
                    .child(div().truncate().child("SHA-256 проверен"))
                    .into_any_element(),
                Some((
                    "Установить",
                    json!({"ui":"ask","migration":offer["migration"],"action":{"cmd":"apply","id":id,"version":offer["version"]}}),
                    true,
                    false,
                )),
            )
        } else if queued {
            (div().child("В очереди").into_any_element(), None)
        } else if let Some(reason) = failure.filter(|_| offer.is_object()) {
            (
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(gpui_rgb(c.danger))
                    .child(icon_in(Icon::Warning, c.danger, cx))
                    .child(div().min_w_0().truncate().child(reason.to_owned()))
                    .into_any_element(),
                Some((
                    "Повторить",
                    json!({"ui":"download","id":id,"version":offer["version"]}),
                    false,
                    busy,
                )),
            )
        } else if id == "native.path" && self.data["path_switch"].is_object() {
            let path = &self.data["path_switch"];
            (
                div()
                    .min_w_0()
                    .truncate()
                    .child(format!(
                        "Старый {} · установлен {}",
                        text(&path["old_version"]),
                        text(&path["version"])
                    ))
                    .into_any_element(),
                Some((
                    "Переключить",
                    json!({
                        "ui":"ask", "action": {"cmd":"switch_path", "old_version":path["old_version"], "version":path["version"]}
                    }),
                    true,
                    busy,
                )),
            )
        } else if offer.is_object() {
            let latest = text(&offer["version"]);
            let v = div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.))
                .when(installed && !version.is_empty(), |d| {
                    d.child(version.to_owned())
                        .child(icon_in(Icon::ArrowRight, c.muted, cx))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(gpui_rgb(c.ink))
                        .child(latest),
                );
            (
                v.into_any_element(),
                Some((
                    if installed && offer["migration"] != true {
                        "Обновить"
                    } else {
                        "Загрузить"
                    },
                    json!({"ui":"download","id":id,"version":offer["version"]}),
                    false,
                    busy,
                )),
            )
        } else if installed {
            (
                div()
                    .truncate()
                    .child(if version.is_empty() {
                        "Версия неизвестна".to_owned()
                    } else {
                        version.to_owned()
                    })
                    .into_any_element(),
                if id == "native.shell" {
                    self.shell_button()
                        .map(|(label, action)| (label, action, false, false))
                } else {
                    enabled.then(|| ("Открыть", json!({"cmd":"open","id":id}), false, false))
                },
            )
        } else {
            let label = if p["planned"] == true {
                "В планах"
            } else if o["checking"] == true {
                "Проверяем…"
            } else if o["checked"].is_null() {
                "Нужна проверка"
            } else {
                "Нет установщика"
            };
            let retry = matches!(id, "native.pack" | "native.shell") && o["issues"][id].is_string();
            (
                div()
                    .truncate()
                    .child(if retry {
                        "Не проверено"
                    } else {
                        label
                    })
                    .into_any_element(),
                retry.then(|| ("Подробнее", json!({"ui":"detail","id":id}), false, false)),
            )
        };

        let hint = if installed && id == "native.shell" && self.shell_button().is_none() {
            "Проверь установку или закрой другую копию Shell".to_owned()
        } else if installed && !offer.is_object() && self.page == "updates" {
            if let Some(reason) = o["issues"][id].as_str() {
                reason.to_owned()
            } else if o["current"]
                .as_array()
                .is_some_and(|ids| ids.contains(&p["id"]))
            {
                "Новых версий нет".to_owned()
            } else if o["checking"] == true {
                "Ожидает проверки".to_owned()
            } else {
                "Не проверено · нажми F5".to_owned()
            }
        } else if installed && id == "native.shell" && version == SHELL_TEST_PANEL_VERSION {
            "Панель окон".to_owned()
        } else if id == "native.flow" && enabled && self.data["flow"].is_string() {
            text(&self.data["flow"])
        } else {
            let mut help = text(&p["help"]);
            if app.is_object() && !enabled {
                if !help.is_empty() {
                    help.push_str(" · ");
                }
                help.push_str("автономно");
            }
            help
        };

        let focus = w
            .use_keyed_state(
                SharedString::from(format!("details-focus-{id}")),
                cx,
                |_, cx| cx.focus_handle().tab_stop(true),
            )
            .read(cx)
            .clone();
        let ring = focus.is_focused(w) && w.last_input_was_keyboard();
        let details = json!({"ui":"detail","id":id});
        let menu = json!({"ui":"menu","id":id});
        let wide_shell_action = id == "native.shell"
            && version == SHELL_TEST_PANEL_VERSION
            && control
                .as_ref()
                .is_some_and(|(_, cmd, _, _)| cmd["cmd"] == "shell_session");
        let primary_width = if wide_shell_action {
            SHELL_TEST_PANEL_ACTION_WIDTH
        } else {
            94.
        };
        let primary = control.map(|(label, cmd, primary, disabled)| {
            let button = Self::button(format!("row-control-{id}"), label, cmd, cx)
                .kind(if primary {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Quiet
                })
                .disabled(disabled);
            div()
                .w(px(primary_width + 6.))
                .flex()
                .justify_end()
                .child(if wide_shell_action {
                    button.compact_row_width(px(primary_width))
                } else {
                    button.compact_row()
                })
        });
        div()
            .id(SharedString::from(format!("hub-row-{id}")))
            .h(px(56.))
            .w_full()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .border_b_1()
            .border_color(gpui_rgb(c.rule))
            .hover(move |d| d.bg(gpui_rgb(c.hover)))
            .child(
                div()
                    .id(SharedString::from(format!("hub-detail-{id}")))
                    .h_full()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .items_center()
                    .track_focus(&focus)
                    .cursor_pointer()
                    .border_1()
                    .border_color(if ring {
                        gpui_rgb(c.focus).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .rounded(px(6.))
                    .on_click(Self::on(details.clone(), cx))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener({
                            let menu = menu.clone();
                            move |this, _, w, cx| {
                                this.act(menu.clone(), w, cx);
                                cx.notify();
                            }
                        }),
                    )
                    .on_key_down(cx.listener({
                        let menu = menu.clone();
                        move |this, e: &KeyDownEvent, w, cx| {
                            let k = e.keystroke.key.as_str();
                            if k == "enter" || k == "space" {
                                this.act(details.clone(), w, cx);
                            } else if k == "menu" || k == "f10" && e.keystroke.modifiers.shift {
                                this.act(menu.clone(), w, cx);
                            } else {
                                return;
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .size(px(32.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .child(glyph(id, 23., c.ink)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(text(&p["name"])),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(gpui_rgb(c.muted))
                                    .child(hint),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(if wide_shell_action {
                        70.
                    } else if narrow {
                        112.
                    } else {
                        168.
                    }))
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(gpui_rgb(c.muted))
                    .child(status),
            )
            .child(
                div()
                    .w(px(primary_width + 48.))
                    .flex_none()
                    .flex()
                    .gap(px(7.))
                    .items_center()
                    .justify_end()
                    .children(primary)
                    .child(
                        IconButton::new(
                            SharedString::from(format!("more-{id}")),
                            Icon::MoreHorizontal,
                            format!("Действия: {}", text(&p["name"])),
                        )
                        .selected(self.menu.as_ref().is_some_and(|(key, _)| key == id))
                        .on_click(Self::on(menu, cx)),
                    ),
            )
    }

    fn section(&self, title: &'static str, count: usize, cx: &App) -> Div {
        let c = NativeTheme::get(cx).tokens.colors;
        div()
            .h(px(33.))
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .mt(px(7.))
            .px(px(8.))
            .border_b_1()
            .border_color(gpui_rgb(c.rule))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(gpui_rgb(c.muted))
                    .child(count.to_string()),
            )
    }

    fn matches(&self, p: &Value) -> bool {
        let hay = ["id", "name", "help", "tags", "group"]
            .map(|k| text(&p[k]))
            .join(" ")
            .to_lowercase();
        self.search
            .to_lowercase()
            .split_whitespace()
            .all(|word| hay.contains(word))
    }

    fn apps(&self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = NativeTheme::get(cx).tokens.colors;
        let Some(catalog) = self.local["catalog"].as_array() else {
            return Loading::new("Загрузка каталога…").into_any_element();
        };
        let o = &self.data["online"];
        let updates = update_count(&self.data);
        let busy = self.update_busy();
        let narrow = f32::from(w.viewport_size().width) < 870.;
        let checking_updates = self.page == "updates" && o["checking"] == true;
        let first_check = checking_updates && !o["checked"].is_number();
        let repeat_check = checking_updates && !first_check;
        let (title, sub) = match self.page.as_str() {
            "installed" => ("Установленные", "Программы native. на этом ПК".to_owned()),
            "available" => (
                "Доступные",
                "Совместимые установщики из GitHub Releases".to_owned(),
            ),
            "updates" => (
                "Обновления",
                if repeat_check {
                    "Проверяем обновления…".into()
                } else if updates > 0 {
                    format!("Доступно обновлений: {updates}")
                } else if o["error"].is_string()
                    || o["issues"].as_object().is_some_and(|m| !m.is_empty())
                {
                    "Не все выпуски удалось проверить".into()
                } else if o["checked"].is_number() {
                    "Доступных обновлений: 0".into()
                } else {
                    "Проверка выпусков GitHub".into()
                },
            ),
            _ => (
                "Программы native.",
                "Установка и обновление приложений на этом ПК".to_owned(),
            ),
        };
        let heading = div()
            .flex()
            .items_end()
            .justify_between()
            .gap(px(12.))
            .pb(px(10.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(24.))
                            .line_height(px(28.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .h(px(16.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(gpui_rgb(c.muted))
                            .when(repeat_check, |row| {
                                row.child(update_spinner(12., c.muted, cx))
                            })
                            .child(div().min_w_0().truncate().child(sub)),
                    ),
            )
            .when(
                matches!(self.page.as_str(), "main" | "updates") && !self.batch().is_empty(),
                |d| {
                    d.child(
                        Self::button("batch", "Обновить всё", json!({"ui":"batch"}), cx)
                            .icon(Icon::ArrowDownload)
                            .primary()
                            .disabled(busy),
                    )
                },
            );
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .px(px(22.))
            .pt(px(18.))
            .pb(px(10.))
            .child(heading);
        if first_check {
            return panel
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .items_center()
                        .gap(px(10.))
                        .child(update_spinner(24., c.ink, cx))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(gpui_rgb(c.muted))
                                .child("Проверяем обновления…"),
                        ),
                )
                .into_any_element();
        }
        let mut list = div()
            .id("hub-apps")
            .min_w_0()
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if self.queued() {
            let queue = o["queue"].as_array().cloned().unwrap_or_default();
            let total = o["total"].as_u64().unwrap_or(queue.len() as u64);
            let current = queue.first().and_then(Value::as_str).unwrap_or_default();
            let msg = format!(
                "Обновляем {} из {total} · {}",
                total.saturating_sub(queue.len() as u64) + 1,
                self.display_name(current)
            );
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .p(px(8.))
                    .rounded(px(6.))
                    .bg(gpui_rgb(c.canvas))
                    .child(div().min_w_0().truncate().child(msg))
                    .child(
                        Self::button(
                            "batch-stop",
                            "Остановить",
                            json!({"cmd":"cancel_download"}),
                            cx,
                        )
                        .icon(Icon::Dismiss),
                    ),
            );
        }
        if let Some(error) = o["error"]
            .as_str()
            .filter(|_| matches!(self.page.as_str(), "main" | "updates"))
        {
            list = list.child(Banner::new("update-error", error.to_owned()).error());
        }
        let installed = |p: &Value| p["app"].is_object();
        let offered = |p: &Value| {
            p["id"].as_str().is_some_and(|id| {
                o["offers"][id].is_object()
                    || (id == "native.path" && self.data["path_switch"].is_object())
            })
        };
        let active = |p: &Value| {
            ["downloading", "ready"]
                .into_iter()
                .any(|k| p["id"] == o[k])
                || self.data["installing"] == p["id"]
        };
        let mut sections: Vec<(&'static str, Vec<&Value>)> = vec![];
        let self_product = json!({"id":ID,"name":"Hub","help":"Центр управления native."});
        let found: Vec<_> = catalog.iter().filter(|p| self.matches(p)).collect();
        let mut push = |label, f: &dyn Fn(&Value) -> bool| {
            sections.push((label, found.iter().copied().filter(|p| f(p)).collect()))
        };
        if matches!(self.page.as_str(), "main" | "updates") {
            push("Доступны обновления", &|p| {
                installed(p) && offered(p)
            });
            if o["offers"][ID].is_object() && self.matches(&self_product) {
                sections.push(("Сам Hub", vec![&self_product]));
            }
        }
        if matches!(self.page.as_str(), "main" | "updates") {
            sections.push((
                "Установленные",
                found
                    .iter()
                    .copied()
                    .filter(|p| installed(p) && !offered(p))
                    .collect(),
            ));
        }
        if self.page == "installed" {
            sections.push((
                "Программы",
                found.iter().copied().filter(|p| installed(p)).collect(),
            ));
        }
        if matches!(self.page.as_str(), "main" | "available") {
            sections.push((
                "Можно установить",
                found
                    .iter()
                    .copied()
                    .filter(|p| !installed(p) && (offered(p) || active(p)))
                    .collect(),
            ));
        }
        if self.page == "updates" {
            sections.push((
                "Установка",
                found
                    .iter()
                    .copied()
                    .filter(|p| !installed(p) && active(p))
                    .collect(),
            ));
            // A missing installation must not look like a checked, up-to-date app.
            // These are fresh setups, excluded from the count and from Update All.
            sections.push((
                "Hub не нашёл на этом ПК",
                found
                    .iter()
                    .copied()
                    .filter(|p| !installed(p) && offered(p) && !active(p))
                    .collect(),
            ));
        }
        if self.page == "main" || self.page == "updates" {
            sections.push((
                "Требуют проверки",
                found
                    .iter()
                    .copied()
                    .filter(|p| {
                        !installed(p)
                            && !offered(p)
                            && !active(p)
                            && matches!(p["id"].as_str(), Some("native.pack" | "native.shell"))
                    })
                    .collect(),
            ));
        }
        let mut any = false;
        for (label, rows) in sections {
            if rows.is_empty() {
                continue;
            }
            any = true;
            list = list.child(self.section(label, rows.len(), cx));
            for p in rows {
                list = list.child(self.row(p, narrow, w, cx));
            }
        }
        let pending: Vec<_> = found
            .iter()
            .copied()
            .filter(|p| {
                !installed(p)
                    && !offered(p)
                    && !active(p)
                    && !(self.page == "main"
                        && matches!(p["id"].as_str(), Some("native.pack" | "native.shell")))
            })
            .collect();
        if !pending.is_empty()
            && (self.page == "available"
                || self.page == "main" && (!any || !self.search.trim().is_empty()))
        {
            any = true;
            let show = self.local["show_planned"] == true || !self.search.trim().is_empty();
            list = list.child(
                self.section("Без установщика", pending.len(), cx)
                    .child(div().flex_1())
                    .child(
                        Self::button(
                            "show-planned",
                            if show {
                                "Свернуть"
                            } else {
                                "Показать"
                            },
                            json!({"ui":"planned"}),
                            cx,
                        )
                        .kind(ButtonKind::Toolbar)
                        .icon(if show {
                            Icon::ChevronUp
                        } else {
                            Icon::ChevronDown
                        }),
                    ),
            );
            if show {
                for p in pending {
                    list = list.child(self.row(p, narrow, w, cx));
                }
            }
        }
        if self.page == "updates" {
            if let Some(issues) = o["issues"].as_object().filter(|m| !m.is_empty()) {
                let mut unique = std::collections::BTreeSet::new();
                let reasons: Vec<_> = issues
                    .iter()
                    .filter_map(|(id, error)| {
                        if !self.search.trim().is_empty()
                            && !found.iter().any(|p| p["id"] == id.as_str())
                            && !(id == ID && self.matches(&self_product))
                        {
                            return None;
                        }
                        let error = text(error);
                        let global = error.contains("GitHub") || error.contains("соединения");
                        if global && !unique.insert(error.clone()) {
                            return None;
                        }
                        Some(if global {
                            error
                        } else {
                            format!("{} · {error}", self.display_name(id))
                        })
                    })
                    .collect();
                if !reasons.is_empty() {
                    any = true;
                    list = list.child(self.section("Не удалось проверить", reasons.len(), cx));
                    for reason in reasons {
                        list = list.child(
                            div()
                                .px(px(8.))
                                .py(px(8.))
                                .text_color(gpui_rgb(c.muted))
                                .child(reason),
                        );
                    }
                }
            }
        }
        if !any {
            let empty = if !self.search.trim().is_empty() {
                Empty::new("Ничего не найдено")
                    .action("Очистить поиск", Self::on(json!({"ui":"clear"}), cx))
            } else if self.page == "installed" {
                Empty::new("Здесь пока нет установленных программ").action(
                    "Доступные",
                    Self::on(json!({"ui":"page","page":"available"}), cx),
                )
            } else if self.page == "updates" && o["checked"].is_number() {
                Empty::new("Нет доступных обновлений")
            } else {
                Empty::new("Проверьте выпуски, чтобы найти установщики")
            };
            list = list.child(empty);
        }
        panel
            .child(list)
            .children(self.menu_overlay(cx))
            .into_any_element()
    }
}

impl Render for Desktop {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = NativeTheme::get(cx).tokens.colors;
        let updates = update_count(&self.data);
        let side = Navigation::new(
            "pages",
            PAGES
                .iter()
                .map(|(id, text, icon)| {
                    let item = NavItem::new(*icon, *text);
                    if *id == "updates" && updates > 0 {
                        item.badge(updates.to_string())
                    } else {
                        item
                    }
                })
                .collect(),
        )
        .title("Программы")
        .compact_navigation()
        .current(PAGES.iter().position(|p| p.0 == self.page))
        .on_select(cx.listener(|this, index: &usize, w, cx| {
            this.act(json!({"ui":"page","page":PAGES[*index].0}), w, cx);
            cx.notify();
        }));
        let footer = Navigation::new(
            "footer",
            vec![
                NavItem::new(Icon::Settings, "Настройки"),
                NavItem::new(Icon::Window, "Приложения ОС")
                    .help("Установленные приложения Windows"),
            ],
        )
        .compact_navigation()
        .current((self.page == "core").then_some(0))
        .on_select(cx.listener(|this, i: &usize, w, cx| {
            let action = if *i == 0 {
                json!({"ui":"page","page":"core"})
            } else {
                json!({"cmd":"installed_apps"})
            };
            this.act(action, w, cx);
            cx.notify();
        }));
        let status = self.data["status"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let o = &self.data["online"];
                if o["checking"] == true {
                    "Проверяем выпуски GitHub…".into()
                } else if !o["downloading"].is_null() {
                    "Загрузка из GitHub Releases".into()
                } else if !o["ready"].is_null() {
                    "Установщик загружен и проверен".into()
                } else if o["error"].is_string() {
                    text(&o["error"])
                } else if o["issues"]
                    .as_object()
                    .is_some_and(|issues| !issues.is_empty())
                {
                    "Не все выпуски удалось проверить".into()
                } else if let Some(checked) = o["checked"].as_u64() {
                    let seconds = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |time| time.as_secs().saturating_sub(checked));
                    match seconds {
                        0..=59 => "Проверено только что · GitHub".into(),
                        60..=3599 => format!("Проверено {} мин назад · GitHub", seconds / 60),
                        _ => format!("Проверено {} ч назад · GitHub", seconds / 3600),
                    }
                } else {
                    "Выпуски ещё не проверены".into()
                }
            });
        let busy = self.update_busy();
        let tools = div()
            .w_full()
            .h_full()
            .pb(px(4.))
            .flex()
            .gap(px(8.))
            .items_center()
            .when(self.searchable(), |d| {
                d.child(
                    div()
                        .w(px(268.))
                        .max_w(gpui::relative(0.54))
                        .relative()
                        .child(
                            TextField::new(&self.query)
                                .icon(Icon::Search)
                                .clearable("Очистить поиск"),
                        )
                        .when(self.search.is_empty(), |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .right(px(8.))
                                    .top(px(7.))
                                    .h(px(18.))
                                    .px(px(5.))
                                    .bg(gpui_rgb(c.canvas))
                                    .border_1()
                                    .border_color(gpui_rgb(c.edge))
                                    .rounded(px(4.))
                                    .text_size(px(10.))
                                    .text_color(gpui_rgb(c.muted))
                                    .child("Ctrl+F"),
                            )
                        }),
                )
            })
            .child(div().min_w_0().flex_1())
            .child(
                Self::button(
                    "check",
                    "Проверить обновления",
                    json!({"cmd":"check_updates"}),
                    cx,
                )
                .icon(Icon::ArrowSync)
                .kind(ButtonKind::Toolbar)
                .disabled(busy),
            );
        let content = if self.page == "core" {
            self.settings(cx).into_any_element()
        } else {
            self.apps(w, cx)
        };
        Frame::new("Hub")
            .flat_sidebar_frame(glyph(ID, 15., c.ink))
            .sidebar(side)
            .sidebar_footer(footer)
            .address(tools)
            .status(status, concat!("Hub ", env!("CARGO_PKG_VERSION")))
            .content(content)
            .dialog(self.dialog(cx))
            .on_key(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                this.key(e, w, cx);
                cx.notify();
            }))
    }
}
