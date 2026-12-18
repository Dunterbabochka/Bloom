use super::*;

#[test]
fn formats_and_targets() -> Result<()> {
    for source in IMAGES.into_iter().chain(AUDIO).chain(VIDEO) {
        let name = format!("Файл.{}", source.name().to_ascii_lowercase());
        assert_eq!(Format::parse(Path::new(&name))?, source);
        let targets = source.targets();
        assert_eq!(targets.len(), 6);
        for target in IMAGES.into_iter().chain(AUDIO).chain(VIDEO) {
            let allowed = source != target
                && ((IMAGES.contains(&source) && IMAGES.contains(&target))
                    || (AUDIO.contains(&source) && AUDIO.contains(&target))
                    || (VIDEO.contains(&source) && (VIDEO.contains(&target) || target == Mp3)));
            assert_eq!(
                targets.contains(&target),
                allowed,
                "{source:?} -> {target:?}"
            );
        }
    }
    assert_eq!(Format::parse(Path::new("Файл.oPuS"))?, Opus);
    assert_eq!(Format::parse(Path::new("Файл.jpeg"))?, Jpg);
    assert!(Format::parse(Path::new("Файл.txt")).is_err());
    Ok(())
}

fn fixture(dir: &Path) -> PathBuf {
    let path = dir.join("Тест фото.png");
    let mut enc = png::Encoder::new(File::create(&path).unwrap(), 36, 24);
    enc.set_color(png::ColorType::Rgba);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(&[0; 36 * 24 * 4]).unwrap();
    writer.finish().unwrap();
    path
}

#[test]
fn images_and_collisions() -> Result<()> {
    let _apt = crate::Apartment::mta()?;
    let tools = Tools::default();
    let dir = tempfile::tempdir()?;
    let file = fixture(dir.path());
    let original = fs::read(&file)?;
    let occupied = file.with_extension("jpg");
    fs::write(&occupied, b"prior")?;
    let jpg = run(&tools, &file, Jpg, 1, false, |_| {})?.path;
    ensure!(jpg.ends_with("Тест фото (2).jpg"));
    ensure!(fs::read(&occupied)? == b"prior" && fs::read(&file)? == original);
    let thumb = crate::imaging::preview(&jpg)?;
    ensure!(thumb.width == 100 && thumb.height == 67 && thumb.data[0] > 250);
    for f in Jpg.targets() {
        let out =
            run(&tools, &jpg, f, 1, false, |_| {}).with_context(|| format!("JPG -> {f:?}"))?;
        ensure!(out.warning.is_none());
        let img = crate::imaging::preview(&out.path)?;
        ensure!(img.height == if f == Ico { 100 } else { 67 });
    }
    for preset in [0, 2] {
        run(&tools, &jpg, Png, preset, false, |_| {})?;
    }
    Ok(())
}

#[test]
fn protected_originals() -> Result<()> {
    let _apt = crate::Apartment::mta()?;
    let tools = Tools::default();
    let dir = tempfile::tempdir()?;
    let file = fixture(dir.path());
    let denied = convert(
        &tools,
        &file,
        Bmp,
        1,
        true,
        |_| {},
        |_| anyhow::bail!("denied"),
    )?;
    ensure!(file.exists() && denied.path.exists() && denied.warning.is_some());
    let trash = dir.path().join("mock-trash");
    let done = convert(
        &tools,
        &file,
        Jpg,
        2,
        true,
        |_| {},
        |p| Ok(fs::rename(p, &trash)?),
    )?;
    ensure!(!file.exists() && trash.exists() && done.path.exists() && done.warning.is_none());
    fs::write(&file, b"broken")?;
    ensure!(convert(
        &tools,
        &file,
        Jpg,
        0,
        true,
        |_| {},
        |_| panic!("unexpected recycle")
    )
    .is_err());
    ensure!(fs::read(&file)? == b"broken");
    ensure!(!dir
        .path()
        .read_dir()?
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with(".bloom-")));
    Ok(())
}

#[test]
fn sound() -> Result<()> {
    let _apt = crate::Apartment::mta()?;
    let tools = Tools::default();
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("тон.wav");
    let mut wav = b"RIFF".to_vec();
    wav.extend(88236u32.to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(44100u32.to_le_bytes());
    wav.extend(88200u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(88200u32.to_le_bytes());
    for x in 0..44100 {
        wav.extend(
            ((12000.0 * (x as f64 * std::f64::consts::TAU * 440.0 / 44100.0).sin()) as i16)
                .to_le_bytes(),
        );
    }
    fs::write(&path, wav)?;
    let mut last = 10000;
    for preset in 0..3 {
        let len = run(&tools, &path, Mp3, preset, false, |_| {})?
            .path
            .metadata()?
            .len();
        ensure!(len > last && path.is_file());
        last = len;
    }
    Ok(())
}

fn media_fixture(tools: &Tools, path: &Path, args: &[&str]) -> Result<()> {
    let bin = tools.directory()?.context("FFmpeg missing")?;
    let output = std::process::Command::new(bin.join("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin"])
        .args(args)
        .arg(path)
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

// Generate one source per family, then open each result as input in its own right.
fn check_conversions(tools: &Tools, seed: &Path) -> Result<()> {
    let mut inputs = vec![seed.to_owned()];
    let mut conversions = 0;
    let count = if Format::parse(seed)?.is_video() {
        VIDEO.len()
    } else {
        AUDIO.len()
    };
    for i in 0..count {
        let path = inputs[i].clone();
        let source = Format::parse(&path)?;
        for target in source.targets() {
            let extract = source.is_video() && target == Mp3;
            let progress = std::cell::RefCell::new(Vec::new());
            let result = convert(
                tools,
                &path,
                target,
                1,
                extract,
                |p| progress.borrow_mut().push(p.percent),
                |_| panic!("unexpected recycle"),
            )
            .with_context(|| format!("{source:?} -> {target:?}"))?;
            let values = progress.into_inner();
            assert!(values.windows(2).all(|pair| pair[0] <= pair[1]));
            assert_eq!(values.last(), Some(&100));
            assert!(path.exists() && result.warning.is_none());
            assert_eq!(Format::parse(&result.path)?, target);
            if i == 0 && !extract {
                inputs.push(result.path);
            }
            conversions += 1;
        }
    }
    assert_eq!(conversions, count * 6);
    Ok(())
}

#[test]
#[ignore = "extended FFmpeg tests (publish.ps1 -Test)"]
fn media_audio() -> Result<()> {
    let tools = Tools::default();
    let dir = tempfile::tempdir()?;
    let tone = dir.path().join("Мой тон.wav");
    media_fixture(&tools, &tone, &["-f", "lavfi", "-i", "sine=duration=1"])?;
    check_conversions(&tools, &tone)
}

#[test]
#[ignore = "extended FFmpeg tests (publish.ps1 -Test)"]
fn media_video() -> Result<()> {
    let tools = Tools::default();
    let dir = tempfile::tempdir()?;
    let clip = dir.path().join("Мой клип.mp4");
    media_fixture(
        &tools,
        &clip,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=160x96:r=12:d=1",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=1",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
        ],
    )?;
    for target in VIDEO {
        let input = if target == Mp4 {
            run(&tools, &clip, Mkv, 1, false, |_| {})?.path
        } else {
            clip.clone()
        };
        let quick = run(&tools, &input, target, 0, false, |_| {})?;
        assert_eq!(Format::parse(&quick.path)?, target);
    }
    check_conversions(&tools, &clip)
}

#[test]
#[ignore = "extended FFmpeg tests (publish.ps1 -Test)"]
fn media_tracks() -> Result<()> {
    let tools = Tools::default();
    let dir = tempfile::tempdir()?;
    let clip = dir.path().join("Две дорожки.mkv");
    // The second track is the default. Extraction should still use the first one.
    media_fixture(
        &tools,
        &clip,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=160x96:r=12:d=1",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=1",
            "-f",
            "lavfi",
            "-i",
            "sine=sample_rate=48000:duration=1",
            "-map",
            "0",
            "-map",
            "1",
            "-map",
            "2",
            "-ac:a:0",
            "6",
            "-disposition:a:0",
            "0",
            "-disposition:a:1",
            "default",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
        ],
    )?;
    let video = run(&tools, &clip, Mp4, 1, false, |_| {})?;
    let mp3 = run(&tools, &video.path, Mp3, 2, false, |_| {})?;
    let bin = tools.directory()?.context("FFprobe missing")?;
    let streams = |path: &Path| -> Result<Vec<serde_json::Value>> {
        let output = std::process::Command::new(bin.join("ffprobe.exe"))
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name,channels,sample_rate,bit_rate",
                "-of",
                "json",
            ])
            .arg(path)
            .output()?;
        ensure!(output.status.success());
        let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        Ok(json["streams"].as_array().unwrap().clone())
    };
    let tracks = streams(&video.path)?;
    assert_eq!(tracks.len(), 3);
    assert_eq!(tracks[1]["channels"], 6);
    assert_eq!(tracks[2]["channels"], 1);
    let audio = streams(&mp3.path)?;
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0]["codec_name"], "mp3");
    assert_eq!(audio[0]["channels"], 2);
    assert_eq!(audio[0]["sample_rate"], "44100");
    assert_eq!(audio[0]["bit_rate"], "320000");

    let lossless = dir.path().join("24 бита.flac");
    media_fixture(
        &tools,
        &lossless,
        &["-f", "lavfi", "-i", "sine=duration=1", "-sample_fmt", "s32"],
    )?;
    let wav = run(&tools, &lossless, Wav, 1, false, |_| {})?;
    assert_eq!(streams(&wav.path)?[0]["codec_name"], "pcm_s24le");
    Ok(())
}

#[test]
#[ignore = "extended FFmpeg tests (publish.ps1 -Test)"]
fn media_silent_and_corrupt() -> Result<()> {
    let tools = Tools::default();
    let dir = tempfile::tempdir()?;
    let clip = dir.path().join("Без звука.mkv");
    media_fixture(
        &tools,
        &clip,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=161x95:r=12:d=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv444p",
        ],
    )?;
    let silent = run(&tools, &clip, Mp4, 1, false, |_| {})?;
    let result = convert(
        &tools,
        &silent.path,
        Mp3,
        1,
        true,
        |_| {},
        |_| panic!("unexpected recycle"),
    );
    assert!(result
        .err()
        .unwrap()
        .to_string()
        .contains("нет звуковой дорожки"));
    assert!(silent.path.exists() && !clip.with_extension("mp3").exists());
    let broken = dir.path().join("broken.flac");
    fs::write(&broken, b"broken")?;
    assert!(convert(
        &tools,
        &broken,
        Wav,
        1,
        true,
        |_| {},
        |_| panic!("unexpected recycle")
    )
    .is_err());
    assert_eq!(fs::read(broken)?, b"broken");
    assert_eq!(dir.path().read_dir()?.count(), 3);
    Ok(())
}
