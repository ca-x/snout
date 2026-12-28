use crate::controller::{
    self, AppearanceTask, Check, Command, Controller, Paths, Snapshot, Status, ThemeTask,
};
use crate::theme::{
    accent, canvas, danger, ink, line, muted, on_accent, radius, selection, sidebar_surface,
    surface,
};
use base64::prelude::*;
use nsh_base::theme;
use nsh_base::{button, input, progress, tab, tabs, SelectItem, SelectValue};
use nsh_core::animation::{KeyframeTiming, MotionChannel, MotionSpec};
use nsh_core::element::{on_key, ImageSrc};
use nsh_core::prelude::*;
use nsh_ui::{
    alert, alert_action, alert_description, alert_title, empty, empty_description, empty_header,
    empty_media, empty_title, icon, switch, AlertVariant, ButtonVariant, EmptyMediaVariant,
    IconName,
};
use snout::application::{self, UpdateAction};
use snout::cli::CompletionShell;
use snout::i18n::Lang;
use snout::skin;
use snout::types::{Config, DesktopTheme, Schema};
use std::collections::HashSet;
use std::time::Duration;

mod personalization;
mod update_experience;

#[derive(Clone, PartialEq, Props)]
pub struct AppProps {
    #[prop(default)]
    pub config_path: Prop<SharedString>,
    #[prop(default)]
    pub rime_path: Prop<SharedString>,
    #[prop(default)]
    pub cache_path: Prop<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Overview,
    Schemes,
    Appearance,
    Settings,
    Activity,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonStyle {
    Primary,
    Secondary,
    Quiet,
    Destructive,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    AppUpdate,
    Update(UpdateAction),
    Save,
    ResetExclusions,
    Install,
    Skins,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemePage {
    Local,
    Market,
}

#[derive(Clone, Copy)]
struct Ui {
    controller: Stored<Controller>,
    state: Signal<Snapshot>,
    draft: Signal<Config>,
    dirty: Signal<bool>,
    saving: Signal<bool>,
    saving_exclusion: Signal<bool>,
    page: Signal<Page>,
    settings_tab: Signal<SharedString>,
    error: Signal<Option<String>>,
    pending: Signal<Option<Pending>>,
    exclusion: Signal<String>,
    editing_exclusion: Signal<Option<usize>>,
    last_wanxiang: Signal<Schema>,
    candidate: Signal<Option<u8>>,
    selected_skins: Signal<HashSet<String>>,
    default_skin: Signal<String>,
    light_theme: Signal<String>,
    dark_theme: Signal<String>,
    light_round: Signal<bool>,
    dark_round: Signal<bool>,
    diagnostics_open: Signal<bool>,
    theme_filter: Signal<String>,
    market_filter: Signal<String>,
    theme_page: Signal<ThemePage>,
    theme_repository: Signal<Option<u64>>,
    commit_focused: Signal<bool>,
    save_focus: Signal<bool>,
    content_ref: ElementRef,
    commit_ref: ElementRef,
    navigation_refs: [ElementRef; 5],
    install_ref: ElementRef,
    status_ref: ElementRef,
    json_open: Signal<bool>,
    activity_logs_open: Signal<bool>,
}

impl Ui {
    fn tr(self, en: &'static str, zh: &'static str) -> &'static str {
        if self.lang() == Lang::Zh {
            zh
        } else {
            en
        }
    }

    fn lang(self) -> Lang {
        self.draft.with(|config| Lang::from_str(&config.language))
    }

    fn locale(self) -> &'static str {
        crate::i18n::locale(self.lang())
    }

    // A profile can travel between machines. Fall back without rewriting its preference.
    fn desktop_theme(self) -> DesktopTheme {
        match self.draft.with(|config| config.desktop_theme) {
            DesktopTheme::Omarchy if !self.state.with(|state| state.omarchy_available) => {
                DesktopTheme::System
            }
            mode => mode,
        }
    }

    fn message(self, key: &str) -> String {
        t!(key, locale = self.locale())
    }

    fn scheme_name(self, schema: Schema) -> String {
        schema.display_name_lang(self.lang())
    }

    fn navigate(self, page: Page) {
        if self.page.get() != page {
            self.save_focus.set(false);
            self.page.set(page);
            self.content_ref.scroll_to(point(px(0.0), px(0.0)), false);
        }
    }

    fn locked(self) -> bool {
        self.state
            .with(|state| state.busy || state.config.is_none() || state.app_update.installed)
            || self.pending.get().is_some()
    }

    fn stop_countdown(self) {
        self.controller.with(Controller::stop_countdown);
        if self
            .state
            .with(|state| state.countdown.is_some() || state.auto_update_due)
        {
            self.state.update(|state| {
                state.countdown = None;
                state.auto_update_due = false;
            });
        }
    }

    fn edit(self, update: impl FnOnce(&mut Config)) {
        self.stop_countdown();
        self.draft.update(update);
        self.dirty.set(self.state.with(|state| {
            state
                .config
                .as_ref()
                .is_none_or(|saved| saved != &self.draft.get())
        }));
        self.error.set(None);
    }

    fn send(self, command: Command) {
        if self.dirty.get()
            && !matches!(
                command,
                Command::Save(_) | Command::InstallScheme { .. } | Command::Export { .. }
            )
        {
            self.error.set(Some(
                self.tr(
                    "Save or revert your settings first.",
                    "请先保存或还原设置。",
                )
                .into(),
            ));
            return;
        }
        let background = matches!(command, Command::CheckUpdates | Command::CheckAppUpdate);
        let result = self
            .controller
            .with(|controller| controller.submit(command));
        match result {
            Ok(()) => {
                if !background {
                    self.error.set(None);
                }
                self.state.set(
                    self.controller
                        .with(|controller| controller.snapshot.clone()),
                );
            }
            Err(error) => self.error.set(Some(error.to_string())),
        }
    }

    fn request(self, pending: Pending) {
        if self.locked() {
            return;
        }
        self.controller.with(Controller::stop_countdown);
        if pending == Pending::Save {
            self.save_focus.set(self.commit_focused.get());
        }
        if matches!(pending, Pending::Save | Pending::Install) {
            if let Err(error) = application::validate_settings(&self.draft.get()) {
                self.error.set(Some(error.to_string()));
                return;
            }
            if pending == Pending::Save && !self.patch_will_change() {
                self.saving.set(true);
                self.send(Command::Save(Box::new(self.draft.get())));
                return;
            }
        } else if self.dirty.get() {
            self.error.set(Some(
                self.tr(
                    "Save or revert your settings first.",
                    "请先保存或还原设置。",
                )
                .into(),
            ));
            return;
        }
        self.pending.set(Some(pending));
    }

    fn confirm(self, preserve: bool) {
        let Some(pending) = self.pending.get() else {
            return;
        };
        self.pending.set(None);
        let command = match pending {
            Pending::AppUpdate => Command::InstallAppUpdate,
            Pending::Update(action) => {
                self.navigate(Page::Activity);
                Command::Update { action, preserve }
            }
            Pending::Save => {
                self.saving.set(true);
                Command::Save(Box::new(self.draft.get()))
            }
            Pending::ResetExclusions => Command::ResetExclusions,
            Pending::Install => {
                self.saving.set(true);
                self.navigate(Page::Activity);
                self.status_ref.focus();
                Command::InstallScheme {
                    config: Box::new(self.draft.get()),
                    preserve,
                }
            }
            Pending::Skins => Command::ApplySkins {
                keys: self.selected_skins.get().into_iter().collect(),
                default: self.default_skin.get(),
            },
        };
        self.send(command);
    }

    fn patch_will_change(self) -> bool {
        self.state.with(|state| {
            state.config.as_ref().is_some_and(|saved| {
                self.draft
                    .with(|draft| application::model_patch_change(saved, draft).is_some())
            })
        })
    }

    fn cancel_confirmation(self) {
        self.save_focus.set(false);
        self.pending.set(None);
    }

    fn restore_saved_focus(self) {
        spawn(async move {
            next_frame().await;
            if self.save_focus.get() {
                self.save_focus.set(false);
                if self.page.get() == Page::Schemes {
                    self.install_ref.focus();
                } else {
                    self.navigation_refs[self.page.get() as usize].focus();
                }
            }
        });
    }

    fn restore_commit_focus(self) {
        if self.commit_focused.get() {
            self.commit_focused.set(false);
            if self.page.get() == Page::Schemes {
                self.install_ref.focus();
            } else {
                self.navigation_refs[self.page.get() as usize].focus();
            }
        }
    }

    fn revert(self) {
        if let Some(config) = self.state.with(|state| state.config.clone()) {
            self.restore_commit_focus();
            self.last_wanxiang.set(if config.schema.is_wanxiang() {
                config.schema
            } else {
                Schema::WanxiangBase
            });
            self.draft.set(config);
            self.dirty.set(false);
            self.error.set(None);
        }
    }

    fn sync_theme_selection(self, next: &Snapshot) {
        let changed = self.state.with(|previous| {
            !previous.fcitx_supported
                || previous.fcitx_selection != next.fcitx_selection
                || previous.light_rounded != next.light_rounded
                || previous.dark_rounded != next.dark_rounded
        });
        if changed {
            self.light_theme.set(
                next.fcitx_selection
                    .light
                    .clone()
                    .unwrap_or_else(|| "catppuccin-latte-sky".into()),
            );
            self.dark_theme.set(
                next.fcitx_selection
                    .dark
                    .clone()
                    .unwrap_or_else(|| "catppuccin-mocha-sky".into()),
            );
            self.light_round.set(next.light_rounded.unwrap_or(true));
            self.dark_round.set(next.dark_rounded.unwrap_or(true));
        }
    }

    fn theme_changed(self) -> bool {
        self.state.with(|state| {
            state.fcitx_selection.light.as_deref() != Some(self.light_theme.get().as_str())
                || state.fcitx_selection.dark.as_deref() != Some(self.dark_theme.get().as_str())
                || (skin::fcitx5::theme_supports_optional_rounding(&self.light_theme.get())
                    && state.light_rounded != Some(self.light_round.get()))
                || (skin::fcitx5::theme_supports_optional_rounding(&self.dark_theme.get())
                    && state.dark_rounded != Some(self.dark_round.get()))
        })
    }

    fn can_apply_theme(self) -> bool {
        if self.dirty.get() {
            return false;
        }
        self.theme_changed()
            || self.state.with(|state| {
                matches!(state.theme_task, Some(ThemeTask::Apply))
                    && matches!(state.status, Status::Error | Status::PartialFailure)
            })
    }

    fn apply_theme(self) {
        if self.locked() || !self.can_apply_theme() {
            return;
        }
        let light = self.light_theme.get();
        let dark = self.dark_theme.get();
        self.send(Command::FcitxThemes {
            light_rounded: skin::fcitx5::theme_supports_optional_rounding(&light)
                .then(|| self.light_round.get()),
            dark_rounded: skin::fcitx5::theme_supports_optional_rounding(&dark)
                .then(|| self.dark_round.get()),
            light,
            dark,
        });
    }

    fn show_local_themes(self) {
        self.theme_page.set(ThemePage::Local);
        self.theme_filter.set(String::new());
        self.theme_repository.set(None);
    }

    fn show_repository_themes(self, id: u64) {
        self.show_local_themes();
        self.theme_repository.set(Some(id));
    }

    fn export(self, content: String, name: &'static str) {
        spawn(async move {
            let label = self.tr("Export", "导出");
            match file_dialog()
                .file_name(name)
                .title(label)
                .button_label(label)
                .save_file()
                .await
            {
                Ok(Some(path)) => self.send(Command::Export { path, content }),
                Ok(None) => {}
                Err(error) => self.error.set(Some(error)),
            }
        });
    }
}

fn caption(ui: Ui, en: &'static str, zh: &'static str) -> AnyElement {
    text(move || ui.tr(en, zh))
        .text_size(px(14.0))
        .text_color(muted)
        .into_element()
}

fn reveal() -> Motion {
    motion().entering(
        MotionSpec::new(KeyframeTiming::new(140.0)).values(MotionChannel::Opacity, [0.0, 1.0]),
    )
}

fn panel() -> View {
    view()
        .gap_4()
        .p_5()
        .rounded(move || theme().radius)
        .bg(surface)
        .border_1()
        .border_color(line)
}

fn section(ui: Ui, en: &'static str, zh: &'static str) -> View {
    panel().child(
        text(move || ui.tr(en, zh))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(16.0)),
    )
}

fn action(
    ui: Ui,
    id: &str,
    en: &'static str,
    zh: &'static str,
    style: ButtonStyle,
    run: impl Fn() + 'static,
) -> AnyElement {
    action_enabled(ui, id, en, zh, style, || true, run)
}

fn styled_action(
    ui: Ui,
    style: ButtonStyle,
    enabled: impl Fn() -> bool + 'static,
) -> nsh_ui::ButtonElement {
    nsh_ui::button()
        .disabled(move || ui.locked() || !enabled())
        .variant(match style {
            ButtonStyle::Primary => ButtonVariant::Default,
            ButtonStyle::Quiet => ButtonVariant::Ghost,
            ButtonStyle::Destructive => ButtonVariant::Destructive,
            ButtonStyle::Secondary => ButtonVariant::Outline,
        })
}

fn action_enabled(
    ui: Ui,
    id: &str,
    en: &'static str,
    zh: &'static str,
    style: ButtonStyle,
    enabled: impl Fn() -> bool + 'static,
    run: impl Fn() + 'static,
) -> AnyElement {
    styled_action(ui, style, enabled)
        .test_id(id)
        .on_press(move |_: &_| run())
        .child(
            text(move || ui.tr(en, zh))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM),
        )
        .into_element()
}

fn field(
    ui: Ui,
    id: &str,
    en: &'static str,
    zh: &'static str,
    secret: bool,
    get: impl Fn(&Config) -> String + 'static,
    set: impl Fn(&mut Config, String) + 'static,
) -> AnyElement {
    view()
        .gap_2()
        .child(caption(ui, en, zh))
        .child(
            nsh_ui::input()
                .test_id(id)
                .accessibility_label(move || Some(ui.tr(en, zh).into()))
                .value(move || Some(ui.draft.with(&get).into()))
                .masked(secret)
                .auto_correct(Some(false))
                .disabled(move || ui.locked())
                .on_change(move |value: &String| ui.edit(|config| set(config, value.clone()))),
        )
        .into_element()
}

fn toggle(
    ui: Ui,
    id: &str,
    en: &'static str,
    zh: &'static str,
    get: impl Fn(&Config) -> bool + 'static,
    set: impl Fn(&mut Config, bool) + 'static,
) -> AnyElement {
    switch()
        .test_id(id)
        .checked(move || ui.draft.with(&get))
        .disabled(move || ui.locked())
        .accessibility_label(move || Some(ui.tr(en, zh).into()))
        .on_change(move |checked: &bool| ui.edit(|config| set(config, *checked)))
        .child(text(move || ui.tr(en, zh)).text_size(px(14.0)))
        .into_element()
}

enum PickerItems {
    Options(Vec<(String, String)>),
    Searchable(Vec<(String, String)>),
}

fn picker(
    ui: Ui,
    id: &str,
    en: &'static str,
    zh: &'static str,
    items: PickerItems,
    get: impl Fn() -> String + 'static,
    set: impl Fn(String) + 'static,
) -> AnyElement {
    let (items, searchable) = match items {
        PickerItems::Options(items) => (items, false),
        PickerItems::Searchable(items) => (items, true),
    };
    view()
        .gap_2()
        .child(caption(ui, en, zh))
        .child(
            nsh_ui::select()
                .test_id(id)
                .w_full()
                .trigger_class("w-full")
                .trigger_test_id(format!("{id}-trigger"))
                .items(
                    items
                        .into_iter()
                        .map(|(value, title)| SelectItem::new(value, title))
                        .collect::<Vec<_>>(),
                )
                .value(move || SelectValue::from(get()))
                .disabled(move || ui.locked())
                .searchable(searchable)
                .search_placeholder(move || {
                    Some(format!("{} {}", ui.tr("Search", "搜索"), ui.tr(en, zh)).into())
                })
                .empty(
                    text(move || ui.tr("No matching options", "没有匹配的选项"))
                        .px_3()
                        .py_2()
                        .text_color(muted)
                        .text_size(px(13.0)),
                )
                .accessibility_label(move || Some(ui.tr(en, zh).into()))
                .on_change(move |value: &Option<SharedString>| {
                    if let Some(value) = value {
                        set(value.to_string());
                    }
                }),
        )
        .into_element()
}

fn translated_picker(
    ui: Ui,
    id: &'static str,
    en: &'static str,
    zh: &'static str,
    choices: &'static [(&'static str, &'static str)],
    get: fn(&Config) -> String,
    set: fn(&mut Config, String),
) -> AnyElement {
    let language = computed(move || ui.locale());
    dynamic(move || {
        let locale = language.get();
        let items = choices
            .iter()
            .map(|(value, key)| (value.to_string(), t!(key, locale = locale)))
            .collect();
        picker(
            ui,
            id,
            en,
            zh,
            PickerItems::Options(items),
            move || ui.draft.with(get),
            move |value| ui.edit(|config| set(config, value)),
        )
    })
    .into_element()
}

fn config_picker(
    ui: Ui,
    id: &str,
    en: &'static str,
    zh: &'static str,
    choices: &[(&str, &str)],
    get: impl Fn(&Config) -> String + 'static,
    set: impl Fn(&mut Config, String) + 'static,
) -> AnyElement {
    picker(
        ui,
        id,
        en,
        zh,
        PickerItems::Options(
            choices
                .iter()
                .map(|(key, label)| (key.to_string(), label.to_string()))
                .collect(),
        ),
        move || ui.draft.with(&get),
        move |value| ui.edit(|config| set(config, value)),
    )
}

fn new_ui(controller: Controller) -> Ui {
    add_translations(serde_json::from_str(crate::i18n::CATALOG).expect("desktop translations"));
    let ui = Ui {
        settings_tab: signal("general".into()),
        controller: stored(controller),
        state: signal_with(Snapshot::default(), SignalEquals::Never),
        draft: signal_with(Config::default(), SignalEquals::Never),
        dirty: signal(false),
        saving: signal(false),
        saving_exclusion: signal(false),
        page: signal(Page::Overview),
        error: signal(None),
        pending: signal(None),
        exclusion: signal(String::new()),
        editing_exclusion: signal(None),
        last_wanxiang: signal(Schema::WanxiangBase),
        candidate: signal(None),
        selected_skins: signal(HashSet::new()),
        default_skin: signal(String::new()),
        light_theme: signal(String::new()),
        dark_theme: signal(String::new()),
        light_round: signal(true),
        dark_round: signal(true),
        diagnostics_open: signal(false),
        theme_filter: signal(String::new()),
        market_filter: signal(String::new()),
        theme_page: signal(ThemePage::Local),
        theme_repository: signal(None),
        commit_focused: signal(false),
        save_focus: signal(false),
        content_ref: element_ref(),
        commit_ref: element_ref(),
        navigation_refs: [
            element_ref(),
            element_ref(),
            element_ref(),
            element_ref(),
            element_ref(),
        ],
        install_ref: element_ref(),
        status_ref: element_ref(),
        json_open: signal(false),
        activity_logs_open: signal(false),
    };
    let language = computed(move || ui.locale());
    effect(move || set_locale(nsh_core::platform::Locale::parse(language.get())));
    let appearance = computed(move || ui.desktop_theme());
    effect(move || crate::theme::apply(appearance.get()));
    ui
}

#[component]
pub fn App(props: AppProps) -> impl IntoElement {
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || workbench(props.clone()))
}

fn quit_if_installed(update: &crate::app_update::State) -> bool {
    if update.installed {
        // NSH's main_window() is an invisible host. End the event loop so
        // main can join the workers and launch the replacement exactly once.
        nsh_core::element::desktop::quit();
    }
    update.installed
}

fn workbench(props: AppProps) -> AnyElement {
    let paths = (!props.config_path.get().is_empty()).then(|| Paths {
        config: props.config_path.get().to_string().into(),
        rime: props.rime_path.get().to_string().into(),
        cache: props.cache_path.get().to_string().into(),
    });
    let live = paths.is_none();
    let controller = match Controller::start(paths) {
        Ok(controller) => controller,
        Err(error) => return view().p_6().child(text(error.to_string())).into_element(),
    };
    let ui = new_ui(controller);
    ui.commit_ref
        .on_focus_in(move || ui.commit_focused.set(true));
    ui.commit_ref
        .on_focus_out(move || ui.commit_focused.set(false));
    for target in ui
        .navigation_refs
        .into_iter()
        .chain([ui.content_ref, ui.status_ref])
    {
        target.on_focus_in(move || {
            if ui.saving.get() {
                ui.save_focus.set(false);
            }
        });
    }
    set_interval(Duration::from_millis(60), move || {
        if live && !ui.locked() && !ui.dirty.get() && ui.state.with(|s| s.countdown.is_none()) {
            if ui.state.with(|s| matches!(s.components, Check::Idle)) {
                ui.send(Command::CheckUpdates);
            }
            if ui
                .state
                .with(|s| s.app_update.disabled.is_none() && matches!(s.app_check, Check::Idle))
            {
                ui.send(Command::CheckAppUpdate);
            }
        }
        if !ui.controller.with(Controller::poll) {
            return;
        }
        let next = ui.controller.with(|controller| controller.snapshot.clone());
        if quit_if_installed(&next.app_update) {
            return;
        }
        if next.revision != ui.state.with(|state| state.revision) {
            if ui.saving_exclusion.get() && !next.busy {
                if next.status == Status::Success {
                    ui.editing_exclusion.set(None);
                    ui.exclusion.set(String::new());
                }
                ui.saving_exclusion.set(false);
            }
            if ui.saving.get() && !next.busy {
                if next.settings_saved == Some(true)
                    || (next.settings_saved.is_none() && next.status == Status::Success)
                {
                    ui.restore_saved_focus();
                    ui.dirty.set(false);
                }
                ui.saving.set(false);
            }
            if !ui.dirty.get() {
                if let Some(config) = &next.config {
                    ui.draft.set(config.clone());
                }
            }
            let previous = ui.state.get();
            if next.candidate_size != previous.candidate_size
                || next.config.as_ref().map(|c| c.schema)
                    != previous.config.as_ref().map(|c| c.schema)
                || (next.appearance_task == Some(AppearanceTask::Candidate)
                    && next.status == Status::Success)
            {
                ui.candidate
                    .set(next.candidate_size.as_ref().copied().unwrap_or_default());
            }
            if next.skins != previous.skins
                || next.default_skin != previous.default_skin
                || (next.appearance_task == Some(AppearanceTask::Skins)
                    && next.status == Status::Success)
            {
                ui.selected_skins.set(next.skins.clone());
                ui.default_skin
                    .set(next.default_skin.clone().unwrap_or_default());
            }
            ui.sync_theme_selection(&next);
        }
        let auto_due = next.auto_update_due;
        ui.state.set(next);
        if auto_due && ui.pending.get().is_none() && !ui.dirty.get() {
            ui.controller.with(Controller::stop_countdown);
            let config = ui.draft.get();
            if config.user_data_policy == "preserve"
                && config.pre_update_hook.is_empty()
                && config.post_update_hook.is_empty()
            {
                ui.send(Command::Update {
                    action: UpdateAction::All,
                    preserve: true,
                });
                ui.navigate(Page::Activity);
            } else {
                ui.pending.set(Some(Pending::Update(UpdateAction::All)));
            }
        }
    });
    for (shortcut, page) in [
        ("mod+1", Page::Overview),
        ("mod+2", Page::Schemes),
        ("mod+3", Page::Appearance),
        ("mod+4", Page::Settings),
        ("mod+5", Page::Activity),
    ] {
        on_key(shortcut, move |_| {
            if ui.pending.get().is_none() {
                ui.navigate(page);
            }
        });
    }
    on_key("mod+s", move |_| {
        if ui.dirty.get() {
            ui.request(Pending::Save);
        }
    });
    view().test_id("snout-workbench").flex_1().flex_row().bg(canvas).text_color(ink)
        .child(sidebar(ui))
        .child(view().flex_1().min_w(px(0.0)).child(header(ui)).child(confirmation(ui))
            .child(when(move || ui.state.with(|state| state.app_update.available.is_some()), move || {
                alert()
                    .variant(AlertVariant::Info)
                    .icon(Some(IconName::Download))
                    .test_id("app-update-banner")
                    .app_class("mx-6 my-2")
                    .bind_motion(&reveal())
                    .child(
                        alert_title().child(
                            text(move || ui.state.with(|state| {
                                format!(
                                    "{} {}",
                                    ui.tr("New desktop version available:", "程序有新版本："),
                                    state
                                        .app_update
                                        .available
                                        .as_ref()
                                        .map(|update| update.version.as_str())
                                        .unwrap_or_default()
                                )
                            }))
                        ),
                    )
                    .child(
                        alert_action().child(action(
                            ui,
                            "open-app-update",
                            "View update",
                            "查看更新",
                            ButtonStyle::Quiet,
                            move || {
                                ui.settings_tab.set("updates".into());
                                ui.navigate(Page::Settings);
                                ui.content_ref.scroll_to(point(px(0.0), px(0.0)), false);
                            },
                        )),
                    )
            }))
            .child(when(move || ui.state.with(|state| !state.warnings.is_empty()), move || {
                alert()
                    .variant(AlertVariant::Warning)
                    .icon(Some(IconName::TriangleAlert))
                    .test_id("diagnostic-warning-banner")
                    .app_class("mx-6 my-2")
                    .bind_motion(&reveal())
                    .child(
                        alert_title().child(text(move || {
                            ui.tr(
                                "Some installation details could not be read. Settings remain available.",
                                "部分安装信息无法读取，设置仍然可用。",
                            )
                        })),
                    )
                    .child(
                        alert_description().child(
                            text(move || ui.state.with(|state| state.warnings.join("\n")))
                                .test_id("diagnostic-warnings")
                                .text_size(px(12.0)),
                        ),
                    )
            }))
            .child(when(move || ui.error.get().is_some() || ui.state.with(|state| state.error.is_some()), move || {
                alert()
                    .variant(AlertVariant::Destructive)
                    .icon(Some(IconName::OctagonX))
                    .test_id("operation-error-banner")
                    .app_class("mx-6 my-2")
                    .bind_motion(&reveal())
                    .child(
                        alert_description().child(
                            text(move || {
                                ui.error
                                    .get()
                                    .or_else(|| ui.state.with(|state| state.error.clone()))
                                    .unwrap_or_default()
                            })
                            .test_id("operation-error"),
                        ),
                    )
            }))
            .child(when(move || ui.page.get() == Page::Settings, move || settings_tabs(ui)))
            .child(scroll().test_id("content-scroll").element_ref(&ui.content_ref).flex_1().child(view().p_6().gap_6().w_full().max_w(px(1120.0))
                .child(when(move || ui.page.get() != Page::Activity && ui.state.with(|s| !s.operation.finished), move || update_experience::operation_timeline(ui)))
                .child(dynamic(move || match ui.page.get() {
                    Page::Overview => overview(ui), Page::Schemes => personalization::schemes(ui), Page::Appearance => appearance(ui),
                    Page::Settings => settings(ui), Page::Activity => activity(ui),
                }))))
            .child(draft_bar(ui)).child(status_bar(ui)))
        .into_element()
}

fn navigation_icon(page: Page) -> AnyElement {
    let paths = match page {
        Page::Overview => "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
        Page::Schemes => "M4 5h16v14H4z M7 9h10 M7 12h2 M11 12h2 M15 12h2 M8 15h8",
        Page::Appearance => "M12 3a9 9 0 1 0 0 18h1a2 2 0 0 0 0-4h-1a2 2 0 0 1 0-4h5a4 4 0 0 0 4-4c0-3-4-6-9-6z M7 9h.01 M10 6h.01 M15 6h.01",
        Page::Settings => "M4 7h16 M4 17h16 M8 4v6 M16 14v6",
        Page::Activity => "M4 4v16h16 M7 13l4-4 4 5 5-8",
    };
    svg(ImageSrc::svg_markup(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="{paths}"/></svg>"#
    )))
    .size(px(18.0)).accessible(false).flex_shrink_0().into_element()
}

fn sidebar(ui: Ui) -> AnyElement {
    let mut sidebar = view()
        .test_id("workspace-sidebar")
        .w(px(192.0))
        .flex_shrink_0()
        .p_3()
        .gap_1()
        .bg(sidebar_surface)
        .border_r_1()
        .border_color(line)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .px_2()
                .py_3()
                .mb_3()
                .child(
                    image(format!(
                        "data:image/png;base64,{}",
                        BASE64_STANDARD.encode(include_bytes!("../assets/logo.png"))
                    ))
                    .test_id("brand-logo")
                    .size(px(36.0))
                    .flex_shrink_0()
                    .object_fit(ResizeMode::Contain)
                    .label("snout"),
                )
                .child(
                    view()
                        .gap_1()
                        .child(
                            text("snout")
                                .text_size(px(18.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(caption(ui, "Rime workbench", "Rime 工作台")),
                ),
        );
    for (page, id, en, zh) in [
        (Page::Overview, "nav-overview", "Overview", "概览"),
        (Page::Schemes, "nav-schemes", "Schemes", "输入方案"),
        (Page::Appearance, "nav-appearance", "Appearance", "外观"),
        (Page::Settings, "nav-settings", "Settings", "设置"),
        (Page::Activity, "nav-activity", "Activity", "活动"),
    ] {
        sidebar = sidebar.child(
            button()
                .test_id(id)
                .element_ref(&ui.navigation_refs[page as usize])
                .selected(move || ui.page.get() == page)
                .disabled(move || ui.pending.get().is_some())
                .flex_row()
                .items_center()
                .gap_3()
                .px_3()
                .min_h(px(38.0))
                .rounded(radius(6.0))
                .bg(move || {
                    if ui.page.get() == page {
                        selection()
                    } else {
                        sidebar_surface()
                    }
                })
                .text_color(move || {
                    if ui.page.get() == page {
                        accent()
                    } else {
                        muted()
                    }
                })
                .hover(|style| style.bg(selection))
                .focus(|style| {
                    style
                        .outline(px(2.0))
                        .outline_color(accent)
                        .outline_offset(px(2.0))
                })
                .transition_colors()
                .duration(120.0)
                .active(|style| style.opacity(0.7))
                .on_press(move || {
                    ui.navigate(page);
                })
                .child(navigation_icon(page))
                .child(
                    text(move || ui.tr(en, zh))
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(14.0)),
                ),
        );
    }
    sidebar
        .child(view().flex_1())
        .child(
            text(format!("snout  {}", env!("CARGO_PKG_VERSION")))
                .px_3()
                .pt_3()
                .text_color(muted)
                .text_size(px(12.0)),
        )
        .into_element()
}

fn header(ui: Ui) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .px_6()
        .py_3()
        .bg(surface)
        .border_b_1()
        .border_color(line)
        .child(
            text(move || match ui.page.get() {
                Page::Overview => ui.tr("Overview", "概览"),
                Page::Schemes => ui.tr("Schemes", "输入方案"),
                Page::Appearance => ui.tr("Appearance", "外观"),
                Page::Settings => ui.tr("Settings", "设置"),
                Page::Activity => ui.tr("Activity", "活动"),
            })
            .text_size(px(20.0))
            .font_weight(FontWeight::SEMIBOLD),
        )
        .child(when(
            move || ui.page.get() == Page::Overview,
            move || update_experience::check_button(ui),
        ))
        .into_element()
}

fn draft_bar(ui: Ui) -> AnyElement {
    when(
        move || ui.dirty.get() || ui.page.get() == Page::Schemes,
        move || {
            view()
                .test_id("configuration-actions")
                .element_ref(&ui.commit_ref)
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .px_6()
                .py_3()
                .bg(surface)
                .border_t_1()
                .border_color(line)
                .child(
                    text(move || {
                        if ui.page.get() == Page::Schemes {
                            let name = ui.scheme_name(ui.draft.with(|config| config.schema));
                            format!(
                                "{} · {name}",
                                ui.tr("Selected for installation", "安装目标")
                            )
                        } else {
                            ui.tr("Unsaved configuration changes", "有未保存的配置修改")
                                .into()
                        }
                    })
                    .test_id("configuration-summary")
                    .flex_1()
                    .text_size(px(13.0)),
                )
                .child(when(
                    move || ui.dirty.get(),
                    move || {
                        view()
                            .test_id("unsaved-changes")
                            .flex_row()
                            .flex_wrap()
                            .gap_2()
                            .child(action(
                                ui,
                                "discard-draft",
                                "Revert all",
                                "还原全部修改",
                                ButtonStyle::Quiet,
                                move || ui.revert(),
                            ))
                            .child(dynamic(move || {
                                action(
                                    ui,
                                    "save-draft",
                                    if ui.page.get() == Page::Schemes {
                                        "Save only"
                                    } else {
                                        "Save changes"
                                    },
                                    if ui.page.get() == Page::Schemes {
                                        "仅保存"
                                    } else {
                                        "保存修改"
                                    },
                                    if ui.page.get() == Page::Schemes {
                                        ButtonStyle::Secondary
                                    } else {
                                        ButtonStyle::Primary
                                    },
                                    move || ui.request(Pending::Save),
                                )
                            }))
                    },
                ))
                .child(when(
                    move || ui.page.get() == Page::Schemes,
                    move || {
                        styled_action(ui, ButtonStyle::Primary, || true)
                            .test_id("initialize-scheme")
                            .element_ref(&ui.install_ref)
                            .on_press(move |_: &_| ui.request(Pending::Install))
                            .child(
                                text(move || {
                                    if ui.dirty.get() {
                                        ui.tr("Save & install…", "保存并安装…")
                                    } else {
                                        ui.tr("Install selected scheme…", "安装所选方案…")
                                    }
                                })
                                .text_size(px(14.0)),
                            )
                    },
                ))
        },
    )
    .into_element()
}

fn status_bar(ui: Ui) -> AnyElement {
    view()
        .px_6()
        .py_3()
        .gap_2()
        .border_t_1()
        .border_color(line)
        .child(when(
            move || ui.state.with(|s| s.busy),
            move || {
                progress()
                    .value(move || (ui.state.with(|state| state.progress) * 100.0) as f32)
                    .indeterminate(move || ui.state.with(|state| state.progress == 0.0))
                    .track_class("h-1 rounded-full bg-muted")
                    .indicator_class(
                        "h-1 rounded-full bg-primary transition-transform duration-150",
                    )
            },
        ))
        .child(
            view()
                .flex_row()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    text(move || {
                        let state = ui.state.get();
                        let label = match state.status {
                            Status::Loading => ui.tr("Opening your workbench…", "正在打开工作台…"),
                            Status::Ready => ui.tr("Ready", "就绪"),
                            Status::Working => ui.tr("Working", "处理中"),
                            Status::Cancelling => ui.tr("Cancelling safely…", "正在安全取消…"),
                            Status::Success => ui.tr("Completed", "已完成"),
                            Status::PartialFailure => ui.tr(
                                "Completed with errors — see Activity",
                                "部分失败，请查看活动",
                            ),
                            Status::Cancelled => ui.tr("Cancelled", "已取消"),
                            Status::Error => ui.tr("Needs attention", "需要处理"),
                        };
                        if !state.operation.components.is_empty() {
                            let lang = Lang::from_str(&ui.draft.get().language);
                            state
                                .operation
                                .components
                                .iter()
                                .find(|entry| {
                                    entry.state == snout::application::progress::StepState::Active
                                })
                                .map(|entry| {
                                    format!(
                                        "{label} · {} · {}",
                                        snout::application::progress::component_label(
                                            entry.component,
                                            lang
                                        ),
                                        entry.label(lang)
                                    )
                                })
                                .unwrap_or_else(|| label.to_string())
                        } else if state.detail.is_empty() {
                            label.to_string()
                        } else {
                            format!(
                                "{label} · {}% · {}",
                                (state.progress * 100.0) as u32,
                                state.detail
                            )
                        }
                    })
                    .test_id("operation-status")
                    .element_ref(&ui.status_ref)
                    .focusable(true)
                    .text_size(px(12.0))
                    .text_color(muted),
                )
                .child(when(
                    move || {
                        ui.state.with(|state| {
                            (state.busy && state.config.is_some()) || state.countdown.is_some()
                        })
                    },
                    move || {
                        button()
                            .test_id("cancel-operation")
                            .disabled_style(|style| style.opacity(0.4))
                            .disabled(move || {
                                ui.state.with(|state| state.status == Status::Cancelling)
                            })
                            .px_3()
                            .py_1()
                            .rounded(radius(4.0))
                            .focus(|style| {
                                style
                                    .outline(px(2.0))
                                    .outline_color(accent)
                                    .outline_offset(px(2.0))
                            })
                            .on_press(move || {
                                ui.controller.with(Controller::cancel);
                                ui.state.set(
                                    ui.controller.with(|controller| controller.snapshot.clone()),
                                );
                            })
                            .child(text(move || ui.tr("Cancel", "取消")).text_size(px(12.0)))
                    },
                )),
        )
        .into_element()
}

fn confirmation(ui: Ui) -> AnyElement {
    when(
        move || ui.pending.get().is_some(),
        move || {
            let pending = ui.pending.get();
            nsh_base::dialog()
                .close_on_escape(true)
                .on_cancel(move || ui.cancel_confirmation())
                .flex_1()
                .child(
                    view()
                        .flex_1()
                        .p_6()
                        .items_center()
                        .justify_center()
                        .bg(crate::theme::overlay)
                        .text_color(ink)
                        .child(
                            scroll()
                                .w_full()
                                .max_w(px(640.0))
                                .max_h(move || window().height - px(48.0))
                                .child(
                                    view()
                                        .test_id("confirmation")
                                        .p_5()
                                        .gap_3()
                                        .rounded(radius(8.0))
                                        .bg(surface)
                                        .border_1()
                                        .border_color(line)
                                        .bind_motion(&reveal())
                                        .role(AccessibilityRole::Alert)
                                        .child(text(move || {
                                            if pending == Some(Pending::Install) {
                                                let name = ui.scheme_name(ui.draft.with(|config| config.schema));
                                                match ui.lang() {
                                                    Lang::Zh => format!("安装「{name}」？"),
                                                    Lang::En => format!("Install {name}?"),
                                                }
                                            } else {
                                                ui.tr("Review action", "确认操作").into()
                                            }
                                        }).text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD))
                                        .child(
                                            text(move || {
                                                let config = ui.draft.get();
                                                let mut summary = match pending {
                            Some(Pending::AppUpdate) => ui.tr("Download and verify the desktop update, replace this portable app, then restart. Your Rime data and settings are not changed.", "下载并校验程序更新，替换当前便携版并重启。不会更改 Rime 数据和设置。").into(),
                            Some(Pending::Update(action)) => format!(
                                "{} · {}\n{}",
                                match action {
                                    UpdateAction::All => ui.tr("Install or update all components", "安装或更新全部组件"),
                                    UpdateAction::Scheme => ui.tr("Install or update the scheme", "安装或更新方案"),
                                    UpdateAction::Dict => ui.tr("Install or update the dictionary", "安装或更新词库"),
                                    UpdateAction::Model => ui.tr("Install or update the language model", "安装或更新语言模型"),
                                    UpdateAction::RimeSetup => ui.tr("Set up Rime", "配置 Rime"),
                                },
                                ui.scheme_name(config.schema),
                                ui.state.with(|state| state
                                    .paths
                                    .as_ref()
                                    .map(|paths| paths.rime.display().to_string())
                                    .unwrap_or_default())
                            ),
                            Some(Pending::Save) => ui
                                .tr(
                                    "Save settings and synchronize the model patch on disk.",
                                    "保存设置，并同步磁盘上的模型补丁。",
                                )
                                .into(),
                            Some(Pending::ResetExclusions) => ui
                                .tr(
                                    "Replace exclusion rules with built-in defaults.",
                                    "使用内置默认值替换所有排除规则。",
                                )
                                .into(),
                            Some(Pending::Install) => {
                                let path = ui.state.with(|state| state.paths.as_ref().map(|paths| paths.rime.display().to_string()).unwrap_or_default());
                                let mut summary = format!("{}\n{path}", ui.tr("Install the scheme and its components in", "方案与配套组件将安装到"));
                                if ui.dirty.get() {
                                    summary.push('\n');
                                    summary.push_str(ui.tr("Unsaved settings will be saved first.", "安装前会保存本次设置修改。"));
                                }
                                summary
                            }
                            Some(Pending::Skins) => ui
                                .tr(
                                    "Write selected presets and the default skin, then redeploy.",
                                    "写入所选预设和默认皮肤，然后重新部署。",
                                )
                                .into(),
                            None => String::new(),
                        };
                                                if matches!(pending, Some(Pending::Update(_) | Pending::Install)) {
                                                    summary.push_str(&format!(
                                                        "\n{}: {}",
                                                        ui.tr("User data policy", "用户数据策略"),
                                                        match config.user_data_policy.as_str() {
                                                            "preserve" => ui.tr("Keep user data", "保留用户数据"),
                                                            "discard" => ui.tr("Discard user data", "丢弃用户数据"),
                                                            "prompt" => ui.tr("Ask each time", "每次询问"),
                                                            policy => policy,
                                                        }
                                                    ));
                                                    if !config.pre_update_hook.is_empty()
                                                        || !config.post_update_hook.is_empty()
                                                    {
                                                        summary.push_str(&format!(
                                    "\n{}\n{}\n{}",
                                    ui.tr(
                                        "Warning: configured hooks execute local commands.",
                                        "警告：已配置的钩子将执行本地命令。"
                                    ),
                                    config.pre_update_hook,
                                    config.post_update_hook
                                ));
                                                    }
                                                }
                                                summary
                                            })
                                            .text_size(px(14.0)),
                                        )
                                        .child(
                                            view()
                                                .flex_row()
                                                .flex_wrap()
                                                .gap_3()
                                                .child(
                                                    nsh_ui::button()
                                                        .variant(ButtonVariant::Outline)
                                                        .test_id("confirm-cancel")
                                                        .on_press(move |_: &_| {
                                                            ui.cancel_confirmation()
                                                        })
                                                        .child(text(move || {
                                                            ui.tr("Cancel", "取消")
                                                        })),
                                                )
                                                .child(
                                                    nsh_ui::button()
                                                        .variant(ButtonVariant::Default)
                                                        .test_id("confirm-continue")
                                                        .on_press(move |_: &_| ui.confirm(true))
                                                        .child(text(move || {
                                                            if pending == Some(Pending::Install) {
                                                                ui.tr("Keep data & install", "保留数据并安装")
                                                            } else if matches!(pending, Some(Pending::Update(_))) {
                                                                ui.tr(
                                                                    "Preserve data & run",
                                                                    "保留数据并执行",
                                                                )
                                                            } else {
                                                                if matches!(pending, Some(Pending::AppUpdate)) { ui.tr("Update & restart", "更新并重启") } else { ui.tr("Apply changes", "应用修改") }
                                                            }
                                                        })),
                                                )
                                                .child(when(
                                                    move || {
                                                        matches!(pending, Some(Pending::Update(_) | Pending::Install))
                                                            && ui.draft.with(|config| {
                                                                config.user_data_policy
                                                                    != "preserve"
                                                            })
                                                    },
                                                    move || {
                                                        nsh_ui::button()
                                                            .variant(ButtonVariant::Destructive)
                                                            .test_id("confirm-discard")
                                                            .on_press(move |_: &_| {
                                                                ui.confirm(false)
                                                            })
                                                            .child(text(move || {
                                                                ui.tr(
                                                        "Discard user data and continue",
                                                        "丢弃用户数据并继续",
                                                    )
                                                            }))
                                                    },
                                                )),
                                        ),
                                ),
                        ),
                )
        },
    )
    .into_element()
}

fn overview(ui: Ui) -> AnyElement {
    view()
        .gap_4()
        .child(
            view()
                .test_id("scheme-summary")
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(240.0))
                        .gap_1()
                        .child(caption(ui, "Selected scheme", "所选方案"))
                        .child(
                            text(move || {
                                ui.state.with(|state| {
                                    state
                                        .config
                                        .as_ref()
                                        .map(|config| {
                                            config
                                                .schema
                                                .display_name_lang(Lang::from_str(&config.language))
                                        })
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(24.0))
                            .font_weight(FontWeight::SEMIBOLD),
                        ),
                )
                .child(action(
                    ui,
                    "switch-scheme",
                    "Switch scheme",
                    "切换方案",
                    ButtonStyle::Secondary,
                    move || ui.navigate(Page::Schemes),
                ))
                .child(update_experience::update_all_button(ui)),
        )
        .child(when(
            move || ui.state.with(|state| state.countdown.is_some()),
            move || {
                section(ui, "Automatic update", "自动更新")
                    .child(text(move || {
                        format!(
                            "{} {} s",
                            ui.tr("Starting in", "将在以下时间后开始"),
                            ui.state.with(|state| state.countdown.unwrap_or(0))
                        )
                    }))
                    .child(action(
                        ui,
                        "cancel-countdown",
                        "Not now",
                        "暂不更新",
                        ButtonStyle::Secondary,
                        move || {
                            ui.controller.with(Controller::stop_countdown);
                            ui.state
                                .set(ui.controller.with(|controller| controller.snapshot.clone()));
                        },
                    ))
            },
        ))
        .child(update_experience::component_cards(ui))
        .child(
            panel()
                .flex_row()
                .flex_wrap()
                .items_center()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(240.0))
                        .gap_2()
                        .child(
                            text(move || ui.tr("Engine & Rime setup", "输入引擎与 Rime 设置"))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.0)),
                        )
                        .child(
                            text(move || {
                                let engines = ui.state.with(|state| state.engines.clone());
                                if engines.is_empty() {
                                    ui.tr(
                                        "No engine detected. Setup won't install packages.",
                                        "未检测到输入引擎。配置 Rime 不会安装软件包。",
                                    )
                                    .into()
                                } else {
                                    engines.join(" · ")
                                }
                            })
                            .text_size(px(14.0))
                            .text_color(muted),
                        ),
                )
                .child(action(
                    ui,
                    "setup-rime",
                    "Set up Rime…",
                    "配置 Rime…",
                    ButtonStyle::Secondary,
                    move || ui.request(Pending::Update(UpdateAction::RimeSetup)),
                )),
        )
        .child(
            nsh_ui::button()
                .variant(ButtonVariant::Ghost)
                .size(nsh_ui::Size::Sm)
                .test_id("toggle-diagnostics")
                .self_start()
                .accessibility_label(move || {
                    Some(
                        ui.tr(
                            "Show or hide diagnostics and file locations",
                            "展开或收起诊断与文件位置",
                        )
                        .into(),
                    )
                })
                .on_press(move |_: &_| ui.diagnostics_open.update(|open| *open = !*open))
                .child(
                    icon()
                        .name(move || {
                            if ui.diagnostics_open.get() {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            }
                        })
                        .size(nsh_ui::Size::Sm),
                )
                .child(
                    text(move || ui.tr("Diagnostics & file locations", "诊断与文件位置"))
                        .text_size(px(13.0)),
                ),
        )
        .child(when(
            move || ui.diagnostics_open.get(),
            move || {
                view()
                    .gap_4()
                    .bind_motion(&reveal())
                    .child(action(
                        ui,
                        "refresh-status",
                        "Refresh diagnostics",
                        "刷新诊断",
                        ButtonStyle::Quiet,
                        move || ui.send(Command::Refresh),
                    ))
                    .child(
                        section(ui, "Wanxiang diagnosis", "万象诊断").child(
                            text(move || ui.state.with(|state| state.diagnosis.clone()))
                                .text_size(px(14.0)),
                        ),
                    )
                    .child(
                        section(ui, "Locations", "文件位置").child(
                            text(move || {
                                ui.state.with(|state| {
                                    state
                                        .paths
                                        .as_ref()
                                        .map(|paths| {
                                            format!(
                                                "Rime\n{}\n\n{}\n{}\n\n{}\n{}",
                                                paths.rime.display(),
                                                ui.tr("Configuration", "配置"),
                                                paths.config.display(),
                                                ui.tr("Cache", "缓存"),
                                                paths.cache.display()
                                            )
                                        })
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(12.0))
                            .text_color(muted),
                        ),
                    )
            },
        ))
        .into_element()
}

fn appearance(ui: Ui) -> AnyElement {
    view()
        .gap_6()
        .child(personalization::candidate_window(ui))
        .child(when(
            move || ui.state.with(|state| state.fcitx_supported),
            move || fcitx_appearance(ui),
        ))
        .child(when(
            move || {
                ui.state.with(|state| {
                    matches!(
                        state.appearance,
                        Some(application::AppearanceTarget::ThemePatch(_))
                    )
                })
            },
            move || builtin_appearance(ui),
        ))
        .into_element()
}

fn appearance_guard(ui: Ui) -> AnyElement {
    when(
        move || ui.dirty.get(),
        move || caption(ui, "Save or revert configuration first", "先保存或还原配置"),
    )
    .into_element()
}

fn appearance_failed(ui: Ui, task: AppearanceTask) -> bool {
    ui.state.with(|state| {
        state.appearance_task == Some(task)
            && matches!(
                state.status,
                Status::Error | Status::PartialFailure | Status::Cancelled
            )
    })
}

fn appearance_changed(ui: Ui, task: AppearanceTask) -> bool {
    ui.state.with(|state| match task {
        AppearanceTask::Candidate => state
            .candidate_size
            .as_ref()
            .is_ok_and(|&saved| ui.candidate.get() != saved),
        AppearanceTask::Skins => {
            ui.selected_skins.get() != state.skins
                || ui.default_skin.get() != state.default_skin.clone().unwrap_or_default()
        }
    })
}

fn appearance_feedback(ui: Ui, task: AppearanceTask) -> AnyElement {
    when(
        move || {
            appearance_changed(ui, task)
                || ui.state.with(|state| state.appearance_task == Some(task))
        },
        move || {
            text(move || {
                ui.state.with(|state| {
                    if state.busy && state.appearance_task == Some(task) {
                        ui.tr("Applying…", "正在应用…").into()
                    } else if appearance_changed(ui, task) && !appearance_failed(ui, task) {
                        ui.tr("Not applied", "待应用").into()
                    } else if state.status == Status::Success {
                        ui.tr("Applied", "已应用").into()
                    } else {
                        state.error.clone().unwrap_or_else(|| {
                            ui.tr("Could not apply. Try again.", "应用未完成，可重试。")
                                .into()
                        })
                    }
                })
            })
            .test_id(match task {
                AppearanceTask::Candidate => "candidate-feedback",
                AppearanceTask::Skins => "skin-feedback",
            })
            .text_size(px(13.0))
            .text_color(muted)
        },
    )
    .into_element()
}

fn theme_tag(label: String) -> AnyElement {
    text(label)
        .text_size(px(12.0))
        .text_color(muted)
        .px_2()
        .py_1()
        .rounded(radius(4.0))
        .bg(canvas)
        .into_element()
}

fn theme_filter(ui: Ui, market: bool) -> AnyElement {
    let value = if market {
        ui.market_filter
    } else {
        ui.theme_filter
    };
    input()
        .test_id(if market {
            "market-theme-filter"
        } else {
            "theme-filter"
        })
        .value(move || value.get())
        .placeholder(move || ui.tr("Search themes", "搜索主题"))
        .label(move || SharedString::from(ui.tr("Search themes", "搜索主题")))
        .min_h(px(38.0))
        .px_3()
        .text_size(px(14.0))
        .bg(surface)
        .text_color(ink)
        .rounded(radius(6.0))
        .border_1()
        .border_color(line)
        .focus(|style| style.outline(px(2.0)).outline_color(accent))
        .on_change(move |text: &str| value.set(text.to_owned()))
        .into_element()
}

fn repository_theme_count(state: &Snapshot, id: u64) -> usize {
    let prefix = format!("snout-online-{id}-");
    state
        .fcitx_choices
        .iter()
        .filter(|(key, _)| key.starts_with(&prefix))
        .count()
}

fn market_row(ui: Ui, repository: snout::api::ThemeRepository) -> AnyElement {
    let id = repository.id;
    let source = repository.clone();
    let url = format!("https://github.com/{}", repository.full_name);
    view().test_id(&format!("online-theme-{id}")).gap_2().p_3().border_b_1().border_color(line)
        .child(view().flex_row().flex_wrap().items_center().gap_2()
            .child(text(repository.full_name).text_size(px(14.0)))
            .child(dynamic(move || {
                let count = ui.state.with(|state| repository_theme_count(state, id));
                if count > 0 { theme_tag(format!("{} · {count}", ui.tr("Downloaded", "已下载"))) }
                else { theme_tag(ui.tr("Online", "在线").into()) }
            })))
        .child(text(repository.description.unwrap_or_default()).text_size(px(13.0)).text_color(muted))
        .child(view().flex_row().flex_wrap().gap_2()
            .child(dynamic(move || {
                let snapshot = ui.state.get();
                let active = matches!(snapshot.theme_task, Some(ThemeTask::Download { id: at, .. }) if at == id);
                if active && snapshot.busy {
                    return caption(ui, "Downloading…", "下载中…");
                }
                let source = source.clone();
                let retry = active && matches!(snapshot.status, Status::Error | Status::Cancelled);
                if repository_theme_count(&snapshot, id) > 0 {
                    return view().flex_row().gap_2()
                        .child(action(ui, &format!("use-theme-{id}"), "View themes", "查看主题", ButtonStyle::Secondary, move || ui.show_repository_themes(id)))
                        .child(action(ui, &format!("import-theme-{id}"), if retry { "Retry" } else { "Update" }, if retry { "重试" } else { "更新" }, ButtonStyle::Secondary, move || ui.send(Command::ImportFcitxTheme(source.clone())))).into_element();
                }
                action(ui, &format!("import-theme-{id}"), if retry { "Retry" } else { "Download" }, if retry { "重试" } else { "下载" }, ButtonStyle::Secondary, move || ui.send(Command::ImportFcitxTheme(source.clone())))
            }))
            .child(action(ui, &format!("open-theme-{id}"), "Repository", "仓库", ButtonStyle::Secondary, move || {
                let url = url.clone();
                spawn(async move { if !open_url(url).await { ui.error.set(Some(ui.tr("Could not open the repository.", "无法打开仓库。").into())); } });
            })))
        .into_element()
}

fn theme_feedback(ui: Ui) -> AnyElement {
    dynamic(move || {
        let state = ui.state.get();
        let Some(task) = &state.theme_task else {
            return view().into_element();
        };
        if state.busy {
            let message = match task {
                ThemeTask::Search => ui.tr("Loading theme market…", "正在加载主题市场…"),
                ThemeTask::Download { .. } => ui.tr("Downloading themes…", "正在下载主题…"),
                ThemeTask::Apply => ui.tr("Applying…", "正在应用…"),
            };
            return text(message)
                .test_id("theme-operation-progress")
                .text_size(px(14.0))
                .text_color(muted)
                .into_element();
        }
        if matches!(
            state.status,
            Status::Error | Status::Cancelled | Status::PartialFailure
        ) {
            return text(
                state
                    .error
                    .clone()
                    .or_else(|| {
                        let report: serde_json::Value =
                            serde_json::from_str(state.report.as_deref()?).ok()?;
                        report["results"]
                            .as_array()?
                            .iter()
                            .find(|result| result["success"] == false)?["message"]
                            .as_str()
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| {
                        if state.status == Status::Cancelled {
                            ui.tr("Cancelled. You can retry.", "已取消，可重试。")
                        } else {
                            ui.tr(
                                "Could not complete the operation. Retry.",
                                "操作失败，请重试。",
                            )
                        }
                        .into()
                    }),
            )
            .test_id("theme-operation-error")
            .text_size(px(14.0))
            .text_color(danger)
            .into_element();
        }
        if state.status == Status::Success {
            if let ThemeTask::Download { id, name } = task {
                if let Some(download) = state
                    .theme_download
                    .as_ref()
                    .filter(|download| download.repository_id == *id)
                {
                    let id = *id;
                    return view()
                        .test_id("theme-download-success")
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(
                            text(format!(
                                "{} · {} · {}",
                                name,
                                download.keys.len(),
                                ui.tr("themes downloaded", "个主题已下载")
                            ))
                            .text_size(px(14.0)),
                        )
                        .child(when(
                            move || ui.theme_page.get() == ThemePage::Market,
                            move || {
                                action(
                                    ui,
                                    "show-downloaded-themes",
                                    "View local themes",
                                    "查看本地主题",
                                    ButtonStyle::Secondary,
                                    move || ui.show_repository_themes(id),
                                )
                            },
                        ))
                        .into_element();
                }
            }
            if matches!(task, ThemeTask::Apply) && !ui.theme_changed() {
                return text(ui.tr("Applied", "已应用"))
                    .test_id("theme-apply-success")
                    .text_size(px(14.0))
                    .text_color(muted)
                    .into_element();
            }
        }
        view().into_element()
    })
    .into_element()
}

fn theme_label(label: &str) -> String {
    match label.split_once(" · ") {
        Some((repository, variant)) if !variant.is_empty() => format!("{variant} · {repository}"),
        _ => label.to_owned(),
    }
}

fn local_themes(ui: Ui) -> AnyElement {
    let rows = computed(move || {
        let filter = ui.theme_filter.get().to_lowercase();
        let mut rows = ui.state.with(|state| {
            state
                .fcitx_choices
                .iter()
                .filter(|(key, _)| {
                    ui.theme_repository
                        .get()
                        .is_none_or(|id| key.starts_with(&format!("snout-online-{id}-")))
                })
                .filter(|(key, label)| format!("{key} {label}").to_lowercase().contains(&filter))
                .cloned()
                .collect::<Vec<_>>()
        });
        let recent = ui.state.with(|state| {
            state
                .theme_download
                .as_ref()
                .map(|download| download.keys.clone())
                .unwrap_or_default()
        });
        rows.sort_by_key(|(key, _)| !recent.contains(key));
        rows
    });
    view()
        .gap_3()
        .child(dynamic(move || {
            let mut choices = ui.state.with(|state| {
                state
                    .fcitx_choices
                    .iter()
                    .map(|(key, label)| (key.clone(), theme_label(label)))
                    .collect::<Vec<_>>()
            });
            let recent = ui.state.with(|state| {
                state
                    .theme_download
                    .as_ref()
                    .map(|download| download.keys.clone())
                    .unwrap_or_default()
            });
            choices.sort_by_key(|(key, _)| !recent.contains(key));
            view()
                .flex_row()
                .flex_wrap()
                .gap_4()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(220.0))
                        .child(picker(
                            ui,
                            "fcitx-light-theme",
                            "Light mode",
                            "浅色模式",
                            PickerItems::Searchable(choices.clone()),
                            move || ui.light_theme.get(),
                            move |key| ui.light_theme.set(key),
                        ))
                        .child(rounding(ui, "fcitx-light-rounded", true)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(220.0))
                        .child(picker(
                            ui,
                            "fcitx-dark-theme",
                            "Dark mode",
                            "暗色模式",
                            PickerItems::Searchable(choices),
                            move || ui.dark_theme.get(),
                            move |key| ui.dark_theme.set(key),
                        ))
                        .child(rounding(ui, "fcitx-dark-rounded", false)),
                )
        }))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(action_enabled(
                    ui,
                    "apply-fcitx",
                    "Apply",
                    "应用",
                    ButtonStyle::Secondary,
                    move || ui.can_apply_theme(),
                    move || ui.apply_theme(),
                ))
                .child(when(
                    move || ui.theme_changed(),
                    move || {
                        text(ui.tr("Not applied", "待应用"))
                            .test_id("theme-unapplied")
                            .text_size(px(13.0))
                            .text_color(muted)
                    },
                )),
        )
        .child(when(
            move || ui.theme_repository.get().is_some(),
            move || {
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        text(move || {
                            ui.state.with(|state| {
                                let id = ui.theme_repository.get().unwrap_or_default();
                                let name = state
                                    .fcitx_repositories
                                    .iter()
                                    .find(|repo| repo.id == id)
                                    .map(|repo| repo.full_name.as_str())
                                    .unwrap_or_default();
                                format!(
                                    "{name} · {} {}",
                                    repository_theme_count(state, id),
                                    ui.tr("themes", "个主题")
                                )
                            })
                        })
                        .test_id("local-theme-repository")
                        .text_size(px(13.0))
                        .text_color(muted),
                    )
                    .child(action(
                        ui,
                        "all-local-themes",
                        "All themes",
                        "全部主题",
                        ButtonStyle::Secondary,
                        move || ui.show_local_themes(),
                    ))
            },
        ))
        .child(appearance_guard(ui))
        .child(theme_filter(ui, false))
        .child(
            list(
                move || rows.with(Vec::len),
                move |at| {
                    dynamic(move || {
                        let Some((key, label)) = rows.with(|rows| rows.get(at.index()).cloned())
                        else {
                            return view().into_element();
                        };
                        let builtin = skin::fcitx5::builtin_theme_choices()
                            .iter()
                            .any(|(name, _)| name == &key);
                        let source = if builtin {
                            ui.tr("Built-in", "内置")
                        } else if key.starts_with("snout-online-") {
                            ui.tr("Online", "在线")
                        } else {
                            ui.tr("Installed", "已安装")
                        };
                        let light = key.clone();
                        let dark = key.clone();
                        view()
                            .test_id(&format!("fcitx-theme-{key}"))
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .p_3()
                            .border_b_1()
                            .border_color(line)
                            .child(text(theme_label(&label)).text_size(px(14.0)))
                            .child(theme_tag(source.into()))
                            .child(when(
                                move || ui.light_theme.get() == light,
                                move || theme_tag(ui.tr("Light", "浅色").into()),
                            ))
                            .child(when(
                                move || ui.dark_theme.get() == dark,
                                move || theme_tag(ui.tr("Dark", "暗色").into()),
                            ))
                            .into_element()
                    })
                },
            )
            .keys(move || {
                rows.with(|rows| rows.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>())
            })
            .h(px(240.0))
            .empty(caption(
                ui,
                "No matching local themes.",
                "没有匹配的本地主题。",
            )),
        )
        .into_element()
}

fn theme_market(ui: Ui) -> AnyElement {
    let rows = computed(move || {
        let filter = ui.market_filter.get().to_lowercase();
        let rows = ui.state.with(|state| {
            state
                .fcitx_repositories
                .iter()
                .filter(|repo| {
                    format!(
                        "{} {}",
                        repo.full_name,
                        repo.description.as_deref().unwrap_or_default()
                    )
                    .to_lowercase()
                    .contains(&filter)
                })
                .cloned()
                .collect::<Vec<_>>()
        });
        rows
    });
    view()
        .gap_3()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(180.0))
                        .child(theme_filter(ui, true)),
                )
                .child(action(
                    ui,
                    "fetch-fcitx-themes",
                    "Refresh",
                    "刷新",
                    ButtonStyle::Secondary,
                    move || ui.send(Command::SearchFcitxThemes),
                )),
        )
        .child(
            list(
                move || rows.with(Vec::len),
                move |at| {
                    dynamic(move || {
                        rows.with(|rows| rows.get(at.index()).cloned())
                            .map(|repository| market_row(ui, repository))
                            .unwrap_or_else(|| view().into_element())
                    })
                },
            )
            .keys(move || {
                rows.with(|rows| {
                    rows.iter()
                        .map(|repo| format!("repository-{}", repo.id))
                        .collect::<Vec<_>>()
                })
            })
            .test_id("theme-market-list")
            .h(px(340.0))
            .empty(dynamic(move || {
                let state = ui.state.get();
                if state.busy && matches!(state.theme_task, Some(ThemeTask::Search)) {
                    view().into_element()
                } else if state.fcitx_catalog_loaded {
                    caption(ui, "No matching themes.", "没有匹配的主题。")
                } else {
                    caption(ui, "Refresh to load themes.", "点击刷新加载主题。")
                }
            })),
        )
        .into_element()
}

fn fcitx_appearance(ui: Ui) -> AnyElement {
    let theme_tab = move |page, id: &'static str, en, zh| {
        tab()
            .test_id(id)
            .selected(move || ui.theme_page.get() == page)
            .px_3()
            .py_2()
            .rounded(radius(6.0))
            .focus(|style| style.outline(px(2.0)).outline_color(accent))
            .active(|style| style.opacity(0.75))
            .on_press(move || {
                if page == ThemePage::Local {
                    ui.show_local_themes();
                } else {
                    ui.theme_page.set(page);
                }
                if page == ThemePage::Market
                    && !ui
                        .state
                        .with(|state| state.fcitx_catalog_loaded || state.busy)
                {
                    ui.send(Command::SearchFcitxThemes);
                }
            })
            .child(
                text(move || ui.tr(en, zh))
                    .text_size(px(14.0))
                    .text_color(ink),
            )
    };
    section(ui, "Fcitx5 themes", "Fcitx5 主题")
        .child(
            tabs()
                .flex_row()
                .self_start()
                .gap_1()
                .p_1()
                .rounded(radius(8.0))
                .bg(canvas)
                .indicator_style(|style| style.top_1().bottom_1().rounded(radius(6.0)).bg(surface))
                .child(theme_tab(
                    ThemePage::Local,
                    "local-themes-tab",
                    "Local themes",
                    "本地主题",
                ))
                .child(theme_tab(
                    ThemePage::Market,
                    "theme-market-tab",
                    "Theme market",
                    "主题市场",
                )),
        )
        .child(theme_feedback(ui))
        .child(
            when(
                move || ui.theme_page.get() == ThemePage::Local,
                move || local_themes(ui),
            )
            .otherwise(move || theme_market(ui)),
        )
        .into_element()
}

fn rounding(ui: Ui, id: &'static str, light: bool) -> AnyElement {
    when(
        move || {
            skin::fcitx5::theme_supports_optional_rounding(&if light {
                ui.light_theme.get()
            } else {
                ui.dark_theme.get()
            })
        },
        move || {
            switch()
                .test_id(id)
                .disabled(move || ui.locked())
                .checked(move || {
                    if light {
                        ui.light_round.get()
                    } else {
                        ui.dark_round.get()
                    }
                })
                .on_change(move |checked: &bool| {
                    if light {
                        ui.light_round.set(*checked)
                    } else {
                        ui.dark_round.set(*checked)
                    }
                })
                .child(text(move || {
                    ui.tr(
                        if light {
                            "Light theme rounded corners"
                        } else {
                            "Dark theme rounded corners"
                        },
                        if light {
                            "亮色主题圆角"
                        } else {
                            "暗色主题圆角"
                        },
                    )
                }))
        },
    )
    .into_element()
}

fn builtin_appearance(ui: Ui) -> AnyElement {
    let presets = skin::list_available_skins(ui.lang());
    let mut list = view().gap_2();
    for (key, name) in &presets {
        let checked_key = key.clone();
        let changed_key = key.clone();
        list = list.child(
            switch()
                .test_id(&format!("skin-{key}"))
                .disabled(move || ui.locked())
                .checked(move || ui.selected_skins.with(|keys| keys.contains(&checked_key)))
                .on_change(move |checked: &bool| {
                    ui.selected_skins.update(|keys| {
                        if *checked {
                            keys.insert(changed_key.clone());
                        } else {
                            keys.remove(&changed_key);
                        }
                    })
                })
                .child(text(name.clone()).text_size(px(14.0))),
        );
    }
    section(ui, "Built-in skin patches", "内置皮肤补丁")
        .child(caption(
            ui,
            "Presets for the current Squirrel / Weasel engine.",
            "适用于当前鼠须管 / 小狼毫引擎的皮肤预设。",
        ))
        .child(scroll().h(px(200.0)).child(list))
        .child(picker(
            ui,
            "default-skin",
            "Default skin",
            "默认皮肤",
            PickerItems::Searchable(presets),
            move || ui.default_skin.get(),
            move |value| ui.default_skin.set(value),
        ))
        .child(appearance_guard(ui))
        .child(action_enabled(
            ui,
            "apply-skins",
            "Apply",
            "应用",
            ButtonStyle::Secondary,
            move || {
                !ui.dirty.get()
                    && (ui.state.with(|state| {
                        state.skins != ui.selected_skins.get()
                            || state.default_skin.clone().unwrap_or_default()
                                != ui.default_skin.get()
                    }) || appearance_failed(ui, AppearanceTask::Skins))
            },
            move || ui.request(Pending::Skins),
        ))
        .child(appearance_feedback(ui, AppearanceTask::Skins))
        .into_element()
}

fn settings_tabs(ui: Ui) -> AnyElement {
    let mut strip = nsh_ui::tabs_list()
        .variant(nsh_ui::TabsVariant::Line)
        .accessibility_label(move || Some(ui.tr("Settings", "设置").into()));
    for name in ["general", "network", "automation", "files", "updates"] {
        let key = format!("tabs.{name}");
        strip = strip.child(
            nsh_ui::tabs_trigger()
                .value(name)
                .test_id(&format!("settings-{name}"))
                .child(text(move || ui.message(&key)).text_color(move || {
                    if ui.settings_tab.get() == name {
                        ink()
                    } else {
                        muted()
                    }
                })),
        );
    }
    nsh_ui::tabs()
        .value(move || Some(ui.settings_tab.get()))
        .on_change(move |value: &SharedString| {
            ui.settings_tab.set(value.clone());
            ui.content_ref.scroll_to(point(px(0.0), px(0.0)), false);
        })
        .px_6()
        .bg(surface)
        .border_b_1()
        .border_color(line)
        .child(strip)
        .into_element()
}

fn settings(ui: Ui) -> AnyElement {
    dynamic(move || match ui.settings_tab.get().as_str() {
        "updates" => update_settings(ui),
        "network" => network_settings(ui),
        "automation" => automation_settings(ui),
        "files" => view()
            .gap_4()
            .child(exclusions(ui))
            .child(completion_tools(ui))
            .into_element(),
        _ => general_settings(ui),
    })
    .into_element()
}

fn update_settings(ui: Ui) -> AnyElement {
    section(ui, "Application updates", "程序更新")
        .child(text(format!("snout {}", env!("CARGO_PKG_VERSION"))).text_size(px(14.0)))
        .child(
            text(move || {
                ui.state.with(|state| {
                    if let Some(reason) = &state.app_update.disabled {
                        ui.message(reason.key())
                    } else if state.app_check.running() {
                        ui.tr("Checking for app updates…", "正在检查程序更新…")
                            .into()
                    } else if matches!(state.app_check, Check::Failed) {
                        ui.tr(
                            "Check failed. Check your network and try again.",
                            "检查失败。请检查网络后重试。",
                        )
                        .into()
                    } else if let Some(update) = &state.app_update.available {
                        format!("{} {}", ui.tr("Available:", "可用版本："), update.version)
                    } else if state.app_update.checked {
                        ui.tr("You are up to date.", "当前已是最新版本。").into()
                    } else {
                        ui.tr(
                            "Portable builds check on launch. Installation requires confirmation.",
                            "便携版启动时检查更新，安装前需要确认。",
                        )
                        .into()
                    }
                })
            })
            .test_id("app-update-status")
            .text_size(px(14.0))
            .text_color(muted),
        )
        .child(action_enabled(
            ui,
            "check-app-update",
            "Check for app updates",
            "检查程序更新",
            ButtonStyle::Secondary,
            move || {
                !ui.locked()
                    && !ui.dirty.get()
                    && ui.state.with(|state| {
                        state.app_update.disabled.is_none() && !state.app_check.running()
                    })
            },
            move || ui.send(Command::CheckAppUpdate),
        ))
        .child(when(
            move || ui.state.with(|state| state.app_update.available.is_some()),
            move || {
                alert()
                    .variant(AlertVariant::Info)
                    .icon(Some(IconName::Download))
                    .test_id("app-update-ready")
                    .bind_motion(&reveal())
                    .child(alert_title().child(text(move || {
                        ui.tr("Update ready to install", "更新已可安装")
                    })))
                    .child(
                        alert_description().child(
                            text(move || {
                                ui.state.with(|state| {
                                    state
                                        .app_update
                                        .available
                                        .as_ref()
                                        .and_then(|update| update.notes.clone())
                                        .unwrap_or_default()
                                })
                            })
                            .text_size(px(13.0)),
                        ),
                    )
                    .child(alert_action().child(action_enabled(
                        ui,
                        "install-app-update",
                        "Update & restart",
                        "更新并重启",
                        ButtonStyle::Primary,
                        move || !ui.locked() && !ui.dirty.get(),
                        move || ui.request(Pending::AppUpdate),
                    )))
            },
        ))
        .into_element()
}

fn desktop_theme_picker(ui: Ui) -> AnyElement {
    use DesktopTheme::*;
    let options = computed(move || {
        (
            ui.tr("Follow system", "跟随系统外观"),
            ui.tr("Omarchy · Follow local theme", "Omarchy · 跟随本机主题"),
            ui.state.with(|s| s.omarchy_available),
        )
    });
    dynamic(move || {
        let (system_label, local_label, local) = options.get();
        let choices = [
            (System, "system", system_label),
            (TokyoNight, "tokyo-night", "Omarchy · Tokyo Night"),
            (FlexokiLight, "flexoki-light", "Omarchy · Flexoki Light"),
            (Omarchy, "omarchy", local_label),
        ];
        picker(
            ui,
            "desktop-theme",
            "Desktop appearance",
            "桌面外观",
            PickerItems::Options(
                choices
                    .iter()
                    .filter(|(mode, _, _)| local || *mode != Omarchy)
                    .map(|(_, id, label)| (id.to_string(), label.to_string()))
                    .collect(),
            ),
            move || {
                let mode = ui.desktop_theme();
                choices
                    .iter()
                    .find(|c| c.0 == mode)
                    .map_or("system", |c| c.1)
                    .into()
            },
            move |value| {
                if let Some((mode, _, _)) = choices.iter().find(|c| c.1 == value) {
                    ui.edit(|config| config.desktop_theme = *mode);
                }
            },
        )
    })
    .into_element()
}

fn general_settings(ui: Ui) -> AnyElement {
    section(ui, "General", "常规")
        .child(config_picker(
            ui,
            "language",
            "Language",
            "语言",
            &[("zh", "简体中文"), ("en", "English")],
            |config| config.language.clone(),
            |config, value| config.language = value,
        ))
        .child(desktop_theme_picker(ui))
        .child(translated_picker(
            ui,
            "tui-theme",
            "Terminal appearance",
            "终端外观",
            &[
                ("auto", "theme.system"),
                ("light", "theme.light"),
                ("dark", "theme.dark"),
            ],
            |config| config.tui_theme_mode.clone(),
            |config, value| config.tui_theme_mode = value,
        ))
        .child(translated_picker(
            ui,
            "data-policy",
            "User data policy",
            "用户数据策略",
            &[
                ("prompt", "policy.prompt"),
                ("preserve", "policy.preserve"),
                ("discard", "policy.discard"),
            ],
            |config| config.user_data_policy.clone(),
            |config, value| config.user_data_policy = value,
        ))
        .child(translated_picker(
            ui,
            "rime-auto-setup",
            "Rime integration",
            "Rime 集成",
            &[
                ("ask", "rime.ask"),
                ("on", "rime.auto"),
                ("off", "rime.manual"),
            ],
            |config| {
                match config.rime_auto_setup {
                    None => "ask",
                    Some(true) => "on",
                    Some(false) => "off",
                }
                .into()
            },
            |config, value| {
                config.rime_auto_setup = match value.as_str() {
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => None,
                }
            },
        ))
        .child(when(
            move || {
                ui.state.with(|state| {
                    matches!(
                        state.appearance,
                        Some(application::AppearanceTarget::ThemePatch(_))
                    )
                })
            },
            move || {
                field(
                    ui,
                    "skin-patch-key",
                    "Default skin patch key",
                    "默认皮肤补丁键",
                    false,
                    |config| config.skin_patch_key.clone(),
                    |config, value| config.skin_patch_key = value,
                )
            },
        ))
        .into_element()
}

fn network_settings(ui: Ui) -> AnyElement {
    section(ui, "Downloads & network", "下载与网络")
            .child(toggle(ui, "mirror", "Use CNB mirror", "使用 CNB 镜像", |config| config.use_mirror, |config, value| config.use_mirror = value))
            .child(config_picker(ui, "download-threads", "Download threads", "下载线程数", &[("1", "1"), ("2", "2"), ("3", "3"), ("4", "4"), ("5", "5"), ("6", "6"), ("7", "7"), ("8", "8")], |config| config.download_threads.to_string(), |config, value| { if let Ok(value) = value.parse() { config.download_threads = value; } }))
            .child(toggle(ui, "proxy-enabled", "Use configured proxy", "使用已配置代理", |config| config.proxy_enabled, |config, value| config.proxy_enabled = value))
            .child(config_picker(ui, "proxy-type", "Proxy type", "代理类型", &[("http", "HTTP"), ("socks5", "SOCKS5")], |config| config.proxy_type.clone(), |config, value| config.proxy_type = value))
            .child(field(ui, "proxy-address", "Proxy address (host:port)", "代理地址（主机:端口）", false, |config| config.proxy_address.clone(), |config, value| config.proxy_address = value))
            .child(caption(ui, "Configured proxy disabled does not disable environment proxies.", "关闭已配置代理不会禁用环境变量中的代理。"))
            .child(text(move || ui.state.with(|state| state.proxy.label(|key| ui.message(key)))).text_size(px(12.0)).text_color(muted))
            .child(field(ui, "github-token", "GitHub token (optional)", "GitHub 令牌（可选）", true, |config| config.github_token.clone(), |config, value| config.github_token = value))
            .child(caption(ui, "When blank: GH_TOKEN, GITHUB_TOKEN, then local gh login. Otherwise anonymous access; gh is optional.", "留空时依次使用 GH_TOKEN、GITHUB_TOKEN 和本机 GitHub CLI 登录凭据。均不可用时匿名访问。"))
            .into_element()
}

fn automation_settings(ui: Ui) -> AnyElement {
    section(ui, "Automation", "自动化")
        .child(toggle(
            ui,
            "auto-update",
            "Update automatically on launch",
            "启动时自动更新",
            |config| config.auto_update,
            |config, value| config.auto_update = value,
        ))
        .child(field(
            ui,
            "countdown",
            "Countdown in seconds (1–60)",
            "倒计时秒数（1–60）",
            false,
            |config| config.auto_update_countdown.to_string(),
            |config, value| config.auto_update_countdown = value.parse().unwrap_or(0),
        ))
        .child(toggle(
            ui,
            "engine-sync",
            "Synchronize installed engines",
            "同步已安装的输入引擎",
            |config| config.engine_sync_enabled,
            |config, value| config.engine_sync_enabled = value,
        ))
        .child(toggle(
            ui,
            "sync-link",
            "Use symlinks instead of copies",
            "使用软链接而不是复制",
            |config| config.engine_sync_use_link,
            |config, value| config.engine_sync_use_link = value,
        ))
        .child(field(
            ui,
            "pre-hook",
            "Pre-update hook",
            "更新前钩子",
            false,
            |config| config.pre_update_hook.clone(),
            |config, value| config.pre_update_hook = value,
        ))
        .child(field(
            ui,
            "post-hook",
            "Post-update hook",
            "更新后钩子",
            false,
            |config| config.post_update_hook.clone(),
            |config, value| config.post_update_hook = value,
        ))
        .child(caption(
            ui,
            "Hooks run local commands with your permissions. Review them before every update.",
            "钩子以你的权限执行本地命令。每次更新前请仔细核对。",
        ))
        .into_element()
}

fn exclusions(ui: Ui) -> AnyElement {
    section(ui, "Preserve / exclude files", "保留 / 排除文件")
        .child(caption(
            ui,
            "Exact paths, wildcards and regex rules use the shared core parser.",
            "精确路径、通配符和正则表达式规则使用共享内核解析。",
        ))
        .child(dynamic(move || {
            let mut rows = view().gap_2();
            for (index, pattern) in ui
                .state
                .with(|state| {
                    state
                        .config
                        .as_ref()
                        .map(|config| config.exclude_files.clone())
                        .unwrap_or_default()
                })
                .into_iter()
                .enumerate()
            {
                let selected = pattern.clone();
                rows = rows.child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(text(pattern).text_size(px(14.0)))
                        .child(
                            view()
                                .flex_row()
                                .gap_2()
                                .child(action(
                                    ui,
                                    &format!("edit-exclusion-{index}"),
                                    "Edit",
                                    "编辑",
                                    ButtonStyle::Secondary,
                                    move || {
                                        ui.exclusion.set(selected.clone());
                                        ui.editing_exclusion.set(Some(index));
                                    },
                                ))
                                .child(action(
                                    ui,
                                    &format!("remove-exclusion-{index}"),
                                    "Remove",
                                    "移除",
                                    ButtonStyle::Secondary,
                                    move || ui.send(Command::RemoveExclusion(index)),
                                )),
                        ),
                );
            }
            rows
        }))
        .child(
            input()
                .test_id("exclusion-input")
                .label(move || SharedString::from(ui.tr("Exclusion pattern", "排除规则")))
                .value(move || ui.exclusion.get())
                .on_change(move |value: &str| ui.exclusion.set(value.into()))
                .disabled(move || ui.locked())
                .min_h(px(38.0))
                .px_3()
                .rounded(radius(6.0))
                .border_1()
                .border_color(line)
                .focus(|style| {
                    style
                        .outline(px(2.0))
                        .outline_color(accent)
                        .outline_offset(px(2.0))
                })
                .text_size(px(14.0))
                .bg(surface)
                .text_color(ink),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .child(action(
                    ui,
                    "save-exclusion",
                    "Add / save rule",
                    "添加 / 保存规则",
                    ButtonStyle::Secondary,
                    move || {
                        if ui.dirty.get() {
                            ui.error
                                .set(Some(ui.tr("Save settings first.", "请先保存设置。").into()));
                            return;
                        }
                        let command = match ui.editing_exclusion.get() {
                            Some(index) => Command::EditExclusion(index, ui.exclusion.get()),
                            None => Command::AddExclusion(ui.exclusion.get()),
                        };
                        ui.send(command);
                        ui.saving_exclusion.set(ui.state.with(|state| state.busy));
                    },
                ))
                .child(action(
                    ui,
                    "reset-exclusions",
                    "Reset rules…",
                    "重置规则…",
                    ButtonStyle::Destructive,
                    move || ui.request(Pending::ResetExclusions),
                )),
        )
        .into_element()
}

fn completion_tools(ui: Ui) -> AnyElement {
    section(ui, "Tools", "工具")
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .child(action(
                    ui,
                    "export-zsh",
                    "Export zsh completions…",
                    "导出 zsh 补全…",
                    ButtonStyle::Quiet,
                    move || ui.export(controller::completion(CompletionShell::Zsh), "_snout"),
                ))
                .child(action(
                    ui,
                    "export-fish",
                    "Export fish completions…",
                    "导出 fish 补全…",
                    ButtonStyle::Quiet,
                    move || ui.export(controller::completion(CompletionShell::Fish), "snout.fish"),
                )),
        )
        .into_element()
}

fn activity(ui: Ui) -> AnyElement {
    view()
        .gap_4()
        .child(update_experience::operation_timeline(ui))
        .child(
            section(ui, "Activity", "操作记录")
                .child(when(
                    move || ui.state.with(|state| state.activity.is_empty()),
                    move || {
                        empty()
                            .test_id("activity-empty")
                            .app_class("border py-5")
                            .bind_motion(&reveal())
                            .child(
                                empty_header()
                                    .child(
                                        empty_media()
                                            .variant(EmptyMediaVariant::Icon)
                                            .child(icon().name(IconName::Activity)),
                                    )
                                    .child(empty_title().child(text(move || {
                                        ui.tr("No activity yet", "暂无操作记录")
                                    })))
                                    .child(empty_description().child(text(move || {
                                        ui.tr(
                                            "Updates and installations will appear here.",
                                            "更新和安装记录会显示在这里。",
                                        )
                                    }))),
                            )
                    },
                ))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .child(action(
                            ui,
                            "toggle-operation-log",
                            "Diagnostic log",
                            "诊断日志",
                            ButtonStyle::Secondary,
                            move || ui.activity_logs_open.update(|open| *open = !*open),
                        ))
                        .child(action(
                            ui,
                            "toggle-json",
                            "JSON report",
                            "JSON 报告",
                            ButtonStyle::Secondary,
                            move || ui.json_open.update(|open| *open = !*open),
                        )),
                )
                .child(when(
                    move || ui.activity_logs_open.get(),
                    move || {
                        text(move || {
                            ui.state.with(|state| {
                                if state.activity.is_empty() {
                                    ui.tr("No diagnostic entries yet.", "暂无诊断日志。")
                                        .to_owned()
                                } else {
                                    state.activity.join("\n")
                                }
                            })
                        })
                        .text_size(px(12.0))
                        .text_color(muted)
                    },
                ))
                .child(when(
                    move || ui.json_open.get(),
                    move || {
                        view()
                            .gap_3()
                            .child(
                                input()
                                    .test_id("report-json")
                                    .readonly(true)
                                    .multiline(true)
                                    .h(px(240.0))
                                    .text_size(px(12.0))
                                    .bg(surface)
                                    .text_color(ink)
                                    .value(move || {
                                        ui.state.with(|state| {
                                            state.report.clone().unwrap_or_else(|| {
                                                ui.tr("No report yet.", "尚无报告。").into()
                                            })
                                        })
                                    }),
                            )
                            .child(action_enabled(
                                ui,
                                "export-json",
                                "Export JSON…",
                                "导出 JSON…",
                                ButtonStyle::Quiet,
                                move || ui.state.with(|state| state.report.is_some()),
                                move || {
                                    if let Some(content) =
                                        ui.state.with(|state| state.report.clone())
                                    {
                                        ui.export(content, "snout-report.json");
                                    }
                                },
                            ))
                    },
                )),
        )
        .into_element()
}

#[cfg(test)]
mod app_update_tests {
    use super::*;
    use nsh_core::{element::Root, Size};
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[component]
    fn RestartFixture() -> impl IntoElement {
        on_key("enter", |_| {
            quit_if_installed(&crate::app_update::State {
                installed: true,
                ..Default::default()
            });
        });
        quit_if_installed(&crate::app_update::State::default());
        view().child(text("Ready"))
    }

    #[test]
    fn completed_install_quits_the_app_for_relaunch() {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<RestartFixture>());
        config.environment.os = nsh_core::platform::Os::Linux;
        config.environment.idiom = nsh_core::platform::Idiom::Desktop;
        let mut app = Headless::start(config).unwrap();
        app.wait_for("Ready").unwrap();
        assert!(!app.quit());
        app.press_key("enter").unwrap();
        assert!(app.quit());
    }

    #[component]
    fn UpdateFixture(props: AppProps) -> impl IntoElement {
        let controller = Controller::start(Some(Paths {
            config: props.config_path.get().to_string().into(),
            rime: props.rime_path.get().to_string().into(),
            cache: props.cache_path.get().to_string().into(),
        }))
        .unwrap();
        let ui = new_ui(controller);
        ui.draft.update(|config| config.language = "en".into());
        let mut available = nsh_updater::Available::default();
        available.version = "99.0.0".into();
        available.notes = Some("Update fixture notes".into());
        ui.state.set(Snapshot {
            config: Some(Config::default()),
            busy: false,
            app_update: crate::app_update::State {
                available: Some(available),
                ..Default::default()
            },
            ..Snapshot::default()
        });
        view()
            .flex_1()
            .child(confirmation(ui))
            .child(settings_tabs(ui))
            .child(settings(ui))
    }

    #[test]
    fn installing_an_available_update_requires_confirmation_and_escape_cancels() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_owned();
        let root = Root::new::<UpdateFixture>(move || AppProps {
            config_path: path
                .join("config.json")
                .to_string_lossy()
                .to_string()
                .into(),
            rime_path: path.join("rime").to_string_lossy().to_string().into(),
            cache_path: path.join("cache").to_string_lossy().to_string().into(),
        });
        let mut app = Headless::start(EngineConfig {
            viewport: Size::new(px(1040.0), px(1000.0)),
            ui_sets: vec![nsh_base::registry()],
            ..EngineConfig::new(root)
        })
        .unwrap();
        app.wait_for("settings-updates").unwrap();
        app.press("settings-updates").unwrap();
        app.wait_for("Update fixture notes").unwrap();
        assert!(!app.screen().matches("confirmation").unwrap());
        app.press("install-app-update").unwrap();
        app.wait_for("confirmation").unwrap();
        assert!(app.shows("Download and verify the desktop update, replace this portable app, then restart. Your Rime data and settings are not changed."));
        assert!(!app.screen().matches("confirm-discard").unwrap());
        app.press_key("escape").unwrap();
        app.wait_for_gone("confirmation", Duration::from_secs(5))
            .unwrap();
        assert!(app.screen().enabled("install-app-update").unwrap());
        assert!(!directory.path().join("rime").exists());
    }
}

#[cfg(test)]
mod theme_tests {
    use super::*;
    use nsh_core::{element::Root, Size};
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[component]
    fn ThemeFixture(props: AppProps) -> impl IntoElement {
        let paths = Paths {
            config: props.config_path.get().to_string().into(),
            rime: props.rime_path.get().to_string().into(),
            cache: props.cache_path.get().to_string().into(),
        };
        let mut controller = Controller::start(Some(paths)).expect("isolated controller");
        for _ in 0..250 {
            controller.poll();
            if !controller.snapshot.busy {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let ui = new_ui(controller);
        ui.draft.update(|config| config.language = "en".into());
        ui.state.set(Snapshot {
            config: Some(Config::default()),
            fcitx_supported: true,
            appearance: Some(application::AppearanceTarget::Fcitx5Theme),
            fcitx_choices: vec![
                ("OriDark".into(), "OriDark".into()),
                ("OriLight".into(), "OriLight".into()),
                ("catppuccin-latte-sky".into(), "Catppuccin Latte Sky".into()),
                ("snout-online-42-fixed".into(), "Online fixed theme".into()),
            ],
            fcitx_repositories: vec![
                snout::api::ThemeRepository {
                    id: 42,
                    full_name: "owner/sample-theme".into(),
                    default_branch: "main".into(),
                    description: Some("Sample online theme".into()),
                    topics: vec!["fcitx5-theme".into(), "fcitx5-skin".into()],
                    stargazers_count: 1,
                },
                snout::api::ThemeRepository {
                    id: 43,
                    full_name: "owner/ocean-theme".into(),
                    default_branch: "main".into(),
                    description: Some("Ocean theme".into()),
                    topics: vec!["fcitx5-theme".into()],
                    stargazers_count: 0,
                },
            ],
            fcitx_catalog_loaded: true,
            fcitx_selection: skin::fcitx5::ThemeSelection {
                light: Some("OriLight".into()),
                dark: Some("OriDark".into()),
            },
            status: Status::Ready,
            busy: false,
            ..Snapshot::default()
        });
        if std::path::Path::new(&props.config_path.get().to_string())
            .with_file_name("bulk-themes")
            .exists()
        {
            ui.state.update(|state| {
                state
                    .fcitx_repositories
                    .extend((100..160).map(|id| snout::api::ThemeRepository {
                        id,
                        full_name: format!("owner/pack-{id}"),
                        default_branch: "main".into(),
                        description: None,
                        topics: vec![],
                        stargazers_count: 0,
                    }));
            });
        }
        ui.light_theme.set("OriLight".into());
        ui.dark_theme.set("OriDark".into());
        if std::env::var("SNOUT_THEME_REVIEW_PAGE").as_deref() == Ok("market") {
            ui.theme_page.set(ThemePage::Market);
        }
        if std::env::var("SNOUT_THEME_REVIEW_PAGE").as_deref() == Ok("bundle") {
            ui.state.update(|state| {
                state.theme_task = Some(ThemeTask::Download {
                    id: 43,
                    name: "owner/ocean-theme".into(),
                });
                state.theme_download = Some(controller::ThemeDownload {
                    repository_id: 43,
                    keys: vec!["snout-online-43-day".into(), "snout-online-43-night".into()],
                });
                state.fcitx_choices.extend([
                    (
                        "snout-online-43-day".into(),
                        "owner/ocean-theme · Ocean Day".into(),
                    ),
                    (
                        "snout-online-43-night".into(),
                        "owner/ocean-theme · Ocean Night".into(),
                    ),
                ]);
                state.status = Status::Success;
            });
            ui.show_repository_themes(43);
        }
        let show_controls = std::path::Path::new(&props.config_path.get().to_string())
            .with_file_name("fixture-controls")
            .exists();
        view()
            .p_6()
            .bg(canvas)
            .text_color(ink)
            .child(fcitx_appearance(ui))
            .child(confirmation(ui))
            .child(when(move || show_controls, move || fixture_controls(ui)))
    }

    fn fixture_controls(ui: Ui) -> AnyElement {
        view()
            .flex_row()
            .flex_wrap()
            .gap_2()
            .child(action(
                ui,
                "fixture-download-success",
                "Finish download",
                "完成下载", ButtonStyle::Secondary,
                move || {
                    ui.controller.with(Controller::poll);
                    ui.state.update(|state| {
                        state.theme_task = Some(ThemeTask::Download {
                            id: 43,
                            name: "owner/ocean-theme".into(),
                        });
                        state.theme_download = Some(controller::ThemeDownload {
                            repository_id: 43,
                            keys: vec![
                                "snout-online-43-day".into(),
                                "snout-online-43-night".into(),
                            ],
                        });
                        state.fcitx_choices.extend([
                            ("snout-online-43-day".into(), "Ocean Day".into()),
                            ("snout-online-43-night".into(), "Ocean Night".into()),
                        ]);
                        state.status = Status::Success;
                        state.busy = false;
                        state.error = None;
                    });
                },
            ))
            .child(action(
                ui,
                "fixture-download-error",
                "Fail download",
                "下载失败", ButtonStyle::Secondary,
                move || {
                    ui.state.update(|state| {
                        state.theme_task = Some(ThemeTask::Download {
                            id: 43,
                            name: "owner/ocean-theme".into(),
                        });
                        state.status = Status::Error;
                        state.error = Some("Network unavailable".into());
                    });
                },
            ))
            .child(action(ui, "fixture-apply-error", "Fail apply", "应用失败", ButtonStyle::Secondary, move || {
                ui.state.update(|state| {
                    state.theme_task=Some(ThemeTask::Apply); state.status=Status::Error;
                    state.error=None; state.report=Some(r#"{"results":[{"success":false,"message":"Could not reload Fcitx5"}]}"#.into());
                });
            }))
            .child(action(ui, "fixture-apply-success", "Finish apply", "完成应用", ButtonStyle::Secondary, move || {
                ui.state.update(|state| {
                    state.theme_task=Some(ThemeTask::Apply); state.status=Status::Success;
                    state.error=None; state.report=None;
                    state.fcitx_selection=skin::fcitx5::ThemeSelection {light:Some(ui.light_theme.get()),dark:Some(ui.dark_theme.get())};
                });
            }))
            .child(action(
                ui,
                "fixture-refresh",
                "Refresh snapshot",
                "刷新快照", ButtonStyle::Secondary,
                move || {
                    let mut next = ui.state.get();
                    next.revision += 1;
                    ui.sync_theme_selection(&next);
                    ui.state.set(next);
                },
            ))
            .into_element()
    }

    fn fixture_props(directory: &std::path::Path) -> AppProps {
        AppProps {
            config_path: directory
                .join("config.json")
                .to_string_lossy()
                .to_string()
                .into(),
            rime_path: directory.join("rime").to_string_lossy().to_string().into(),
            cache_path: directory.join("cache").to_string_lossy().to_string().into(),
        }
    }

    fn fixture() -> (tempfile::TempDir, Headless) {
        fixture_with(false)
    }

    fn fixture_with(bulk: bool) -> (tempfile::TempDir, Headless) {
        let directory = tempfile::tempdir().expect("fixture directory");
        std::fs::write(directory.path().join("fixture-controls"), "").unwrap();
        if bulk {
            std::fs::write(directory.path().join("bulk-themes"), "").unwrap();
        }
        let path = directory.path().to_owned();
        let root = Root::new::<ThemeFixture>(move || fixture_props(&path));
        let mut app = Headless::start(EngineConfig {
            viewport: Size::new(px(1040.0), px(1000.0)),
            ui_sets: vec![nsh_base::registry()],
            ..EngineConfig::new(root)
        })
        .expect("headless fixture");
        app.first_render().unwrap();
        app.wait_for("fcitx-light-theme").unwrap();
        (directory, app)
    }

    fn choose(app: &mut Headless, mode: &str, label: &str) {
        app.press(&format!("{mode}-trigger"))
            .expect("open theme picker");
        let search = if mode == "fcitx-light-theme" {
            "label:Search Light mode"
        } else {
            "label:Search Dark mode"
        };
        app.wait_for(search).expect("searchable local themes");
        app.type_text(search, label).expect("search theme");
        app.press_key("down").unwrap();
        app.press_key("enter").unwrap();
    }

    #[test]
    fn local_and_market_are_separate_and_mode_drafts_survive_refresh() {
        let (directory, mut app) = fixture();
        assert!(app.screen().selected("local-themes-tab").unwrap());
        assert!(!app.screen().matches("online-theme-43").unwrap());
        assert!(!app.screen().enabled("apply-fcitx").unwrap());
        choose(&mut app, "fcitx-light-theme", "Catppuccin Latte Sky");
        app.wait_for("fcitx-light-rounded").unwrap();
        assert!(!app.screen().matches("fcitx-dark-rounded").unwrap());
        choose(&mut app, "fcitx-light-theme", "Online fixed theme");
        app.wait_for_gone("fcitx-light-rounded", Duration::from_secs(5))
            .unwrap();
        app.press("fixture-refresh").unwrap();
        app.wait_for("theme-unapplied").unwrap();
        assert!(app.shows("Online fixed theme"));
        app.press("theme-market-tab").unwrap();
        app.wait_for("online-theme-43").unwrap();
        assert!(!app.screen().matches("fcitx-light-theme").unwrap());
        app.type_text("market-theme-filter", "ocean").unwrap();
        app.wait_for_gone("online-theme-42", Duration::from_secs(5))
            .unwrap();
        app.press("local-themes-tab").unwrap();
        app.wait_for("fcitx-light-theme").unwrap();
        assert!(app.screen().enabled("apply-fcitx").unwrap());
        assert!(!directory.path().join("rime").exists());
    }

    #[test]
    fn download_result_exposes_count_and_local_entry_with_apply_choices() {
        let (directory, mut app) = fixture();
        app.press("theme-market-tab").unwrap();
        app.wait_for("import-theme-43").unwrap();
        app.press("fixture-download-error").unwrap();
        app.wait_for("theme-operation-error").unwrap();
        assert!(app.shows("Network unavailable"));
        assert!(app.shows("Retry"));
        app.press("fixture-download-success").unwrap();
        app.wait_for("theme-download-success").unwrap();
        assert!(app.shows("owner/ocean-theme · 2 · themes downloaded"));
        app.wait_for("use-theme-43").unwrap();
        app.press("show-downloaded-themes").unwrap();
        app.wait_for("fcitx-light-theme").unwrap();
        app.wait_for("local-theme-repository").unwrap();
        app.wait_for("fcitx-theme-snout-online-43-day").unwrap();
        app.wait_for("fcitx-theme-snout-online-43-night").unwrap();
        assert!(!app.screen().matches("fcitx-theme-OriDark").unwrap());
        choose(&mut app, "fcitx-light-theme", "Ocean Day");
        choose(&mut app, "fcitx-dark-theme", "Ocean Night");
        app.wait_for("theme-unapplied").unwrap();
        assert!(app.screen().enabled("apply-fcitx").unwrap());
        app.press("all-local-themes").unwrap();
        app.wait_for("fcitx-theme-OriDark").unwrap();
        assert!(!app.screen().matches("confirm-apply").unwrap());
        assert!(!directory.path().join("rime").exists());
    }

    #[test]
    fn market_status_updates_keep_the_scrolled_repository_position() {
        let (_directory, mut app) = fixture_with(true);
        app.press("theme-market-tab").unwrap();
        app.wait_for("theme-market-list").unwrap();
        app.scroll("theme-market-list", px(1100.0)).unwrap();
        app.settle();
        let rows = |app: &Headless| {
            app.screen()
                .texts()
                .into_iter()
                .filter(|text| text.starts_with("owner/pack-"))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let before = rows(&app);
        assert!(!before.is_empty());
        app.press("fixture-download-error").unwrap();
        app.wait_for("theme-operation-error").unwrap();
        let after = rows(&app);
        assert!(!after.is_empty());
        assert_eq!(
            after.last(),
            before.last(),
            "scrolled position must not reset"
        );
        assert!(
            before.ends_with(&after),
            "status updates must keep the scrolled viewport: {before:?} -> {after:?}"
        );
    }

    #[test]
    fn failed_apply_exposes_reason_and_retry_then_success_disables_apply() {
        let (_directory, mut app) = fixture();
        app.press("fixture-apply-error").unwrap();
        app.wait_for("theme-operation-error").unwrap();
        assert!(app.shows("Could not reload Fcitx5"));
        assert!(app.screen().enabled("apply-fcitx").unwrap());
        app.press("fixture-apply-success").unwrap();
        app.wait_for("theme-apply-success").unwrap();
        assert!(!app.screen().enabled("apply-fcitx").unwrap());
        assert!(!app.screen().matches("theme-operation-error").unwrap());
    }

    #[test]
    fn download_and_apply_start_without_a_second_confirmation() {
        let (_directory, mut app) = fixture();
        choose(&mut app, "fcitx-light-theme", "Online fixed theme");
        app.press("apply-fcitx").unwrap();
        app.wait_for("theme-operation-progress").unwrap();
        assert!(app.shows("Applying…"));
        assert!(!app.screen().matches("confirm-cancel").unwrap());
        let (_directory, mut app) = fixture();
        app.press("theme-market-tab").unwrap();
        app.wait_for("import-theme-43").unwrap();
        app.press("import-theme-43").unwrap();
        app.wait_for("theme-operation-progress").unwrap();
        assert!(app.shows("Downloading themes…"));
        assert!(!app.screen().matches("confirm-cancel").unwrap());
    }

    #[cfg(all(target_os = "linux", feature = "native"))]
    #[test]
    #[ignore = "requires a native display; used for screenshot review"]
    fn native_actions_visual() {
        use nsh_platform_linux as platform;
        platform::gtk4::init().expect("GTK display");
        let directory = tempfile::tempdir().expect("visual sandbox");
        let path = directory.path().to_owned();
        let root = platform::Root::new::<App>(move || fixture_props(&path));
        let _ = platform::run_app(
            platform::AppSource::Rust(root),
            platform::AppOptions {
                title: "snout actions review".into(),
                app_id: "io.github.snout.actions-review".into(),
                size: (800, 640),
                appearance: platform::Appearance::Dark,
                ..Default::default()
            },
        );
        assert!(!directory.path().join("rime").exists());
    }

    #[cfg(all(target_os = "linux", feature = "native"))]
    #[test]
    #[ignore = "requires a native display; used for screenshot review"]
    fn native_theme_catalog_visual() {
        use nsh_platform_linux as platform;
        platform::gtk4::init().expect("GTK display");
        let directory = tempfile::tempdir().expect("visual sandbox");
        let path = directory.path().to_owned();
        let root = nsh_testing::windowed_root_with::<ThemeFixture>(move || fixture_props(&path));
        let _ = platform::run_app(
            platform::AppSource::Rust(root),
            platform::AppOptions {
                title: "snout theme review".into(),
                app_id: "io.github.snout.theme-review".into(),
                size: (800, 760),
                ..Default::default()
            },
        );
    }
}
