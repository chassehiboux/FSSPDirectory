use crate::{data::Row, Result};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
const REPO: &str = "chassehiboux/FSSPDirectory";
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| std::env::temp_dir().into()))
        .join("FSSPDirectory")
}
fn gh() -> Command {
    let mut c = Command::new("gh.exe");
    c.creation_flags(0x08000000);
    c
}
pub fn admin() -> bool {
    gh().args([
        "api",
        &format!("repos/{REPO}"),
        "--jq",
        ".permissions.admin",
    ])
    .output()
    .is_ok_and(|o| o.status.success() && o.stdout.trim_ascii() == b"true")
}
fn encode(rows: &[Row]) -> Result<Vec<u8>> {
    let mut w = GzEncoder::new(Vec::new(), Compression::fast());
    serde_json::to_writer(&mut w, rows)?;
    Ok(w.finish()?)
}
fn decode(bytes: &[u8]) -> Result<Vec<Row>> {
    let mut raw = vec![];
    GzDecoder::new(bytes)
        .take(512 * 1024 * 1024)
        .read_to_end(&mut raw)?;
    let mut rows: Vec<Row> = serde_json::from_slice(&raw)?;
    if rows.is_empty() {
        return Err("Пустой справочник".into());
    }
    for row in &mut rows {
        row.init()
    }
    Ok(rows)
}
fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::File::create(&temp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    fs::rename(temp, path)?;
    Ok(())
}
fn path(id: u64) -> PathBuf {
    home().join(format!("data-{id}.gz"))
}
pub fn cached() -> Option<(u64, Vec<Row>)> {
    let mut ids = fs::read_dir(home())
        .ok()?
        .flatten()
        .filter_map(|f| {
            f.file_name()
                .to_str()?
                .strip_prefix("data-")?
                .strip_suffix(".gz")?
                .parse::<u64>()
                .ok()
        })
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.into_iter()
        .rev()
        .find_map(|id| Some((id, decode(&fs::read(path(id)).ok()?).ok()?)))
}
pub fn publish(rows: &[Row]) -> Result<u64> {
    if !admin() {
        return Err("Для публикации нужен доступ администратора GitHub".into());
    }
    let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let tag = format!("data-{id}");
    let folder = home().join(format!("upload-{id}"));
    fs::create_dir_all(&folder)?;
    let p = folder.join("directory.gz");
    let bytes = encode(rows)?;
    decode(&bytes)?;
    save(&p, &bytes)?;
    let out = gh()
        .args([
            "release",
            "create",
            &tag,
            "--repo",
            REPO,
            "--latest=false",
            "--title",
            "Обновление справочника ОСП",
            "--notes",
            &format!("Записей в справочнике — {}", rows.len()),
        ])
        .arg(&p)
        .output()?;
    if !out.status.success() {
        return Err(format!(
            "GitHub не принял публикацию. {}",
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    fs::rename(p, path(id))?;
    let _ = fs::remove_dir(folder);
    Ok(id)
}
fn download(
    agent: &ureq::Agent,
    release: &Value,
    name: &str,
    progress: &impl Fn(f64),
) -> Result<Vec<u8>> {
    let asset = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == name))
        .ok_or("Нет файла в выпуске")?;
    let tag = release["tag_name"].as_str().ok_or("Нет номера выпуска")?;
    let size = asset["size"]
        .as_u64()
        .filter(|s| *s > 0 && *s <= 128 * 1024 * 1024)
        .ok_or("Недопустимый размер файла")?;
    let url = format!("https://github.com/{REPO}/releases/download/{tag}/{name}");
    let mut input = agent.get(&url).call()?.into_reader();
    let mut data = Vec::with_capacity(size as usize);
    let mut buf = [0; 65536];
    let mut last = 0;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if data.len() > size as usize {
            return Err("Ошибка размера файла".into());
        }
        let pct = data.len() as u64 * 100 / size;
        if pct > last {
            last = pct;
            progress(pct as f64 / 100.)
        }
    }
    if size != data.len() as u64 || asset["digest"] != format!("sha256:{:x}", Sha256::digest(&data))
    {
        return Err("Файл не прошёл проверку целостности".into());
    }
    Ok(data)
}
fn version(s: &str) -> Option<[u32; 3]> {
    s.split('.')
        .map(|x| x.parse().ok())
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()
}
pub fn update(
    id: u64,
    progress: impl Fn(&str, f64),
    loaded: impl Fn(u64, Vec<Row>),
    available: impl Fn(Value),
) -> Result<String> {
    let agent = ureq::AgentBuilder::new()
        .user_agent("FSSPDirectory")
        .timeout(Duration::from_secs(120))
        .timeout_connect(Duration::from_secs(10))
        .build();
    let url = format!("https://api.github.com/repos/{REPO}/releases");
    let mut app = None;
    let mut data = None;
    for page in 1..=50 {
        let releases: Vec<Value> = serde_json::from_reader(
            agent
                .get(&format!("{url}?per_page=30&page={page}"))
                .call()?
                .into_reader(),
        )?;
        for r in &releases {
            if r["draft"] == true || r["prerelease"] == true {
                continue;
            }
            let tag = r["tag_name"].as_str().unwrap_or("");
            if let Some(num) = tag
                .strip_prefix("data-")
                .and_then(|x| x.parse::<u64>().ok())
            {
                if data.is_none() {
                    data = Some((num, r.clone()))
                }
            } else if let Some(v) = tag.strip_prefix('v').and_then(version) {
                if app.is_none() {
                    app = Some((v, r.clone()))
                }
            }
        }
        if releases.len() < 30 || data.is_some() && app.is_some() {
            break;
        }
    }
    let mut msg = if id == 0 {
        "Справочник ещё не опубликован"
    } else {
        "Локальная версия актуальна"
    }
    .to_owned();
    if let Some((num, r)) = data.filter(|(num, _)| *num > id) {
        let bytes = download(&agent, &r, "directory.gz", &|p| {
            progress("Загружаем справочник", p)
        })?;
        let rows = decode(&bytes)?;
        fs::create_dir_all(home())?;
        save(&path(num), &bytes)?;
        loaded(num, rows);
        msg = "Справочник обновлён".into();
    }
    if let Some((_, r)) = app.filter(|(v, _)| Some(*v) > version(env!("CARGO_PKG_VERSION"))) {
        available(r);
    }
    Ok(msg)
}

pub fn install(r: Value, progress: impl Fn(f64)) -> Result<()> {
    let agent = ureq::AgentBuilder::new()
        .user_agent("FSSPDirectory")
        .timeout(Duration::from_secs(180))
        .build();
    let bytes = download(&agent, &r, "FSSPDirectory.exe", &progress)?;
    let exe = std::env::current_exe()?;
    let old = exe.with_extension("exe.previous");
    let new = exe.with_extension("exe.next");
    save(&new, &bytes)?;
    fs::rename(&exe, &old)?;
    if let Err(e) = fs::rename(&new, &exe) {
        fs::rename(&old, &exe)?;
        return Err(e.into());
    }
    if let Err(e) = Command::new(&exe).spawn() {
        fs::rename(&exe, &new)?;
        fs::rename(old, exe)?;
        return Err(e.into());
    }
    std::process::exit(0)
}
#[test]
fn archive() {
    let input = vec![Row {
        city: "Город".into(),
        ..Default::default()
    }];
    let mut bytes = encode(&input).unwrap();
    assert_eq!(decode(&bytes).unwrap()[0].city, "Город");
    bytes.pop();
    assert!(decode(&bytes).is_err());
}
