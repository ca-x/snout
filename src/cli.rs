use crate::i18n::{L10n, Lang};
use crate::report::Report as CliReport;
use crate::types::Schema;
#[cfg(feature = "tui")]
use crate::ui;
use crate::{config, custom, feedback, types, updater};
use clap::{ArgAction, ArgGroup, CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{generate, shells};
use std::process::ExitCode;

#[derive(Subcommand, Debug)]
enum Commands {
    /// 检查方案、词库和模型状态 / Check scheme, dictionary and model freshness
    Status {
        /// 输出 JSON / Emit JSON
        #[arg(long)]
        json: bool,
    },
    /// 检查程序新版；--yes 校验并安装 / Check program updates; --yes verifies and installs
    SelfUpdate {
        /// 仅检查（默认） / Check only (default)
        #[arg(long, conflicts_with = "yes")]
        check: bool,
        /// 确认下载并替换程序 / Confirm downloading and replacing the program
        #[arg(long)]
        yes: bool,
        /// 输出 JSON / Emit JSON
        #[arg(long)]
        json: bool,
    },
    /// 生成 shell 自动补全 / Generate shell completions
    Completions {
        /// 目标 shell / Target shell
        #[arg(value_enum)]
        shell: CompletionShell,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum CompletionShell {
    Zsh,
    Fish,
}

#[derive(Parser, Debug)]
#[command(
    name = "snout",
    version,
    about = env!("CARGO_PKG_DESCRIPTION"),
    args_conflicts_with_subcommands = true,
    group(
        ArgGroup::new("primary_action")
            .args(["init", "update", "scheme", "dict", "model", "list_fcitx5_themes", "fetch_fcitx5_theme"])
            .multiple(false)
    )
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// 输出单个 JSON 文档 / Emit one JSON document
    #[arg(long)]
    json: bool,

    /// 首次初始化模式 / First-time setup mode
    #[arg(long)]
    init: bool,

    /// 更新所有组件 / Update all components
    #[arg(long, short)]
    update: bool,

    /// 设置当前方案 / Set current schema
    #[arg(long)]
    schema: Option<Schema>,

    /// 仅更新方案 / Update scheme only
    #[arg(long)]
    scheme: bool,

    /// 仅更新词库 / Update dictionary only
    #[arg(long)]
    dict: bool,

    /// 仅更新模型 / Update model only
    #[arg(long)]
    model: bool,

    /// 启用模型 patch / Enable model patch
    #[arg(long)]
    patch_model: bool,

    /// 禁用模型 patch / Disable model patch
    #[arg(long, action = ArgAction::SetTrue)]
    no_patch_model: bool,

    /// 使用 CNB 镜像 / Use CNB mirror
    #[arg(long)]
    mirror: bool,

    /// 禁用镜像 / Disable mirror downloads
    #[arg(long, action = ArgAction::SetTrue)]
    no_mirror: bool,

    /// 下载线程数 / Download thread count
    #[arg(long)]
    download_threads: Option<usize>,

    /// 代理地址 / Proxy address (socks5://host:port or http://host:port)
    #[arg(long)]
    proxy: Option<String>,

    /// 显式启用代理 / Enable configured proxy
    #[arg(long, action = ArgAction::SetTrue)]
    proxy_enabled: bool,

    /// 显式禁用代理 / Disable configured proxy
    #[arg(long, action = ArgAction::SetTrue)]
    no_proxy: bool,

    /// 代理类型 / Proxy type (http|socks5)
    #[arg(long, value_parser = ["http", "socks5"])]
    proxy_type: Option<String>,

    /// GitHub Token（可选；否则使用 GH_TOKEN / GITHUB_TOKEN / gh 登录）
    /// Optional token; falls back to GH_TOKEN, GITHUB_TOKEN, then local gh login
    #[arg(long)]
    github_token: Option<String>,

    /// 语言 / Language (zh/en)
    #[arg(long)]
    lang: Option<String>,

    /// TUI 主题模式 / TUI theme mode (auto|light|dark)
    #[arg(long, value_parser = ["auto", "light", "dark"])]
    tui_theme: Option<String>,

    /// 用户数据保留策略 / User data policy (prompt|preserve|discard)
    #[arg(long, value_parser = ["prompt", "preserve", "discard"])]
    user_data_policy: Option<String>,

    /// 启用多引擎同步 / Enable multi-engine sync
    #[arg(long, action = ArgAction::SetTrue)]
    engine_sync: bool,

    /// 禁用多引擎同步 / Disable multi-engine sync
    #[arg(long, action = ArgAction::SetTrue)]
    no_engine_sync: bool,

    /// 同步方式使用软链接 / Use symlink for engine sync
    #[arg(long, action = ArgAction::SetTrue)]
    sync_link: bool,

    /// 同步方式使用复制 / Use copy for engine sync
    #[arg(long, action = ArgAction::SetTrue)]
    sync_copy: bool,

    /// 更新前 hook / Pre-update hook
    #[arg(long)]
    pre_update_hook: Option<String>,

    /// 更新后 hook / Post-update hook
    #[arg(long)]
    post_update_hook: Option<String>,

    /// 启用自动更新 / Enable auto update
    #[arg(long, action = ArgAction::SetTrue)]
    auto_update: bool,

    /// 禁用自动更新 / Disable auto update
    #[arg(long, action = ArgAction::SetTrue)]
    no_auto_update: bool,

    /// 自动更新倒计时 / Auto update countdown
    #[arg(long)]
    auto_update_countdown: Option<i32>,

    /// 追加排除文件模式 / Append exclude pattern
    #[arg(long = "exclude-file")]
    exclude_files: Vec<String>,

    /// 覆盖内置皮肤 key / Override skin patch key
    #[arg(long, hide = cfg!(target_os = "linux"))]
    skin_patch_key: Option<String>,

    /// 列出内置、已安装及 GitHub topic 在线主题 / List built-in, installed and online Fcitx5 themes
    #[arg(long, hide = !cfg!(target_os = "linux"), conflicts_with_all = ["fcitx5_theme_light", "fcitx5_theme_dark", "candidate_page_size", "clear_candidate_page_size"])]
    list_fcitx5_themes: bool,

    /// 获取在线主题仓库（owner/repo），不改变当前主题 / Get an online theme repository without applying it
    #[arg(long, value_name = "OWNER/REPO", hide = !cfg!(target_os = "linux"))]
    fetch_fcitx5_theme: Option<String>,

    /// Linux Fcitx5 亮色主题 / Linux Fcitx5 light theme
    #[arg(
        long,
        conflicts_with = "init",
        hide = !cfg!(target_os = "linux"),
        value_parser = clap::builder::NonEmptyStringValueParser::new()
    )]
    fcitx5_theme_light: Option<String>,

    /// Linux Fcitx5 暗色主题 / Linux Fcitx5 dark theme
    #[arg(
        long,
        conflicts_with = "init",
        hide = !cfg!(target_os = "linux"),
        value_parser = clap::builder::NonEmptyStringValueParser::new()
    )]
    fcitx5_theme_dark: Option<String>,

    /// Linux Fcitx5 亮色主题启用圆角（仅支持切换的主题） / Enable light-theme rounding (themes with a supported toggle only)
    #[arg(long, action = ArgAction::SetTrue, hide = !cfg!(target_os = "linux"))]
    fcitx5_theme_light_round: bool,

    /// Linux Fcitx5 暗色主题启用圆角（仅支持切换的主题） / Enable dark-theme rounding (themes with a supported toggle only)
    #[arg(long, action = ArgAction::SetTrue, hide = !cfg!(target_os = "linux"))]
    fcitx5_theme_dark_round: bool,

    /// 设置候选词数量 / Set candidate page size
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=9))]
    candidate_page_size: Option<u8>,

    /// 清除候选词数量覆写 / Clear candidate page size override
    #[arg(long, action = ArgAction::SetTrue)]
    clear_candidate_page_size: bool,
}

pub async fn run() -> ExitCode {
    let json_requested = std::env::args_os().any(|arg| arg == std::ffi::OsStr::new("--json"));
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let exit_code = error.exit_code();
            if exit_code == 0 {
                error.print().ok();
                return ExitCode::SUCCESS;
            }
            if json_requested {
                print_json_report(&CliReport {
                    schema_version: 1,
                    ok: false,
                    command: "parse",
                    schema: None,
                    results: Vec::new(),
                    error: Some(error.to_string()),
                });
            } else {
                error.print().ok();
            }
            return ExitCode::from(u8::try_from(exit_code).unwrap_or(1));
        }
    };
    let json = cli.json
        || matches!(
            cli.command,
            Some(Commands::SelfUpdate { json: true, .. } | Commands::Status { json: true })
        );
    let command = cli.action_name();

    match execute(cli).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            if json {
                print_json_report(&CliReport {
                    schema_version: 1,
                    ok: false,
                    command,
                    schema: None,
                    results: Vec::new(),
                    error: Some(format!("{error:#}")),
                });
            } else {
                eprintln!("Error: {error:#}");
            }
            ExitCode::from(1)
        }
    }
}

async fn execute(cli: Cli) -> anyhow::Result<bool> {
    if let Some(command) = &cli.command {
        if let Commands::Status { json } = command {
            return execute_status(cli.json || *json).await;
        }
        if let Commands::SelfUpdate { yes, json, .. } = command {
            return execute_self_update(*yes, *json).await;
        }
        if cli.json {
            anyhow::bail!("--json cannot be used with the completions command");
        }
        match command {
            Commands::Completions { shell } => print_completions(*shell),
            Commands::SelfUpdate { .. } => unreachable!("self-update handled above"),
            Commands::Status { .. } => unreachable!("status handled above"),
        }
        return Ok(true);
    }

    if cli.json && cli.init {
        anyhow::bail!("--json cannot be used with the interactive --init wizard");
    }
    if cli.json && !cli.has_direct_action() {
        anyhow::bail!("--json requires a non-interactive update or theme action");
    }
    #[cfg(not(target_os = "linux"))]
    if cli.fcitx5_theme_light.is_some()
        || cli.fcitx5_theme_dark.is_some()
        || cli.list_fcitx5_themes
        || cli.fetch_fcitx5_theme.is_some()
    {
        anyhow::bail!("Fcitx5 theme commands are only supported on Linux");
    }

    feedback::set_json_active(cli.json);

    if cli.list_fcitx5_themes || cli.fetch_fcitx5_theme.is_some() {
        let mut manager = config::Manager::new()?;
        apply_cli_overrides(&mut manager.config, &cli);
        let client = crate::api::Client::new(&manager.config)?;
        let cancel = types::CancelSignal::new();
        let repositories = client.fetch_fcitx5_repositories(&cancel).await?;
        if let Some(name) = &cli.fetch_fcitx5_theme {
            let repository = repositories.iter().find(|repository| repository.full_name.eq_ignore_ascii_case(name)).ok_or_else(|| anyhow::anyhow!("Repository not found in fcitx5-theme / fcitx5-skin topics / 主题 topic 中没有找到该仓库"))?;
            let archive = client
                .download_theme_repository(repository, &cancel)
                .await?;
            let names = crate::skin::online::import_archive(
                archive.path(),
                &crate::skin::fcitx5::fcitx_theme_root_path()?,
                repository,
                &cancel,
            )?;
            let result = updater::BaseUpdater::success_result(
                updater::UpdateComponent::Fcitx5Theme,
                "Fcitx5 themes / 主题",
                "-",
                "-",
                &format!(
                    "Imported / 已获取: {}. Apply separately / 请另行选择并应用。",
                    names.join(", ")
                ),
            );
            return finish_cli_action(
                cli.json,
                cli.action_name(),
                manager.config.schema,
                vec![result],
            );
        }
        let builtin = crate::skin::fcitx5::builtin_theme_choices();
        let themes: Vec<_> = crate::skin::fcitx5::available_theme_choices()?
            .into_iter()
            .map(|(key, name)| {
                let source = if builtin.iter().any(|(builtin, _)| builtin == &key) {
                    "builtin"
                } else if key.starts_with("snout-online-") {
                    "online"
                } else {
                    "installed"
                };
                serde_json::json!({"key":key,"name":name,"source":source})
            })
            .collect();
        if cli.json {
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"schema_version":1,"command":"fcitx5-themes","ok":true,"themes":themes,"repositories":repositories})
                )?
            );
        } else {
            for theme in themes {
                println!(
                    "[{}] {}  {}",
                    theme["source"].as_str().unwrap_or_default(),
                    theme["key"].as_str().unwrap_or_default(),
                    theme["name"].as_str().unwrap_or_default()
                );
            }
            for repository in repositories {
                println!(
                    "[online] {}  {}",
                    repository.full_name,
                    repository.description.as_deref().unwrap_or_default()
                );
            }
        }
        return Ok(true);
    }

    if cli.init {
        #[cfg(feature = "tui")]
        ui::wizard::run_init_wizard(cli.lang.as_deref()).await?;
        #[cfg(not(feature = "tui"))]
        anyhow::bail!("The setup wizard requires the tui feature");
    } else if cli.update
        || cli.scheme
        || cli.dict
        || cli.model
        || cli.fcitx5_theme_light.is_some()
        || cli.fcitx5_theme_dark.is_some()
    {
        let mut manager = config::Manager::new()?;
        apply_cli_overrides(&mut manager.config, &cli);
        let t = L10n::new(Lang::from_str(&manager.config.language));

        let schema = manager.config.schema;
        let rime_dir = manager.rime_dir.clone();
        let command = cli.action_name();
        let mut results = Vec::new();

        if cli.clear_candidate_page_size {
            custom::set_candidate_page_size(&rime_dir, schema, None)?;
        } else if let Some(page_size) = cli.candidate_page_size {
            custom::set_candidate_page_size(&rime_dir, schema, Some(page_size))?;
        }

        if !cli.json && (cli.update || cli.scheme) {
            println!("ℹ️  {}", user_data_policy_notice(&manager.config, &t));
            println!("   {}", user_data_policy_detail(&manager.config, &t));
            println!("   {}", t.t("update.preserve_user_data_scope"));
        }

        #[cfg(target_os = "linux")]
        if cli.fcitx5_theme_light.is_some() || cli.fcitx5_theme_dark.is_some() {
            let selection = crate::skin::fcitx5::current_theme_selection()?;
            let light_theme = cli
                .fcitx5_theme_light
                .clone()
                .or(selection.light.clone())
                .or(cli.fcitx5_theme_dark.clone())
                .unwrap_or_default();
            let dark_theme = cli
                .fcitx5_theme_dark
                .clone()
                .or(selection.dark.clone())
                .or(cli.fcitx5_theme_light.clone())
                .unwrap_or_default();
            if !light_theme.is_empty() && !dark_theme.is_empty() {
                let result = crate::application::apply_fcitx5_themes(
                    &light_theme,
                    &dark_theme,
                    if cli.fcitx5_theme_light_round {
                        Some(true)
                    } else {
                        None
                    },
                    if cli.fcitx5_theme_dark_round {
                        Some(true)
                    } else {
                        None
                    },
                    Lang::from_str(&manager.config.language),
                )
                .await;
                let success = result.success;
                results.push(result);
                if !success {
                    return finish_cli_action(cli.json, command, schema, results);
                }
                if !(cli.update || cli.scheme || cli.dict || cli.model) {
                    return finish_cli_action(cli.json, command, schema, results);
                }
            }
        }

        let action = if cli.update {
            crate::application::UpdateAction::All
        } else if cli.scheme {
            crate::application::UpdateAction::Scheme
        } else if cli.dict {
            crate::application::UpdateAction::Dict
        } else {
            manager.config.model_patch_enabled = cli.patch_model;
            crate::application::UpdateAction::Model
        };
        let unsupported_message = match action {
            crate::application::UpdateAction::Dict if schema.dict_zip().is_none() => {
                Some(t.t("update.no_dict"))
            }
            crate::application::UpdateAction::Model if !schema.supports_model_patch() => {
                Some(t.t("update.model_not_supported"))
            }
            _ => None,
        };
        if !cli.json {
            if let Some(message) = unsupported_message {
                eprintln!("{message}");
            }
        }
        dispatch_cli_update(
            &mut results,
            action,
            &t,
            cli.json,
            tokio::signal::ctrl_c(),
            |cancel| {
                crate::application::run_update(action, &manager, cancel, |event| {
                    print_progress(cli.json, event);
                })
            },
        )
        .await;
        if unsupported_message.is_none() {
            print_progress_end(cli.json);
        }
        return finish_cli_action(cli.json, command, schema, results);
    } else {
        // 默认启动 TUI
        #[cfg(feature = "tui")]
        ui::app::run_tui().await?;
        #[cfg(not(feature = "tui"))]
        anyhow::bail!("Interactive mode requires the tui feature");
    }

    #[cfg(feature = "tui")]
    Ok(true)
}

async fn execute_status(json: bool) -> anyhow::Result<bool> {
    let manager = config::Manager::read_only()?;
    let schema = manager.config.schema;
    let lang = Lang::from_str(&manager.config.language);
    let rime = manager.rime_dir.clone();
    let snapshot =
        crate::application::status::build_config_status_snapshot(Ok(manager), schema, lang, rime)
            .await;
    use crate::application::component_status::ComponentState;
    let ok = [&snapshot.scheme, &snapshot.dict, &snapshot.model]
        .iter()
        .all(|status| status.state != ComponentState::CheckFailed);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "schema_version": 1, "command": "status", "ok": ok, "schema": schema,
                "components": { "scheme": snapshot.scheme, "dict": snapshot.dict, "model": snapshot.model },
                "results": [], "error": if ok { None } else { Some("Component checks failed / 组件检查失败") }
            }))?
        );
    } else {
        for (component, status) in [
            (updater::UpdateComponent::Scheme, &snapshot.scheme),
            (updater::UpdateComponent::Dict, &snapshot.dict),
            (updater::UpdateComponent::Model, &snapshot.model),
        ] {
            println!(
                "{}: {}",
                crate::application::progress::component_label(component, lang),
                status.summary(lang)
            );
        }
    }
    Ok(ok)
}

async fn execute_self_update(install: bool, json: bool) -> anyhow::Result<bool> {
    let updater = crate::self_update::TerminalUpdater::current()?;
    let config = config::read_existing_config()?;
    let cancel = types::CancelSignal::new();
    let operation = async {
        let release = updater.check(&config, &cancel).await?;
        if install {
            if let Some(release) = &release {
                updater.install(release, &config, &cancel, |_| {}).await?;
            }
        }
        anyhow::Ok(release)
    };
    tokio::pin!(operation);
    let release = tokio::select! {
        result = &mut operation => result?,
        signal = tokio::signal::ctrl_c() => {
            signal?;
            cancel.cancel();
            operation.await?
        }
    };
    let version = release
        .as_ref()
        .map(|release| release.version.as_str())
        .unwrap_or(env!("CARGO_PKG_VERSION"));
    let message = match (&release, install) {
        (Some(_), true) => "Program updated. Run snout again to use the new version. / 程序已更新，重新运行 snout 即可使用新版。",
        (Some(_), false) => "New program version available. Run snout self-update --yes to install. / 程序有新版，运行 snout self-update --yes 确认安装。",
        (None, _) => "You are up to date. / 当前已是最新版本。",
    };
    if json {
        print_json_report(&CliReport {
            schema_version: 1,
            ok: true,
            command: "self-update",
            schema: None,
            results: vec![crate::report::ComponentResult {
                component: "application",
                display_name: "snout".into(),
                old_version: env!("CARGO_PKG_VERSION").into(),
                new_version: version.into(),
                success: true,
                message: message.into(),
            }],
            error: None,
        });
    } else {
        println!("snout {version}\n{message}");
        if let Some(release) = release {
            if !release.notes.is_empty() {
                println!("\n{}", release.notes);
            }
        }
    }
    Ok(true)
}

impl Cli {
    fn action_name(&self) -> &'static str {
        match self.command {
            Some(Commands::Status { .. }) => "status",
            Some(Commands::SelfUpdate { .. }) => "self-update",
            Some(Commands::Completions { .. }) => "completions",
            None if self.list_fcitx5_themes => "fcitx5-themes",
            None if self.fetch_fcitx5_theme.is_some() => "fcitx5-theme-fetch",
            None if self.init => "init",
            None if self.update => "update",
            None if self.scheme => "scheme",
            None if self.dict => "dict",
            None if self.model => "model",
            None if self.fcitx5_theme_light.is_some() || self.fcitx5_theme_dark.is_some() => {
                "fcitx5-theme"
            }
            None => "tui",
        }
    }

    fn has_direct_action(&self) -> bool {
        self.list_fcitx5_themes
            || self.fetch_fcitx5_theme.is_some()
            || self.update
            || self.scheme
            || self.dict
            || self.model
            || self.fcitx5_theme_light.is_some()
            || self.fcitx5_theme_dark.is_some()
    }
}

fn print_completions(shell: CompletionShell) {
    let mut stdout = std::io::stdout();
    write_completions(shell, &mut stdout);
}

pub fn completion_script(shell: CompletionShell) -> String {
    let mut output = Vec::new();
    write_completions(shell, &mut output);
    String::from_utf8_lossy(&output).into_owned()
}

fn write_completions(shell: CompletionShell, output: &mut impl std::io::Write) {
    let mut command = Cli::command();
    match shell {
        CompletionShell::Zsh => generate(shells::Zsh, &mut command, "snout", output),
        CompletionShell::Fish => generate(shells::Fish, &mut command, "snout", output),
    }
}

fn print_progress(json: bool, event: updater::UpdateEvent) {
    if !json {
        print!("\r  [{:3.0}%] {}", event.progress * 100.0, event.detail);
        std::io::Write::flush(&mut std::io::stdout()).ok();
    }
}

fn print_progress_end(json: bool) {
    if !json {
        println!();
    }
}

// Keep the operation alive after Ctrl+C so its checkpoints can return committed results.
async fn dispatch_cli_update<I, F, Fut>(
    results: &mut Vec<updater::UpdateResult>,
    action: crate::application::UpdateAction,
    t: &L10n,
    json: bool,
    interrupt: I,
    update: F,
) where
    I: std::future::Future<Output = std::io::Result<()>> + Send + 'static,
    F: FnOnce(types::CancelSignal) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<Vec<updater::UpdateResult>>>,
{
    let cancel = types::CancelSignal::new();
    let listener_cancel = cancel.clone();
    // JoinSet aborts its listener even if the enclosing dispatch future is dropped.
    let mut listeners = tokio::task::JoinSet::new();
    listeners.spawn(async move {
        match interrupt.await {
            Ok(()) => listener_cancel.cancel(),
            Err(error) => eprintln!("Cannot listen for Ctrl+C: {error}"),
        }
    });
    let outcome = update(cancel).await;
    listeners.abort_all();
    while listeners.join_next().await.is_some() {}
    match outcome {
        Ok(update_results) => {
            if !json {
                for result in &update_results {
                    if result.kind == updater::UpdateComponent::ModelPatch && !result.success {
                        eprintln!("{}", result.message);
                    }
                }
            }
            results.extend(update_results);
        }
        Err(error) => append_update_error(results, action, t, &error),
    }
}

fn append_update_error(
    results: &mut Vec<updater::UpdateResult>,
    action: crate::application::UpdateAction,
    t: &L10n,
    error: &anyhow::Error,
) {
    results.extend(updater::completed_results(error));
    let (component, label) = match action {
        crate::application::UpdateAction::All => {
            (updater::UpdateComponent::Update, t.t("menu.update_all"))
        }
        crate::application::UpdateAction::Scheme => {
            (updater::UpdateComponent::Scheme, t.t("update.scheme"))
        }
        crate::application::UpdateAction::Dict => {
            (updater::UpdateComponent::Dict, t.t("update.dict"))
        }
        crate::application::UpdateAction::Model => {
            (updater::UpdateComponent::Model, t.t("update.model"))
        }
        crate::application::UpdateAction::RimeSetup => {
            unreachable!("not a CLI update action")
        }
    };
    results.push(if action == crate::application::UpdateAction::All {
        updater::BaseUpdater::error_result(component, label, &error.to_string())
    } else {
        updater::BaseUpdater::fail_result(component, label, error)
    });
}

fn finish_cli_action(
    json: bool,
    command: &'static str,
    schema: Schema,
    results: Vec<updater::UpdateResult>,
) -> anyhow::Result<bool> {
    let report = CliReport::from_results(command, schema, results);
    if json {
        print_json_report(&report);
    } else {
        for result in report.results.iter().filter(|result| !result.success) {
            eprintln!("{}: {}", result.display_name, result.message);
        }
    }
    Ok(report.ok)
}

fn print_json_report(report: &CliReport) {
    println!(
        "{}",
        serde_json::to_string_pretty(report).expect("serializing a CLI report cannot fail")
    );
}

fn apply_cli_overrides(config: &mut types::Config, cli: &Cli) {
    if let Some(schema) = cli.schema {
        config.schema = schema;
    }
    if cli.mirror {
        config.use_mirror = true;
    }
    if cli.no_mirror {
        config.use_mirror = false;
    }
    if let Some(download_threads) = cli.download_threads {
        config.download_threads = download_threads.clamp(1, 8);
    }
    if let Some(ref token) = cli.github_token {
        config.github_token = token.clone();
    }
    if cli.proxy_enabled {
        config.proxy_enabled = true;
    }
    if cli.no_proxy {
        config.proxy_enabled = false;
    }
    if let Some(ref proxy_type) = cli.proxy_type {
        config.proxy_type = proxy_type.clone();
    }
    if let Some(ref proxy) = cli.proxy {
        config.proxy_enabled = true;
        if proxy.starts_with("http://") {
            config.proxy_type = "http".into();
            config.proxy_address = proxy.trim_start_matches("http://").into();
        } else if proxy.starts_with("socks5://") {
            config.proxy_type = "socks5".into();
            config.proxy_address = proxy.trim_start_matches("socks5://").into();
        } else {
            config.proxy_address = proxy.clone();
        }
    }
    if let Some(ref lang) = cli.lang {
        config.language = lang.clone();
    }
    if let Some(ref tui_theme) = cli.tui_theme {
        config.tui_theme_mode = tui_theme.clone();
    }
    if let Some(ref user_data_policy) = cli.user_data_policy {
        config.user_data_policy = user_data_policy.clone();
    }
    if cli.patch_model {
        config.model_patch_enabled = true;
    }
    if cli.no_patch_model {
        config.model_patch_enabled = false;
    }
    if cli.engine_sync {
        config.engine_sync_enabled = true;
    }
    if cli.no_engine_sync {
        config.engine_sync_enabled = false;
    }
    if cli.sync_link {
        config.engine_sync_use_link = true;
    }
    if cli.sync_copy {
        config.engine_sync_use_link = false;
    }
    if let Some(ref hook) = cli.pre_update_hook {
        config.pre_update_hook = hook.clone();
    }
    if let Some(ref hook) = cli.post_update_hook {
        config.post_update_hook = hook.clone();
    }
    if cli.auto_update {
        config.auto_update = true;
    }
    if cli.no_auto_update {
        config.auto_update = false;
    }
    if let Some(countdown) = cli.auto_update_countdown {
        config.auto_update_countdown = countdown.clamp(1, 60);
    }
    if !cli.exclude_files.is_empty() {
        config.exclude_files.extend(cli.exclude_files.clone());
    }
    if let Some(ref skin_key) = cli.skin_patch_key {
        config.skin_patch_key = skin_key.clone();
    }
}

fn user_data_policy_notice<'a>(config: &types::Config, t: &'a L10n) -> &'a str {
    match config.user_data_policy.trim().to_ascii_lowercase().as_str() {
        "discard" => t.t("update.discard_user_data_notice"),
        _ => t.t("update.preserve_user_data_notice"),
    }
}

fn user_data_policy_detail<'a>(config: &types::Config, t: &'a L10n) -> &'a str {
    match config.user_data_policy.trim().to_ascii_lowercase().as_str() {
        "discard" => t.t("update.discard_user_data_detail"),
        _ => t.t("update.preserve_user_data_detail"),
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;
    use crate::report::ComponentResult as CliResult;

    #[tokio::test]
    async fn cancelled_dispatch_waits_for_update_and_keeps_completed_components() {
        let (completed_tx, completed_rx) = tokio::sync::oneshot::channel();
        let mut results = Vec::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            dispatch_cli_update(
                &mut results,
                crate::application::UpdateAction::All,
                &L10n::new(Lang::En),
                true,
                async move {
                    completed_rx
                        .await
                        .expect("component completed before interruption");
                    Ok(())
                },
                |cancel| async move {
                    // Use the shared collector's completed-stage cancellation error.
                    let (error, events) = updater::cancel_after_completed_scheme().await;
                    assert_eq!(events.len(), 1, "later core stages did not start");
                    assert!(updater::completed_results(&error)[0].success);
                    assert!(cancel.checkpoint().is_ok(), "no premature interruption");
                    completed_tx.send(()).expect("listener still running");
                    while cancel.checkpoint().is_ok() {
                        tokio::task::yield_now().await;
                    }
                    // This return must be awaited, not dropped when the interrupt arrives.
                    Err(error)
                },
            ),
        )
        .await
        .expect("dispatch cooperatively finishes after interruption");
        let report = CliReport::from_results("update", Schema::Ice, results);
        let json = serde_json::to_value(&report).expect("serialize cancellation report");
        assert!(!report.ok);
        assert_eq!(json["schema_version"], 1);
        assert_eq!(json["results"].as_array().expect("results array").len(), 2);
        assert_eq!(json["results"][0]["component"], "scheme");
        assert_eq!(json["results"][0]["success"], true);
        assert_eq!(json["results"][0]["new_version"], "v2");
        assert_eq!(json["results"][1]["component"], "update");
        assert_eq!(json["results"][1]["success"], false);
        assert!(report.results[1].message.contains("update cancelled"));
    }

    #[tokio::test]
    async fn successful_dispatch_drops_pending_interrupt_listener() {
        struct Dropped(std::sync::Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let marker = Dropped(dropped.clone());
        let (listening_tx, listening_rx) = tokio::sync::oneshot::channel();
        let mut results = Vec::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            dispatch_cli_update(
                &mut results,
                crate::application::UpdateAction::All,
                &L10n::new(Lang::En),
                true,
                async move {
                    let _marker = marker;
                    listening_tx.send(()).expect("dispatch running");
                    std::future::pending::<std::io::Result<()>>().await
                },
                |cancel| async move {
                    listening_rx.await.expect("listener started");
                    assert!(cancel.checkpoint().is_ok());
                    Ok(vec![updater::BaseUpdater::success_result(
                        updater::UpdateComponent::Scheme,
                        "scheme",
                        "v1",
                        "v2",
                        "installed",
                    )])
                },
            ),
        )
        .await
        .expect("dispatch does not wait for an interrupt after success");
        assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
        let report = CliReport::from_results("update", Schema::Ice, results);
        assert!(report.ok);
        assert_eq!(report.results.len(), 1);
    }

    #[test]
    fn new_schemes_and_topic_commands_parse_without_starting_the_updater() {
        for (name, expected) in [
            ("jidian", Schema::Wubi86Jidian),
            ("wubi86-jidian", Schema::Wubi86Jidian),
            ("abcm", Schema::Abcm),
            ("abc", Schema::Abcm),
        ] {
            let cli =
                Cli::try_parse_from(["snout", "--schema", name, "--scheme", "--json"]).unwrap();
            assert_eq!(cli.schema, Some(expected));
            assert!(!expected.is_wanxiang());
            assert!(!expected.supports_model_patch());
            assert_eq!(
                Schema::from_scheme_archive_name(expected.scheme_zip()),
                Some(expected)
            );
        }
        let list = Cli::try_parse_from(["snout", "--list-fcitx5-themes", "--json"]).unwrap();
        assert!(list.has_direct_action());
        assert_eq!(list.action_name(), "fcitx5-themes");
        let fetch =
            Cli::try_parse_from(["snout", "--fetch-fcitx5-theme", "owner/repo", "--json"]).unwrap();
        assert_eq!(fetch.action_name(), "fcitx5-theme-fetch");
        assert!(Cli::try_parse_from(["snout", "--update", "--list-fcitx5-themes"]).is_err());
    }

    #[test]
    fn json_flag_selects_a_non_interactive_action() {
        let cli = Cli::try_parse_from(["snout", "--update", "--json"]).expect("valid CLI");

        assert!(cli.json);
        assert!(cli.has_direct_action());
        assert_eq!(cli.action_name(), "update");
    }

    #[test]
    fn completion_subcommand_accepts_zsh_and_fish() {
        for shell in ["zsh", "fish"] {
            let cli = Cli::try_parse_from(["snout", "completions", shell]).expect("valid CLI");
            assert_eq!(cli.action_name(), "completions");
        }
    }

    #[test]
    fn completion_subcommand_rejects_update_flags() {
        let error = Cli::try_parse_from(["snout", "--update", "completions", "fish"])
            .expect_err("actions and completion generation must not be combined");

        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn primary_actions_are_mutually_exclusive() {
        let actions = ["--init", "--update", "--scheme", "--dict", "--model"];
        for (index, first) in actions.iter().enumerate() {
            for second in &actions[index + 1..] {
                let error = Cli::try_parse_from(["snout", *first, *second])
                    .expect_err("primary actions must not be combined");
                assert_eq!(error.exit_code(), 2, "{first} {second}");
            }
        }
    }

    #[test]
    fn theme_names_cannot_be_empty() {
        for flag in ["--fcitx5-theme-light", "--fcitx5-theme-dark"] {
            let error = Cli::try_parse_from(["snout", flag, ""])
                .expect_err("empty theme names must be rejected");
            assert_eq!(error.exit_code(), 2, "{flag}");
        }
    }

    #[test]
    fn theme_actions_cannot_be_combined_with_init() {
        let error = Cli::try_parse_from([
            "snout",
            "--init",
            "--fcitx5-theme-light",
            "catppuccin-latte-sky",
        ])
        .expect_err("interactive init must not ignore a theme action");

        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn generated_completions_include_json_and_update_flags() {
        for shell in [CompletionShell::Zsh, CompletionShell::Fish] {
            let mut output = Vec::new();
            write_completions(shell, &mut output);
            let output = String::from_utf8(output).expect("completion output is UTF-8");

            let (json_flag, update_flag) = match shell {
                CompletionShell::Zsh => ("--json", "--update"),
                CompletionShell::Fish => ("-l json", "-l update"),
            };
            assert!(output.contains(json_flag));
            assert!(output.contains(update_flag));
            assert!(output.contains("completions"));
        }
    }

    #[test]
    fn json_report_exposes_status_command_schema_and_results() {
        let report = CliReport {
            schema_version: 1,
            ok: true,
            command: "scheme",
            schema: Some(Schema::Ice),
            results: vec![CliResult::from(updater::BaseUpdater::success_result(
                updater::UpdateComponent::Scheme,
                "scheme",
                "old",
                "new",
                "updated",
            ))],
            error: None,
        };
        let value = serde_json::to_value(report).expect("serializable report");

        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["ok"], true);
        assert_eq!(value["command"], "scheme");
        assert_eq!(value["schema"], "Ice");
        assert_eq!(value["results"][0]["component"], "scheme");
        assert_eq!(value["results"][0]["display_name"], "scheme");
        assert_eq!(value["results"][0]["success"], true);
        assert_eq!(value["results"][0]["new_version"], "new");
    }

    #[test]
    fn json_error_uses_the_same_envelope() {
        let report = CliReport {
            schema_version: 1,
            ok: false,
            command: "parse",
            schema: None,
            results: Vec::new(),
            error: Some("invalid argument".into()),
        };
        let value = serde_json::to_value(report).expect("serializable report");

        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["ok"], false);
        assert!(value["schema"].is_null());
        assert_eq!(value["results"], serde_json::json!([]));
        assert_eq!(value["error"], "invalid argument");
    }
}
