use super::{Release, Status, VERSION};
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{ACCEPT, LOCATION};
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const API: &str = "https://api.github.com/repos/bubusky12/Agadev-Music";
const ASSET: &str = "agadev-music-windows-x64.exe";
const MAX_DOWNLOAD: u64 = 120 * 1024 * 1024;
const STAGING: &str = ".agadev-update-";
const CANDIDATE: &str = "candidate.exe";
const HELPER: &str = "updater.exe";
const DLL: &str = "WebView2Loader.dll";
const APPLY: &str = "--apply-agadev-update";
const CLEANUP: &str = "--cleanup-agadev-update";

#[derive(Deserialize)]
struct Latest {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    id: u64,
    size: u64,
    digest: Option<String>,
}

fn version(tag: &str) -> Option<[u64; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut result = [0; 3];
    for part in &mut result {
        let value = parts.next()?;
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *part = value.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

fn sha256(digest: &str) -> Option<[u8; 32]> {
    let hex = digest.strip_prefix("sha256:")?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(bytes)
}

fn select_release(latest: Latest, current: &str, authenticated: bool) -> Result<Status, String> {
    if latest.draft || latest.prerelease {
        return Ok(Status::NoRelease);
    }
    let Some(remote) = version(&latest.tag_name) else {
        return Err("Tag rilis GitHub harus berbentuk vMayor.Minor.Patch.".into());
    };
    if remote <= version(current).ok_or("Versi aplikasi tidak valid.")? {
        return Ok(Status::Current);
    }
    for asset in latest.assets {
        if asset.name != ASSET
            || asset.state != "uploaded"
            || asset.id == 0
            || !(64..=MAX_DOWNLOAD).contains(&asset.size)
        {
            continue;
        }
        if let Some(sha256) = asset.digest.as_deref().and_then(sha256) {
            return Ok(Status::Available(Release {
                tag: latest.tag_name,
                id: asset.id,
                size: asset.size,
                sha256,
                authenticated,
            }));
        }
    }
    Ok(Status::Incomplete(latest.tag_name))
}

// Reuse a GitHub sign-in from the current Windows account only. No token
// is written to the music library or sent to the asset redirect host.
fn github_credential() -> Option<String> {
    let mut git = Command::new("git.exe")
        .args([
            "-c",
            "credential.helper=",
            "-c",
            "credential.helper=manager",
            "-c",
            "credential.interactive=never",
            "credential",
            "fill",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut input = git.stdin.take()?;
    let written = input.write_all(b"protocol=https\nhost=github.com\n\n");
    drop(input);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match git.try_wait() {
            Ok(Some(status)) if status.success() && written.is_ok() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline && written.is_ok() => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = git.kill();
                let _ = git.wait();
                return None;
            }
        }
    }
    let output = git.wait_with_output().ok()?;
    let credential = String::from_utf8(output.stdout).ok()?;
    credential.lines().find_map(|line| {
        line.strip_prefix("password=")
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
    })
}

fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent(concat!("Agadev-Music/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Gagal menyiapkan koneksi update.".into())
}

fn authorize(request: RequestBuilder, credential: Option<&str>) -> RequestBuilder {
    match credential {
        Some(token) => request.bearer_auth(token),
        None => request,
    }
}

fn latest(client: &Client, credential: Option<&str>) -> Result<Response, String> {
    authorize(client.get(format!("{API}/releases/latest")), credential)
        .header(ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(12))
        .send()
        .map_err(|_| "GitHub tidak bisa dihubungi.".into())
}

pub(super) fn check_release() -> Result<Status, String> {
    let client = client()?;
    let mut response = latest(&client, None)?;
    let mut authenticated = false;
    if matches!(
        response.status(),
        StatusCode::NOT_FOUND | StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
    ) {
        if let Some(credential) = github_credential() {
            response = latest(&client, Some(&credential))?;
            authenticated = true;
        } else if response.status() == StatusCode::NOT_FOUND {
            return Ok(Status::NeedsAccess);
        }
    }
    match response.status() {
        StatusCode::OK => {
            let latest = serde_json::from_reader(response.take(1024 * 1024))
                .map_err(|_| "Informasi rilis GitHub tidak valid.")?;
            select_release(latest, VERSION, authenticated)
        }
        StatusCode::NOT_FOUND => Ok(Status::NoRelease),
        StatusCode::UNAUTHORIZED if authenticated => Ok(Status::NeedsAccess),
        status => Err(format!("Pemeriksaan update gagal (GitHub {status}).")),
    }
}

fn download_response(release: &Release, client: &Client) -> Result<Response, String> {
    let credential = if release.authenticated {
        Some(
            github_credential()
                .ok_or("Sesi GitHub tidak tersedia. Periksa update lagi setelah masuk.")?,
        )
    } else {
        None
    };
    let request = client.get(format!("{API}/releases/assets/{}", release.id));
    let response = authorize(request, credential.as_deref())
        .header(ACCEPT, "application/octet-stream")
        .send()
        .map_err(|_| "Unduhan dari GitHub gagal dimulai.")?;
    let response = if response.status() == StatusCode::FOUND {
        let target = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| Url::parse(value).ok())
            .filter(|url| {
                url.scheme() == "https"
                    && url.port().is_none()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && matches!(
                        url.host_str(),
                        Some(
                            "release-assets.githubusercontent.com"
                                | "objects.githubusercontent.com"
                        )
                    )
            })
            .ok_or("Alamat file rilis GitHub tidak valid.")?;
        client
            .get(target)
            .send()
            .map_err(|_| "File rilis GitHub tidak bisa diunduh.")?
    } else {
        response
    };
    if response.status() != StatusCode::OK {
        return Err(format!(
            "Unduhan update gagal (GitHub {}).",
            response.status()
        ));
    }
    Ok(response)
}

fn validate_pe(file: &mut File) -> io::Result<()> {
    let mut mz = [0; 64];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut mz)?;
    let offset = u32::from_le_bytes([mz[60], mz[61], mz[62], mz[63]]);
    file.seek(SeekFrom::Start(u64::from(offset)))?;
    let mut pe = [0; 6];
    file.read_exact(&mut pe)?;
    if mz[..2] != *b"MZ" || pe != *b"PE\0\0\x64\x86" {
        return Err(io::Error::other("Berkas bukan EXE Windows x64."));
    }
    Ok(())
}

fn save_verified(input: impl Read, path: &Path, release: &Release) -> Result<(), String> {
    let mut file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("Folder aplikasi tidak bisa ditulis. {e}"))?;
    let mut sha = Sha256::new();
    let mut read = input.take(release.size + 1);
    let mut remaining = release.size;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = read
            .read(&mut buffer)
            .map_err(|_| "Unduhan update terputus.")?;
        if count == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(count as u64)
            .ok_or("Ukuran file update berlebih.")?;
        sha.update(&buffer[..count]);
        file.write_all(&buffer[..count])
            .map_err(|e| format!("Gagal menyimpan update. {e}"))?;
    }
    let digest: [u8; 32] = sha.finalize().into();
    if remaining != 0 || digest != release.sha256 {
        return Err("Ukuran atau SHA-256 file tidak cocok dengan rilis GitHub.".into());
    }
    validate_pe(&mut file)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("Berkas update tidak dapat digunakan. {e}"))
}

pub(super) fn install_release(release: Release) -> Result<Status, String> {
    let exe = std::env::current_exe().map_err(|_| "Lokasi aplikasi tidak ditemukan.")?;
    let root = exe.parent().ok_or("Folder aplikasi tidak ditemukan.")?;
    let target = exe.file_name().ok_or("Nama aplikasi tidak valid.")?;
    let stage = root.join(format!("{STAGING}{:016x}", rand::random::<u64>()));
    fs::create_dir(&stage).map_err(|e| format!("Folder aplikasi tidak bisa ditulis. {e}"))?;
    let prepare = || {
        let response = download_response(&release, &client()?)?;
        save_verified(response, &stage.join(CANDIDATE), &release)?;
        fs::copy(&exe, stage.join(HELPER)).map_err(|e| format!("Gagal menyiapkan updater. {e}"))?;
        if root.join(DLL).is_file() {
            fs::copy(root.join(DLL), stage.join(DLL))
                .map_err(|e| format!("Gagal menyiapkan updater. {e}"))?;
        }
        let mut helper = Command::new(stage.join(HELPER))
            .arg(APPLY)
            .arg(target)
            .current_dir(root)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Gagal menjalankan updater. {e}"))?;
        // Holding the writer in App keeps the helper waiting until the
        // normal on_exit handler has saved the playback session.
        let until_exit = helper
            .stdin
            .take()
            .ok_or("Updater tidak bisa menunggu aplikasi ditutup.")?;
        Ok(Status::Restarting {
            _until_exit: until_exit,
        })
    };
    let result = prepare();
    if result.is_err() {
        clean(&stage);
    }
    result
}

fn wait_for_exit() -> io::Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(io::stdin().read(&mut [0]).map(|_| ()));
    });
    rx.recv_timeout(Duration::from_secs(45))
        .map_err(|_| io::Error::other("Agadev Music belum selesai ditutup."))?
}

fn stage_name(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|s| s.strip_prefix(STAGING))
        .is_some_and(|suffix| suffix.len() == 16 && suffix.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn clean(stage: &Path) {
    for name in [CANDIDATE, HELPER, DLL] {
        let _ = fs::remove_file(stage.join(name));
    }
    let _ = fs::remove_dir(stage);
}

fn replace(stage: &Path, target: &Path) -> io::Result<()> {
    let candidate = stage.join(CANDIDATE);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match fs::rename(&candidate, target) {
            Ok(()) => break,
            // Windows can still hold the old image open while the process exits.
            Err(e)
                if matches!(e.raw_os_error(), Some(5 | 32 | 33)) && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(e),
        }
    }
    let Some(name) = stage.file_name() else {
        return Ok(());
    };
    let mut updated = Command::new(target);
    updated.arg(CLEANUP).arg(name);
    if let Err(launch) = updated.spawn() {
        // The helper is a copy of the previous version. Restore it if
        // Windows refuses to start the new binary.
        fs::copy(stage.join(HELPER), &candidate)?;
        fs::rename(&candidate, target)?;
        let _ = Command::new(target).arg(CLEANUP).arg(name).spawn();
        return Err(launch);
    }
    Ok(())
}

pub(super) fn run_helper() -> bool {
    let mut args = std::env::args_os().skip(1);
    let Some(action) = args.next() else {
        return false;
    };
    if action == CLEANUP {
        if let (Ok(exe), Some(name)) = (std::env::current_exe(), args.next()) {
            if let Some(root) = exe.parent().filter(|_| stage_name(&name)) {
                let stage = root.join(name);
                std::thread::spawn(move || {
                    // The helper executable can stay locked briefly after launch.
                    for _ in 0..20 {
                        clean(&stage);
                        if !stage.exists() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(150));
                    }
                });
            }
        }
        return false;
    }
    if action != APPLY {
        return false;
    }
    let mut apply = || -> io::Result<()> {
        let target = args
            .next()
            .map(PathBuf::from)
            .filter(|path| {
                let mut parts = path.components();
                matches!(parts.next(), Some(Component::Normal(_)))
                    && parts.next().is_none()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            })
            .ok_or_else(|| io::Error::other("Nama aplikasi tidak valid."))?;
        let helper = std::env::current_exe()?;
        let stage = helper
            .parent()
            .filter(|stage| {
                helper.file_name() == Some(OsStr::new(HELPER))
                    && stage.file_name().is_some_and(stage_name)
            })
            .ok_or_else(|| io::Error::other("Folder sementara updater tidak valid."))?;
        let root = stage
            .parent()
            .ok_or_else(|| io::Error::other("Folder aplikasi tidak valid."))?;
        wait_for_exit()?;
        replace(stage, &root.join(target))
    };
    if let Err(error) = apply() {
        rfd::MessageDialog::new()
            .set_title("Agadev Music")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("Update gagal. {error}"))
            .show();
    }
    true
}

#[cfg(test)]
#[test]
fn only_newer_stable_releases_with_verified_exe_enable_update() {
    let latest = |tag, name, digest, prerelease| Latest {
        tag_name: tag,
        draft: false,
        prerelease,
        assets: vec![Asset {
            name,
            state: "uploaded".into(),
            id: 12,
            size: 123_456,
            digest,
        }],
    };
    let asset = |tag: &str| {
        latest(
            tag.into(),
            ASSET.into(),
            Some(format!("sha256:{}", "a2".repeat(32))),
            false,
        )
    };
    assert!(matches!(
        select_release(asset("v0.16.0"), VERSION, true).unwrap(),
        Status::Current
    ));
    assert!(matches!(
        select_release(asset("v0.9.0"), VERSION, true).unwrap(),
        Status::Current
    ));
    let newer = "v0.100.0";
    let Status::Available(release) = select_release(asset(newer), VERSION, true).unwrap() else {
        panic!("newer release")
    };
    assert!(release.authenticated && release.id == 12 && release.sha256 == [0xa2; 32]);
    let mut preview = asset(newer);
    preview.prerelease = true;
    assert!(matches!(
        select_release(preview, VERSION, false).unwrap(),
        Status::NoRelease
    ));
    assert!(matches!(
        select_release(
            latest(newer.into(), ASSET.into(), None, false),
            VERSION,
            false
        )
        .unwrap(),
        Status::Incomplete(_)
    ));
}

#[cfg(test)]
#[test]
fn refuses_corrupted_wrong_size_and_wrong_architecture_downloads() {
    let path = std::env::temp_dir().join(format!(
        "agadev-updater-test-{:016x}.exe",
        rand::random::<u64>()
    ));
    let mut data = [0; 128];
    data[..2].copy_from_slice(b"MZ");
    data[60] = 64;
    data[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    let mut release = Release {
        tag: "v1.0.0".into(),
        id: 1,
        size: data.len() as u64,
        sha256: Sha256::digest(data).into(),
        authenticated: false,
    };
    save_verified(&data[..], &path, &release).unwrap();
    fs::remove_file(&path).unwrap();
    for input in [&data[..64], &[0; 129][..], &[0; 128][..]] {
        assert!(save_verified(input, &path, &release).is_err());
        fs::remove_file(&path).unwrap();
    }
    data[68] = 0x4c;
    data[69] = 0x01;
    release.sha256 = Sha256::digest(data).into();
    assert!(save_verified(&data[..], &path, &release).is_err());
    fs::remove_file(&path).unwrap();
}
