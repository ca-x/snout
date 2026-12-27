use super::component_status::ComponentStatus;
use crate::config::Manager;
use crate::i18n::{L10n, Lang};
use crate::types::{CancelSignal, Schema};
use crate::updater;
use crate::updater::{BaseUpdater, UpdateComponent};
use futures_util::{stream, StreamExt};
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct ConfigStatusSnapshot {
    pub scheme: ComponentStatus,
    pub dict: ComponentStatus,
    pub model: ComponentStatus,
    pub scheme_status: String,
    pub dict_status: String,
    pub model_status: String,
    pub model_patch_status: String,
    pub candidate_page_size: String,
    pub installed_scheme_version: String,
    pub installed_dict_version: String,
    pub installed_model_version: String,
}

pub async fn build_config_status_snapshot(
    manager: anyhow::Result<Manager>,
    schema: Schema,
    lang: Lang,
    rime_dir: std::path::PathBuf,
) -> ConfigStatusSnapshot {
    stream_config_status(manager, schema, lang, rime_dir, None, |_| {}).await
}

/// Deliver only snapshots from this refresh, never old remote versions. The
/// final snapshot is returned to keep the CLI's single JSON document intact.
pub async fn stream_config_status(
    manager: anyhow::Result<Manager>,
    schema: Schema,
    lang: Lang,
    rime_dir: std::path::PathBuf,
    cancel: Option<&CancelSignal>,
    mut partial: impl FnMut(&ConfigStatusSnapshot),
) -> ConfigStatusSnapshot {
    use UpdateComponent::{Dict, Model, Scheme};
    let t = L10n::new(lang);
    let manager = match manager {
        Ok(manager) => manager,
        Err(_) => {
            return ConfigStatusSnapshot {
                scheme_status: t.t("update.failed").into(),
                dict_status: t.t("update.failed").into(),
                model_status: t.t("update.failed").into(),
                model_patch_status: t.t("update.failed").into(),
                candidate_page_size: t.t("update.failed").into(),
                installed_scheme_version: t.t("config.unknown").into(),
                installed_dict_version: t.t("config.unknown").into(),
                installed_model_version: t.t("config.unknown").into(),
                scheme: ComponentStatus::checked(None, None, false, false),
                dict: if schema.dict_zip().is_some() {
                    ComponentStatus::checked(None, None, false, false)
                } else {
                    ComponentStatus::unsupported()
                },
                model: if schema.supports_model_patch() {
                    ComponentStatus::checked(None, None, false, false)
                } else {
                    ComponentStatus::unsupported()
                },
            };
        }
    };

    let scheme_local = updater::BaseUpdater::load_record(&manager.scheme_record_path());
    let dict_local = updater::BaseUpdater::load_record(&manager.dict_record_path());
    let model_local = updater::BaseUpdater::load_record(&manager.model_record_path());
    let model_patch_applied = updater::model_patch::is_model_patched(&rime_dir, &schema, lang);

    let mut snapshot = ConfigStatusSnapshot {
        model_patch_status: model_patch_status_text(
            &t,
            manager.config.model_patch_enabled,
            model_patch_applied,
        ),
        candidate_page_size: candidate_page_size_text(&rime_dir, schema, &t),
        installed_scheme_version: installed_version_text(&t, scheme_local.as_ref()),
        installed_dict_version: installed_dict_version_text(schema, &t, dict_local.as_ref()),
        installed_model_version: installed_version_text(&t, model_local.as_ref()),
        ..Default::default()
    };
    let mut probes = vec![Scheme];
    if schema.dict_zip().is_some() {
        probes.push(Dict);
    } else {
        snapshot.dict = ComponentStatus::unsupported();
    }
    if schema.supports_model_patch() {
        probes.push(Model);
    } else {
        snapshot.model = ComponentStatus::unsupported();
    }
    // One credential lookup and connection pool for the entire refresh. Ice
    // distributes the scheme and dictionary in the very same release list.
    let client = crate::api::Client::for_status(&manager.config).ok();
    let ice = tokio::sync::OnceCell::new();
    let checks = stream::iter(probes)
        .map(|kind| {
            let base = client.clone().map(|client| BaseUpdater {
                client,
                cache_dir: manager.cache_dir.clone(),
                rime_dir: rime_dir.clone(),
                lang,
            });
            let ice = &ice;
            async move {
                use updater::wanxiang::WanxiangUpdater;
                let remote = match (kind, base) {
                    (_, None) => None,
                    (Scheme | Dict, Some(base)) if schema == Schema::Ice => {
                        let releases = ice
                            .get_or_init(|| async {
                                base.client
                                    .fetch_github_releases(
                                        schema.owner(),
                                        schema.repo(),
                                        "",
                                        cancel,
                                    )
                                    .await
                                    .unwrap_or_default()
                            })
                            .await;
                        let asset = if kind == Scheme {
                            schema.scheme_zip()
                        } else {
                            schema.dict_zip().unwrap()
                        };
                        BaseUpdater::find_update_info(releases, asset, None)
                    }
                    (Scheme, Some(base)) => match schema {
                        Schema::Frost => {
                            updater::frost::FrostUpdater { base }
                                .check_scheme_update(cancel)
                                .await
                        }
                        Schema::Mint => {
                            updater::mint::MintUpdater { base }
                                .check_scheme_update(cancel)
                                .await
                        }
                        Schema::Wubi86Jidian | Schema::Abcm => {
                            updater::repository::RepositoryUpdater { base }
                                .check_scheme_update(&schema, cancel)
                                .await
                        }
                        _ => {
                            WanxiangUpdater { base }
                                .check_scheme_update(&schema, cancel)
                                .await
                        }
                    }
                    .ok(),
                    (Dict, Some(base)) => WanxiangUpdater { base }
                        .check_dict_update(&schema, cancel)
                        .await
                        .ok(),
                    (Model, Some(base)) => WanxiangUpdater { base }
                        .check_model_update(cancel)
                        .await
                        .ok(),
                    _ => unreachable!("only versioned components are probed"),
                };
                (kind, remote)
            }
        })
        .buffer_unordered(3);
    tokio::pin!(checks);
    while let Some((kind, remote)) = checks.next().await {
        let remote = remote.as_ref();
        match kind {
            Scheme => {
                let installed = crate::config::schema_record_matches_files(schema, &rime_dir);
                let local = scheme_local.as_ref();
                snapshot.scheme = ComponentStatus::checked(
                    local,
                    remote,
                    installed,
                    installed && remote.is_some_and(|info| !BaseUpdater::needs_update(local, info)),
                );
            }
            Dict => {
                let local = dict_local.as_ref();
                let current = remote.is_some_and(|info| {
                    if schema.is_wanxiang() {
                        updater::wanxiang::dict_is_current(&rime_dir, &schema, local, info)
                    } else {
                        updater::ice::dict_is_current(&rime_dir, local, info)
                    }
                });
                snapshot.dict = ComponentStatus::checked(
                    local,
                    remote,
                    local.is_some() && rime_dir.join("dicts").is_dir(),
                    current,
                );
            }
            Model => {
                let target = rime_dir.join(crate::types::MODEL_FILE);
                let local = model_local.as_ref();
                snapshot.model = ComponentStatus::checked(
                    local,
                    remote,
                    target.is_file(),
                    remote.is_some_and(|info| {
                        updater::wanxiang::model_is_current(&target, local, info)
                    }),
                );
            }
            _ => unreachable!(),
        }
        snapshot.scheme_status = snapshot.scheme.summary(lang);
        snapshot.dict_status = snapshot.dict.summary(lang);
        snapshot.model_status = snapshot.model.summary(lang);
        if snapshot.pending() {
            partial(&snapshot);
        }
    }
    snapshot
}

impl ConfigStatusSnapshot {
    pub fn pending(&self) -> bool {
        [&self.scheme, &self.dict, &self.model]
            .iter()
            .any(|status| status.state == super::component_status::ComponentState::Unchecked)
    }
}

fn candidate_page_size_text(rime_dir: &std::path::Path, schema: Schema, t: &L10n) -> String {
    match crate::custom::candidate_page_size(rime_dir, schema) {
        Ok(Some(size)) => size.to_string(),
        Ok(None) => t.t("config.default_value").into(),
        Err(_) => t.t("config.unknown").into(),
    }
}

fn installed_version_text(t: &L10n, local: Option<&crate::types::UpdateRecord>) -> String {
    local
        .map(|record| record.tag.clone())
        .unwrap_or_else(|| t.t("config.not_installed").into())
}

fn installed_dict_version_text(
    schema: Schema,
    t: &L10n,
    local: Option<&crate::types::UpdateRecord>,
) -> String {
    if schema.dict_zip().is_none() {
        t.t("config.na").into()
    } else {
        installed_version_text(t, local)
    }
}

pub(crate) fn config_enabled_label(enabled: bool, t: &L10n) -> String {
    if enabled {
        t.t("config.enabled").into()
    } else {
        t.t("config.disabled").into()
    }
}

fn model_patch_status_text(t: &L10n, auto_enabled: bool, applied: bool) -> String {
    format!(
        "{}: {} / {}: {}",
        t.t("config.model_patch_auto_status_label"),
        config_enabled_label(auto_enabled, t),
        t.t("config.model_patch_current_status_label"),
        if applied {
            t.t("patch.model.status_enabled")
        } else {
            t.t("patch.model.status_disabled")
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn probes_overlap_share_ice_releases_and_skip_unsupported_components() {
        use super::super::component_status::ComponentState;
        use tokio::{
            net::TcpListener,
            time::{timeout, Duration},
        };

        for (schema, requests, steps) in [
            (Schema::WanxiangBase, 3, 3),
            (Schema::Ice, 2, 3),
            (Schema::Wubi86Jidian, 1, 1),
        ] {
            let root = tempfile::tempdir().unwrap();
            let rime = root.path().join("rime");
            let mut manager = Manager::with_paths(
                root.path().join("config.json"),
                rime.clone(),
                root.path().join("cache"),
            )
            .unwrap();
            let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
            manager.config.schema = schema;
            manager.config.proxy_enabled = true;
            manager.config.proxy_type = "http".into();
            manager.config.proxy_address = proxy.local_addr().unwrap().to_string();
            manager.config.github_token = "test".into();
            let mut remaining = Vec::new();
            let check = stream_config_status(Ok(manager), schema, Lang::En, rime, None, |s| {
                assert!(s.pending());
                remaining.push(
                    [&s.scheme, &s.dict, &s.model]
                        .iter()
                        .filter(|c| c.state == ComponentState::Unchecked)
                        .count(),
                );
            });
            // No request can finish until every expected connection arrives.
            // Any duplicate/retry will also hang behind this proxy and time out.
            let barrier = async {
                let mut open = Vec::new();
                for _ in 0..requests {
                    open.push(proxy.accept().await.unwrap());
                }
            };
            let (s, ()) = timeout(Duration::from_secs(5), async {
                tokio::join!(check, barrier)
            })
            .await
            .expect("checks must run concurrently, once per resource");
            assert_eq!(remaining, (1..steps).rev().collect::<Vec<_>>());
            assert!(!s.pending());
            assert_eq!(s.scheme.state, ComponentState::CheckFailed);
            let expected = if steps == 1 {
                ComponentState::Unsupported
            } else {
                ComponentState::CheckFailed
            };
            assert_eq!(s.dict.state, expected);
            assert_eq!(s.model.state, expected);
        }
    }

    #[test]
    fn model_patch_status_names_preference_and_applied_state() {
        let t = L10n::new(Lang::Zh);

        assert_eq!(
            model_patch_status_text(&t, false, true),
            "自动: 关闭 / 当前: 已启用"
        );
        assert_eq!(
            model_patch_status_text(&t, true, false),
            "自动: 开启 / 当前: 未启用"
        );

        let t = L10n::new(Lang::En);
        assert_eq!(
            model_patch_status_text(&t, false, true),
            "Auto: Disabled / Current: Enabled"
        );
    }
}
