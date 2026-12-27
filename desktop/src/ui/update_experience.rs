use super::*;
use snout::application::component_status::{ComponentState, ComponentStatus};
use snout::application::progress::{component_label, Stage, StepState};

fn lang(ui: Ui) -> Lang {
    Lang::from_str(&ui.draft.get().language)
}

fn status(ui: Ui, index: usize) -> ComponentStatus {
    ui.state.with(|state| {
        if let Some(remote) = &state.remote_status {
            let row = [&remote.scheme, &remote.dict, &remote.model][index];
            if row.state != ComponentState::Unchecked {
                return row.clone();
            }
        }
        let schema = state
            .config
            .as_ref()
            .map(|config| config.schema)
            .unwrap_or(Schema::WanxiangBase);
        if (index == 1 && schema.dict_zip().is_none())
            || (index == 2 && !schema.supports_model_patch())
        {
            return ComponentStatus::unsupported();
        }
        ComponentStatus {
            installed_version: state.versions.get(index).cloned().flatten(),
            ..ComponentStatus::default()
        }
    })
}

fn status_color(state: ComponentState) -> AdaptiveColor {
    match state {
        ComponentState::Latest => crate::theme::success(),
        ComponentState::UpdateAvailable | ComponentState::NotInstalled => accent(),
        ComponentState::CheckFailed => crate::theme::warning(),
        _ => muted(),
    }
}

fn loading_dot() -> AnyElement {
    let pulse = motion().entering(
        MotionSpec::new(KeyframeTiming::new(900.0).infinite())
            .values(MotionChannel::Opacity, [1.0, 0.35, 1.0]),
    );
    view()
        .test_id("active-step-loading")
        .size(px(8.0))
        .rounded_full()
        .bg(accent)
        .bind_motion(&pulse)
        .accessible(false)
        .flex_shrink_0()
        .into_element()
}

fn all_current(ui: Ui) -> bool {
    (0..3).all(|index| {
        matches!(
            status(ui, index).state,
            ComponentState::Latest | ComponentState::Unsupported
        )
    })
}

pub(super) fn update_all_button(ui: Ui) -> AnyElement {
    styled_action(ui, ButtonStyle::Primary, move || {
        !ui.dirty.get() && !all_current(ui)
    })
    .test_id("update-all")
    .on_press(move |_: &_| ui.request(Pending::Update(UpdateAction::All)))
    .child(
        text(move || {
            if (0..3).all(|i| {
                let row = status(ui, i);
                row.state != ComponentState::Unchecked && row.installed_version.is_none()
            }) {
                ui.tr("Install all…", "安装全部…")
            } else {
                ui.tr("Update all…", "更新全部…")
            }
        })
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM),
    )
    .into_element()
}

fn checking(ui: Ui) -> bool {
    ui.state.with(|s| s.components.running())
}

fn failures(ui: Ui) -> usize {
    (0..3)
        .filter(|&i| status(ui, i).state == ComponentState::CheckFailed)
        .count()
}

pub(super) fn check_button(ui: Ui) -> AnyElement {
    styled_action(ui, ButtonStyle::Secondary, move || {
        checking(ui) || !ui.dirty.get()
    })
    .test_id("check-updates")
    .on_press(move |_: &_| {
        if checking(ui) {
            ui.controller.with(|controller| {
                controller.stop_check();
                ui.state.set(controller.snapshot.clone());
            });
        } else {
            ui.send(Command::CheckUpdates);
        }
    })
    .child(
        text(move || {
            if checking(ui) {
                ui.tr("Stop check", "停止检查")
            } else if failures(ui) > 0 {
                ui.tr("Retry check", "重新检查")
            } else {
                ui.tr("Check for updates", "检查更新")
            }
        })
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM),
    )
    .into_element()
}

fn summary(ui: Ui) -> String {
    let rows = [0, 1, 2].map(|i| status(ui, i));
    let count = |state| rows.iter().filter(|s| s.state == state).count();
    let total = rows.len() - count(ComponentState::Unsupported);
    let done = total - count(ComponentState::Unchecked);
    let failed = count(ComponentState::CheckFailed);
    if checking(ui) {
        format!("{} {done}/{total}", ui.tr("Checking", "已检查"))
    } else if ui.state.with(|s| matches!(s.components, Check::Stopped)) {
        format!(
            "{} {done}/{total}",
            ui.tr("Stopped · Checked", "已停止 · 已检查")
        )
    } else if failed > 0 {
        match lang(ui) {
            Lang::Zh => format!("{failed} 项检查失败，请检查网络后重试"),
            _ => format!("Checks failed: {failed}. Retry or review settings."),
        }
    } else if done < total {
        ui.tr(
            "Check for updates to compare versions",
            "检查更新以对比版本",
        )
        .into()
    } else if count(ComponentState::NotInstalled) == total {
        ui.tr("Ready to install", "可安装所选方案").into()
    } else if all_current(ui) {
        ui.tr("Everything is up to date", "所有组件均已是最新")
            .into()
    } else {
        format!(
            "{} {} · {} {}",
            ui.tr("Need attention:", "待处理："),
            rows.iter().filter(|s| s.actionable()).count(),
            ui.tr("Up to date:", "已是最新："),
            count(ComponentState::Latest)
        )
    }
}

pub(super) fn component_cards(ui: Ui) -> AnyElement {
    panel()
        .test_id("component-cards")
        .gap_2()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .min_h(px(32.0))
                .child(
                    text(move || ui.tr("Components", "组件状态"))
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(when(
                    move || checking(ui),
                    move || {
                        nsh_ui::spinner()
                            .size(nsh_ui::Size::Sm)
                            .accessibility_label(move || {
                                Some(
                                    ui.tr("Checking component versions", "正在检查组件版本")
                                        .into(),
                                )
                            })
                    },
                ))
                .child(
                    text(move || summary(ui))
                        .test_id("component-status-summary")
                        .flex_1()
                        .min_w(px(150.0))
                        .text_color(move || {
                            if failures(ui) > 0 {
                                crate::theme::warning()
                            } else {
                                muted()
                            }
                        })
                        .text_size(px(14.0)),
                )
                .child(when(
                    move || failures(ui) > 0,
                    move || {
                        action(
                            ui,
                            "check-network",
                            "Network settings",
                            "网络设置",
                            ButtonStyle::Secondary,
                            move || {
                                ui.settings_tab.set("network".into());
                                ui.navigate(Page::Settings);
                            },
                        )
                    },
                )),
        )
        .child(component_row(
            ui,
            0,
            "scheme",
            "Scheme",
            "方案",
            UpdateAction::Scheme,
        ))
        .child(component_row(
            ui,
            1,
            "dict",
            "Dictionary",
            "词库",
            UpdateAction::Dict,
        ))
        .child(component_row(
            ui,
            2,
            "model",
            "Language model",
            "语言模型",
            UpdateAction::Model,
        ))
        .into_element()
}

fn versions(ui: Ui, current: ComponentStatus) -> String {
    if current.state == ComponentState::Unsupported {
        return ui
            .tr("Included or not applicable", "已随方案提供，或不适用")
            .into();
    }
    let local = match current.installed_version.as_deref() {
        None => ui.tr("Not installed", "未安装").into(),
        Some("") => ui.tr("Version unavailable", "无法读取版本").into(),
        Some(version) => format!("{} {version}", ui.tr("Installed", "已安装")),
    };
    match current.latest_version.filter(|v| !v.is_empty()) {
        Some(latest) if current.state == ComponentState::NotInstalled => {
            format!("{} {latest}", ui.tr("Latest", "最新"))
        }
        Some(latest) if current.state != ComponentState::Latest => {
            format!("{local}  ·  {} {latest}", ui.tr("Latest", "最新"))
        }
        _ => local,
    }
}

fn component_row(
    ui: Ui,
    index: usize,
    id: &'static str,
    en: &'static str,
    zh: &'static str,
    action: UpdateAction,
) -> AnyElement {
    use nsh_icon_lucide::{icon as glyph, Lucide};
    let symbol = [Lucide::Keyboard, Lucide::BookOpen, Lucide::Languages][index];
    let pending = move || checking(ui) && status(ui, index).state == ComponentState::Unchecked;
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .pt_3()
        .pb_1()
        .border_t_1()
        .border_color(line)
        .child(view().text_color(muted).child(glyph(symbol)))
        .child(
            view()
                .flex_1()
                .gap_1()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            text(move || ui.tr(en, zh))
                                .text_size(px(15.0))
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(
                            text(move || {
                                if pending() {
                                    ui.tr("Checking…", "检查中…")
                                } else if status(ui, index).state == ComponentState::CheckFailed {
                                    ui.tr("Check failed", "检查失败")
                                } else {
                                    status(ui, index).label(lang(ui))
                                }
                            })
                            .test_id(&format!("status-{id}"))
                            .text_size(px(13.0))
                            .text_color(move || status_color(status(ui, index).state)),
                        ),
                )
                .child(
                    text(move || versions(ui, status(ui, index)))
                        .text_size(px(13.0))
                        .text_color(muted),
                ),
        )
        .child(when(
            move || {
                !pending()
                    && !matches!(
                        status(ui, index).state,
                        ComponentState::Unsupported | ComponentState::CheckFailed
                    )
            },
            move || {
                styled_action(ui, ButtonStyle::Quiet, move || {
                    !ui.dirty.get() && status(ui, index).state != ComponentState::Latest
                })
                .test_id(&format!("update-{id}"))
                .on_press(move |_: &_| ui.request(Pending::Update(action)))
                .child(
                    text(move || match status(ui, index).state {
                        ComponentState::NotInstalled => ui.tr("Install…", "安装…"),
                        _ => ui.tr("Update…", "更新…"),
                    })
                    .text_size(px(14.0))
                    .text_color(accent),
                )
            },
        ))
        .into_element()
}

fn step_color(state: StepState) -> AdaptiveColor {
    match state {
        StepState::Active => accent(),
        StepState::Complete => crate::theme::success(),
        StepState::Failed => danger(),
        StepState::Cancelled => crate::theme::warning(),
        _ => muted(),
    }
}

fn step_icon(state: StepState) -> IconName {
    match state {
        StepState::Active => IconName::LoaderCircle,
        StepState::Complete => IconName::Check,
        StepState::Failed => IconName::X,
        StepState::Cancelled | StepState::Skipped | StepState::Pending => IconName::Minus,
    }
}

pub(super) fn operation_timeline(ui: Ui) -> AnyElement {
    when(move || ui.state.with(|state| !state.operation.components.is_empty()), move || {
        section(ui, "Installation progress", "安装与更新进度").test_id("operation-timeline")
            .child(caption(ui, "Completed steps stay visible. Unneeded steps are skipped.", "已完成的步骤会保留，无需执行的步骤会跳过。"))
            .child(progress().accessibility_label(move || Some(ui.tr("Overall progress", "总体进度").into()))
                .value(move || (ui.state.with(|state| state.progress) * 100.0) as f32)
                .indeterminate(move || ui.state.with(|state| state.busy && state.progress == 0.0))
                .track_class("h-1.5 rounded-full bg-muted")
                .indicator_class(move || Some(SharedString::from(if ui.state.with(|state| state.busy && state.progress == 0.0) { "h-1.5 w-1/3 rounded-full bg-primary" } else { "h-1.5 rounded-full bg-primary transition-transform duration-150" }))))
            .child(each(move || ui.state.with(|state| state.operation.components.clone()), |entry| entry.component, move |entry, index| {
                view().test_id(&format!("timeline-{:?}", entry.get().component)).flex_row().gap_3().py_2()
                    .child(view().size(px(28.0)).rounded_full().border_1().border_color(move || step_color(entry.get().state)).items_center().justify_center()
                        .child(text(move || format!("{}", index.get() + 1)).text_size(px(12.0)).text_color(move || step_color(entry.get().state))))
                    .child(view().flex_1().gap_2()
                        .child(view().flex_row().flex_wrap().items_center().gap_3()
                            .child(text(move || component_label(entry.get().component, lang(ui))).text_size(px(14.0)).font_weight(FontWeight::MEDIUM))
                            .child(when(move || entry.get().state == StepState::Active, loading_dot))
                            .child(text(move || entry.get().label(lang(ui))).text_size(px(13.0)).text_color(move || step_color(entry.get().state))))
                        .child(view().flex_row().flex_wrap().gap_3().children(Stage::ALL.into_iter().map(move |stage| {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(
                                    icon()
                                        .name(move || step_icon(entry.get().step_state(stage)))
                                        .size(nsh_longbridge::Size::Xs)
                                        .spin(move || entry.get().step_state(stage) == StepState::Active)
                                        .text_color(move || step_color(entry.get().step_state(stage))),
                                )
                                .child(
                                    text(move || stage.label(lang(ui)))
                                        .text_size(px(12.0))
                                        .text_color(move || step_color(entry.get().step_state(stage))),
                                )
                                .into_element()
                        }).collect::<Vec<_>>())))
            }))
    }).into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::{element::Root, Size};
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;
    use snout::application::{progress::OperationProgress, status::ConfigStatusSnapshot};
    use snout::updater::{UpdateComponent, UpdateEvent, UpdatePhase};

    #[component]
    fn ExperienceFixture(props: AppProps) -> impl IntoElement {
        crate::theme::install();
        let controller = Controller::start(Some(Paths {
            config: props.config_path.get().to_string().into(),
            rime: props.rime_path.get().to_string().into(),
            cache: props.cache_path.get().to_string().into(),
        }))
        .unwrap();
        let ui = new_ui(controller);
        ui.draft.update(|config| config.language = "en".into());
        let mut operation =
            OperationProgress::new([UpdateComponent::Scheme, UpdateComponent::Dict]);
        operation.observe(&UpdateEvent {
            component: UpdateComponent::Dict,
            phase: UpdatePhase::Downloading,
            progress: 0.4,
            detail: "diagnostic-only-detail".into(),
        });
        ui.state.set(Snapshot {
            config: Some(Config::default()),
            busy: false,
            progress: 0.4,
            remote_status: Some(ConfigStatusSnapshot {
                scheme: ComponentStatus {
                    state: ComponentState::Latest,
                    installed_version: Some("v1".into()),
                    latest_version: Some("v1".into()),
                },
                dict: ComponentStatus {
                    state: ComponentState::UpdateAvailable,
                    installed_version: Some("v1".into()),
                    latest_version: Some("v2".into()),
                },
                model: ComponentStatus::unsupported(),
                ..Default::default()
            }),
            operation,
            activity: vec!["diagnostic-only-detail".into()],
            ..Snapshot::default()
        });
        view()
            .flex_1()
            .p_6()
            .gap_4()
            .child(component_cards(ui))
            .child(activity(ui))
            .child(action(
                ui,
                "fixture-zh",
                "Chinese",
                "中文",
                ButtonStyle::Quiet,
                move || ui.draft.update(|config| config.language = "zh".into()),
            ))
            .child(action(
                ui,
                "fixture-failed",
                "Fail",
                "失败",
                ButtonStyle::Quiet,
                move || {
                    ui.state.update(|state| {
                        state.remote_status.as_mut().unwrap().scheme.state =
                            ComponentState::CheckFailed;
                        state
                            .operation
                            .finish([(UpdateComponent::Scheme, false)], true, false);
                    })
                },
            ))
            .child(action(
                ui,
                "fixture-checking",
                "Check",
                "检查",
                ButtonStyle::Quiet,
                move || {
                    ui.state.update(|state| {
                        state.components = Check::Running(Default::default());
                        state.remote_status.as_mut().unwrap().scheme = ComponentStatus::default();
                    })
                },
            ))
    }

    fn props(path: &std::path::Path) -> AppProps {
        AppProps {
            config_path: path
                .join("config.json")
                .to_string_lossy()
                .to_string()
                .into(),
            rime_path: path.join("rime").to_string_lossy().to_string().into(),
            cache_path: path.join("cache").to_string_lossy().to_string().into(),
        }
    }

    #[test]
    fn freshness_actions_timeline_and_diagnostics_are_explicit_in_both_languages() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_owned();
        let root = Root::new::<ExperienceFixture>(move || props(&path));
        let mut app = Headless::start(EngineConfig {
            viewport: Size::new(px(1040.0), px(1400.0)),
            ui_sets: vec![nsh_base::registry()],
            ..EngineConfig::new(root)
        })
        .unwrap();
        app.wait_for("Need attention: 1 · Up to date: 1").unwrap();
        assert!(!app.screen().enabled("update-scheme").unwrap());
        assert!(app.screen().enabled("update-dict").unwrap());
        assert!(!app.screen().matches("update-model").unwrap());
        assert!(app.shows("Installation progress"));
        assert!(!app.shows("diagnostic-only-detail"));
        app.press("toggle-operation-log").unwrap();
        app.wait_for("diagnostic-only-detail").unwrap();
        app.set_environment("dark and reduced motion", |environment| {
            environment.color_scheme = nsh_engine::ColorScheme::Dark;
            environment.reduce_motion = true;
        })
        .unwrap();
        app.press("fixture-failed").unwrap();
        app.wait_for("Check failed").unwrap();
        assert!(app.screen().enabled("check-network").unwrap());
        assert!(!app.screen().matches("update-scheme").unwrap());
        app.wait_for("Cancelled").unwrap();
        app.press("fixture-zh").unwrap();
        app.wait_for("1 项检查失败，请检查网络后重试").unwrap();
        app.wait_for("已取消").unwrap();
        app.press("fixture-checking").unwrap();
        app.wait_for("已检查 1/2").unwrap();
        assert!(app.screen().enabled("update-dict").unwrap());
        assert!(!app.screen().matches("check-network").unwrap());
        assert!(!directory.path().join("rime").exists());
    }

    #[cfg(all(target_os = "linux", feature = "native"))]
    #[test]
    #[ignore = "requires a native display; isolated update experience visual review"]
    fn native_update_experience_visual() {
        use nsh_platform_linux as platform;
        platform::gtk4::init().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_owned();
        let root = nsh_testing::windowed_root_with::<ExperienceFixture>(move || props(&path));
        let _ = platform::run_app(
            platform::AppSource::Rust(root),
            platform::AppOptions {
                title: "snout update experience review".into(),
                app_id: "io.github.snout.update-review".into(),
                size: (1040, 1000),
                ..Default::default()
            },
        );
        assert!(!directory.path().join("rime").exists());
    }
}
