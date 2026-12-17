//! Downloads a model archive once into the app's model cache, checks its SHA-256, and unpacks the files the
//! model needs. An interrupted download resumes where it stopped. A model directory only appears once it is
//! complete, so a crash mid-unpack never leaves a half-written model that looks usable.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::{redirect, Client, StatusCode};
use sha2::{Digest, Sha256};

use super::catalog::Model;
use crate::trust::{client_config, Trust};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// The longest a stalled connection may go without sending data.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// The directory a model is unpacked into.
pub fn model_dir(cache: &Path, model: &Model) -> PathBuf {
    cache.join(model.id)
}

/// Whether `model` is already unpacked in `cache`.
pub fn installed(cache: &Path, model: &Model) -> bool {
    model_dir(cache, model).is_dir()
}

/// Makes sure `model` is unpacked in `cache`, downloading it if needed. `progress` receives bytes so far and the
/// total. `keep` decides which of the model's files are unpacked, so a platform can skip what it never reads.
pub async fn ensure_installed(
    cache: &Path,
    model: &'static Model,
    keep: fn(&str) -> bool,
    progress: impl Fn(u64, u64),
) -> Result<PathBuf> {
    let target = model_dir(cache, model);
    if target.is_dir() {
        return Ok(target);
    }
    tokio::fs::create_dir_all(cache).await.context("Could not create the speech model folder")?;
    let archive = cache.join(format!("{}.tar.bz2.part", model.id));
    download(model, &archive, &progress).await?;

    let cache = cache.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let staging = cache.join(format!("{}.unpacking", model.id));
        let _ = fs::remove_dir_all(&staging);
        let unpacked = unpack(&archive, model, keep, &staging).and_then(|()| {
            fs::rename(&staging, &target).context("Could not move the speech model into place")?;
            Ok(target)
        });
        if unpacked.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        // A finished archive is never needed again; a corrupt one must be fetched afresh.
        let _ = fs::remove_file(&archive);
        unpacked
    })
    .await
    .context("The speech model unpacker stopped")?
}

/// Fetches the archive to `path`, resuming a partial file, and checks its hash.
async fn download(model: &Model, path: &Path, progress: &impl Fn(u64, u64)) -> Result<()> {
    let client = Client::builder()
        .tls_backend_preconfigured((*client_config(Trust::Public)?).clone())
        // GitHub release downloads redirect to its asset storage.
        .redirect(redirect::Policy::limited(5))
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()?;

    let mut hasher = Sha256::new();
    let mut have = match tokio::fs::metadata(path).await {
        Ok(meta) if meta.len() <= model.size => hash_prefix(path, &mut hasher).await?,
        Ok(_) => {
            tokio::fs::remove_file(path).await?;
            0
        }
        Err(_) => 0,
    };
    // Fully downloaded before the app closed, but not yet unpacked.
    if have == model.size {
        if matches(hasher.clone(), model) {
            progress(have, model.size);
            return Ok(());
        }
        tokio::fs::remove_file(path).await?;
        hasher = Sha256::new();
        have = 0;
    }

    let mut request = client.get(model.url);
    if have > 0 {
        request = request.header(RANGE, format!("bytes={have}-"));
    }
    let mut response = request.send().await.context("Could not reach the speech model download")?;
    let resumed = response.status() == StatusCode::PARTIAL_CONTENT
        && response.headers().get(CONTENT_RANGE).and_then(|value| value.to_str().ok())
            .is_some_and(|range| range.starts_with(&format!("bytes {have}-")));
    if !resumed {
        response = response.error_for_status().context("The speech model download failed")?;
        hasher = Sha256::new();
        have = 0;
    }

    let mut file = tokio::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed)
        .open(path).await.context("Could not save the speech model")?;
    progress(have, model.size);
    while let Some(chunk) = response.chunk().await.context("The speech model download was interrupted")? {
        have += chunk.len() as u64;
        ensure!(have <= model.size, "The speech model download is larger than expected");
        hasher.update(&chunk);
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await.context("Could not save the speech model")?;
        progress(have, model.size);
    }
    tokio::io::AsyncWriteExt::flush(&mut file).await?;
    drop(file);

    if have != model.size || !matches(hasher, model) {
        let _ = tokio::fs::remove_file(path).await;
        bail!("The downloaded speech model failed its integrity check");
    }
    Ok(())
}

fn matches(hasher: Sha256, model: &Model) -> bool {
    hex(&hasher.finalize()).eq_ignore_ascii_case(model.sha256)
}

/// Feeds an existing partial download into `hasher`, returning its length.
async fn hash_prefix(path: &Path, hasher: &mut Sha256) -> Result<u64> {
    let path = path.to_path_buf();
    let mut local = hasher.clone();
    let (len, local) = tokio::task::spawn_blocking(move || -> Result<(u64, Sha256)> {
        let mut file = File::open(&path)?;
        let len = io::copy(&mut file, &mut local)?;
        Ok((len, local))
    })
    .await??;
    *hasher = local;
    Ok(len)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Unpacks the files `model` keeps from the archive at `archive` into `dest`, refusing any path that would escape it.
fn unpack(archive: &Path, model: &Model, keep: fn(&str) -> bool, dest: &Path) -> Result<()> {
    let file = File::open(archive)?;
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(BufReader::new(file)));
    fs::create_dir_all(dest)?;
    let mut kept = 0usize;
    for entry in tar.entries().context("The speech model archive is unreadable")? {
        let mut entry = entry.context("The speech model archive is damaged")?;
        let path = entry.path()?.into_owned();
        let Some(relative) = relative_path(&path, model.root) else { continue };
        let name = relative.to_string_lossy().replace('\\', "/");
        if !wanted(model, keep, &name) {
            continue;
        }
        let out = dest.join(&relative);
        match entry.header().entry_type() {
            tar::EntryType::Directory => fs::create_dir_all(&out)?,
            tar::EntryType::Regular => {
                if let Some(parent) = out.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut writer = OpenOptions::new().create_new(true).write(true).open(&out)?;
                copy(&mut entry, &mut writer)?;
                kept += 1;
            }
            // Links could point outside the model folder; Kokoro's archives contain none.
            _ => {}
        }
    }
    for name in model.keep.iter().filter(|name| !name.ends_with('/') && keep(name)) {
        ensure!(dest.join(name).is_file(), "The speech model archive is missing {name}");
    }
    ensure!(kept > 0, "The speech model archive is empty");
    Ok(())
}

fn copy(reader: &mut impl Read, writer: &mut File) -> io::Result<()> {
    io::copy(reader, writer)?;
    writer.flush()
}

/// `path` relative to the archive's model folder, if it is a plain path inside it.
fn relative_path(path: &Path, root: &str) -> Option<PathBuf> {
    let relative = path.strip_prefix(root).ok()?;
    relative.components().all(|part| matches!(part, Component::Normal(_))).then(|| relative.to_path_buf())
        .filter(|relative| !relative.as_os_str().is_empty())
}

fn wanted(model: &Model, keep: fn(&str) -> bool, name: &str) -> bool {
    model.keep.iter().any(|kept| {
        let matches = match kept.strip_suffix('/') {
            Some(dir) => name == dir || name.starts_with(kept),
            None => name == *kept,
        };
        matches && keep(kept)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::catalog::KOKORO;

    #[test]
    fn keeps_only_listed_paths_inside_the_model() {
        let all = |_: &str| true;
        assert!(wanted(&KOKORO, all, "model.onnx"));
        assert!(wanted(&KOKORO, all, "espeak-ng-data"));
        assert!(wanted(&KOKORO, all, "espeak-ng-data/en_dict"));
        assert!(!wanted(&KOKORO, all, "lexicon-zh.txt"));
        assert!(!wanted(&KOKORO, all, "espeak-ng-database"));
        assert!(!wanted(&KOKORO, |name| !name.starts_with("lexicon-"), "lexicon-us-en.txt"));
    }

    #[test]
    fn rejects_paths_outside_the_model() {
        let root = KOKORO.root;
        assert_eq!(relative_path(Path::new(&format!("{root}/voices.bin")), root), Some(PathBuf::from("voices.bin")));
        assert_eq!(relative_path(Path::new(&format!("{root}/../evil")), root), None);
        assert_eq!(relative_path(Path::new("other/voices.bin"), root), None);
        assert_eq!(relative_path(Path::new(root), root), None);
    }
}
