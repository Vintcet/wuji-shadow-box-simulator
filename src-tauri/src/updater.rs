use futures_util::{
    future::{abortable, AbortHandle},
    StreamExt,
};
use reqwest::Client;
use ring::{digest, signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};
use tauri::{ipc::Channel, AppHandle, State};
use tokio::sync::Mutex;

mod install;
pub(crate) use install::clean_installer;
#[cfg(test)]
mod tests;

const RELEASES: &str = "https://github.com/Vintcet/wuji-shadow-box-simulator/releases";
const LATEST_API: &str =
    "https://api.github.com/repos/Vintcet/wuji-shadow-box-simulator/releases/latest";
const PUBLIC_KEY: &str = include_str!("../updater.pub");
const ROUTES: &[(&str, &str)] = &[
    ("GitHub 直连", ""),
    ("备用线路 1", "https://gh-proxy.com/"),
    ("备用线路 2", "https://gh-proxy.org/"),
    ("备用线路 3", "https://ghproxy.net/"),
];
const MANIFEST_LIMIT: usize = 16 * 1024;
const PACKAGE_LIMIT: usize = 64 * 1024 * 1024;
const CHECK_TIMEOUT: Duration = Duration::from_secs(6);

#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: Version,
    notes: String,
    setup: Artifact,
    portable: Artifact,
}

#[derive(Clone, Deserialize)]
struct Artifact {
    size: usize,
    sha256: String,
}

impl Artifact {
    fn verify(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() != self.size
            || hex::encode(digest::digest(&digest::SHA256, bytes)) != self.sha256
        {
            return Err("更新包大小或 SHA-256 校验失败".into());
        }
        Ok(())
    }
}

fn verify_manifest(bytes: &[u8], public_key: &[u8]) -> Result<Manifest, String> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| "更新清单格式错误")?;
    let sig = hex::decode(&envelope.signature).map_err(|_| "更新签名格式错误")?;
    signature::UnparsedPublicKey::new(&signature::ED25519, public_key)
        .verify(envelope.payload.as_bytes(), &sig)
        .map_err(|_| "更新清单签名无效")?;

    let manifest: Manifest =
        serde_json::from_str(&envelope.payload).map_err(|_| "更新清单字段错误")?;
    if !manifest.version.pre.is_empty() || !manifest.version.build.is_empty() {
        return Err("只支持正式版更新".into());
    }
    for file in [&manifest.setup, &manifest.portable] {
        if !(1..=PACKAGE_LIMIT).contains(&file.size)
            || file.sha256.len() != 64
            || hex::decode(&file.sha256).is_err()
        {
            return Err("更新包信息无效".into());
        }
    }
    Ok(manifest)
}

#[derive(Clone, Serialize)]
pub struct UpdateInfo {
    version: Version,
    notes: String,
    installed: bool,
    size: usize,
    #[serde(skip)]
    artifact: Artifact,
    #[serde(skip)]
    route: usize,
}

#[derive(Default)]
pub struct UpdateState {
    pending: Mutex<Option<UpdateInfo>>,
    cancel: std::sync::Mutex<Option<AbortHandle>>,
}

#[derive(Clone, Serialize)]
pub struct Progress {
    route: &'static str,
    percent: usize,
}

fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent(concat!(
            env!("CARGO_PKG_NAME"),
            "/",
            env!("CARGO_PKG_VERSION")
        ))
        .https_only(true)
        .connect_timeout(Duration::from_secs(4))
        .read_timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "初始化更新连接失败".into())
}

// Limit both known-length and chunked responses. A proxy may return an HTML page with status 200.
async fn fetch(
    client: &Client,
    url: &str,
    limit: usize,
    timeout: Duration,
    mut progress: impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    let mut response = client.get(url).timeout(timeout).send().await.map_err(|e| {
        if e.is_timeout() {
            "连接超时"
        } else {
            "无法连接"
        }
    })?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err("响应过大".into());
    }
    let mut bytes = Vec::new();
    let mut last = 0;
    while let Some(chunk) = response.chunk().await.map_err(|_| "传输中断")? {
        if bytes.len() + chunk.len() > limit {
            return Err("响应过大".into());
        }
        bytes.extend_from_slice(&chunk);
        let percent = bytes.len() * 100 / limit;
        if percent != last {
            progress(percent);
            last = percent;
        }
    }
    Ok(bytes)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

// The API is only a version hint, including for older releases with no manifest.
async fn latest_version(client: &Client) -> Option<Version> {
    let bytes = fetch(client, LATEST_API, 256 * 1024, CHECK_TIMEOUT, |_| {})
        .await
        .ok()?;
    let release: Release = serde_json::from_slice(&bytes).ok()?;
    let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then_some(version)
}

fn log_failure(route: usize, stage: &str, error: &str) {
    crate::write_app_log(
        "update_route_failed",
        serde_json::json!({
            "route": ROUTES[route].0, "stage": stage, "error": error
        }),
    );
}

async fn find_manifest(
    client: &Client,
    latest: Option<&Version>,
    public_key: &[u8],
    routes: &[(&str, &str)],
) -> Result<(usize, Manifest), String> {
    let path = latest.map_or_else(|| "latest/download".into(), |v| format!("download/v{v}"));
    let check = |(index, &(_, prefix)): (usize, &(&str, &str))| {
        let url = format!("{prefix}{RELEASES}/{path}/wuji-update.json");
        async move {
            let result = fetch(client, &url, MANIFEST_LIMIT, CHECK_TIMEOUT, |_| {})
                .await
                .and_then(|bytes| verify_manifest(&bytes, public_key))
                .and_then(|manifest| {
                    if latest.is_some_and(|v| v != &manifest.version) {
                        Err("清单与发布版本不匹配".into())
                    } else {
                        Ok(manifest)
                    }
                });
            match result {
                Ok(manifest) => Some((index, manifest)),
                Err(error) => {
                    log_failure(index, "manifest", &error);
                    None
                }
            }
        }
    };

    let mut candidates = routes.iter().enumerate();
    if let Some(direct) = candidates.next() {
        if let Some(result) = check(direct).await {
            return Ok(result);
        }
    }
    // Mirrors may cache different releases. Prefer the newest valid signed response.
    let mut mirrors = candidates
        .map(check)
        .collect::<futures_util::stream::FuturesUnordered<_>>();
    let mut best: Option<(usize, Manifest)> = None;
    while let Some(response) = mirrors.next().await {
        if let Some((route, manifest)) = response {
            if latest.is_some() {
                return Ok((route, manifest));
            }
            if best
                .as_ref()
                .is_none_or(|(_, previous)| manifest.version > previous.version)
            {
                best = Some((route, manifest));
            }
        }
    }
    best.ok_or_else(|| "所有线路均未取得有效的签名清单，请稍后重试。".into())
}

fn select_update(
    current: &Version,
    route: usize,
    manifest: Manifest,
    exe: &Path,
) -> Option<UpdateInfo> {
    if manifest.version <= *current {
        return None;
    }
    let installed = install::is_installed(exe);
    let artifact = if installed {
        manifest.setup
    } else {
        manifest.portable
    };
    Some(UpdateInfo {
        version: manifest.version,
        notes: manifest.notes,
        installed,
        size: artifact.size,
        artifact,
        route,
    })
}

#[tauri::command]
pub async fn check_update(state: State<'_, UpdateState>) -> Result<Option<UpdateInfo>, String> {
    let mut pending = state.pending.try_lock().map_err(|_| "正在检查或安装更新")?;
    *pending = None;
    let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    let client = client()?;
    let latest = latest_version(&client).await;
    if latest.as_ref().is_some_and(|v| v <= &current) {
        return Ok(None);
    }
    let key = hex::decode(PUBLIC_KEY.trim()).map_err(|_| "更新公钥错误")?;
    let (route, manifest) = find_manifest(&client, latest.as_ref(), &key, ROUTES).await?;
    let exe = std::env::current_exe().map_err(|_| "无法确定应用位置")?;
    *pending = select_update(&current, route, manifest, &exe);
    Ok(pending.clone())
}

async fn download(
    client: &Client,
    update: &UpdateInfo,
    routes: &[(&'static str, &str)],
    report: impl Fn(Progress),
) -> Result<Vec<u8>, String> {
    let kind = if update.installed {
        "setup"
    } else {
        "portable"
    };
    let version = &update.version;
    let file = format!(
        "{RELEASES}/download/v{version}/wuji-shadow-box-simulator-{version}-x64-{kind}.exe"
    );
    let order =
        std::iter::once(update.route).chain((0..routes.len()).filter(|i| *i != update.route));
    for index in order {
        let (route, prefix) = routes[index];
        let progress = |percent| report(Progress { route, percent });
        progress(0);
        let result = fetch(
            client,
            &format!("{prefix}{file}"),
            update.artifact.size,
            Duration::from_secs(90),
            progress,
        )
        .await
        .and_then(|bytes| {
            update.artifact.verify(&bytes)?;
            Ok(bytes)
        });
        match result {
            Ok(bytes) => return Ok(bytes),
            Err(error) => log_failure(index, "download", &error),
        }
    }
    Err("所有线路均未下载到校验通过的更新包，当前版本未改动。".into())
}

#[tauri::command]
pub fn cancel_update(state: State<'_, UpdateState>) -> Result<(), String> {
    if let Some(handle) = state.cancel.lock().map_err(|_| "无法取消下载")?.take() {
        handle.abort();
    }
    Ok(())
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, UpdateState>,
    version: String,
    progress: Channel<Progress>,
) -> Result<(), String> {
    let mut pending = state.pending.try_lock().map_err(|_| "正在检查或安装更新")?;
    let update = pending
        .as_ref()
        .filter(|u| u.version.to_string() == version)
        .ok_or("请重新检查更新")?;
    let client = client()?;
    let (transfer, handle) = abortable(download(&client, update, ROUTES, |p| {
        let _ = progress.send(p);
    }));
    *state.cancel.lock().map_err(|_| "无法开始下载")? = Some(handle);
    let result = transfer.await;
    if state
        .cancel
        .lock()
        .map_err(|_| "无法确认下载状态")?
        .take()
        .is_none()
    {
        return Err("已取消下载".into());
    }
    let bytes = result.map_err(|_| "已取消下载")??;
    install::launch(&app, update, &bytes)?;
    *pending = None;
    app.exit(0);
    Ok(())
}
