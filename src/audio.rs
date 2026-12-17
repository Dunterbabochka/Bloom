use anyhow::{ensure, Context, Result};
use std::path::Path;
use windows::{
    core::HSTRING,
    Media::{
        MediaProperties::{AudioEncodingQuality, MediaEncodingProfile},
        Transcoding::MediaTranscoder,
    },
    Storage::StorageFile,
};

fn open(path: &Path) -> Result<StorageFile> {
    Ok(StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?)
}

pub fn encode(source: &Path, dest: &Path, preset: usize, progress: &impl Fn(u8)) -> Result<()> {
    let profile = MediaEncodingProfile::CreateMp3(AudioEncodingQuality::High)
        .context("Для MP3 нужны мультимедийные компоненты Windows.")?;
    profile
        .Audio()?
        .SetBitrate([128000, 192000, 320000][preset])?;
    let input = open(source)?;
    let output = open(dest)?;
    let job = MediaTranscoder::new()?
        .PrepareFileTranscodeAsync(&input, &output, &profile)?
        .join()?;
    ensure!(
        job.CanTranscode()?,
        "Не удалось открыть WAV или выбрать кодек MP3."
    );
    progress(20);
    job.TranscodeAsync()?.join()?;
    progress(95);
    let music = open(dest)?
        .Properties()?
        .GetMusicPropertiesAsync()?
        .join()?;
    ensure!(
        music.Duration()?.Duration > 0 && dest.metadata()?.len() > 0,
        "Проверка MP3 не пройдена."
    );
    Ok(())
}
