use super::*;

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
    let dir = tempfile::tempdir()?;
    let file = fixture(dir.path());
    let original = fs::read(&file)?;
    let occupied = file.with_extension("jpg");
    fs::write(&occupied, b"prior")?;
    let jpg = run(&file, Jpg, 1, false, |_| {})?.path;
    ensure!(jpg.ends_with("Тест фото (2).jpg"));
    ensure!(fs::read(&occupied)? == b"prior" && fs::read(&file)? == original);
    let thumb = crate::imaging::preview(&jpg)?;
    ensure!(thumb.width == 100 && thumb.height == 67 && thumb.data[0] > 250);
    for f in Jpg.targets() {
        let out = run(&jpg, f, 1, false, |_| {}).with_context(|| format!("JPG -> {f:?}"))?;
        ensure!(out.warning.is_none());
        let img = crate::imaging::preview(&out.path)?;
        ensure!(img.height == if f == Ico { 100 } else { 67 });
    }
    for preset in [0, 2] {
        run(&jpg, Png, preset, false, |_| {})?;
    }
    Ok(())
}

#[test]
fn protected_originals() -> Result<()> {
    let _apt = crate::Apartment::mta()?;
    let dir = tempfile::tempdir()?;
    let file = fixture(dir.path());
    let denied = convert(&file, Bmp, 1, true, |_| {}, |_| anyhow::bail!("denied"))?;
    ensure!(file.exists() && denied.path.exists() && denied.warning.is_some());
    let trash = dir.path().join("mock-trash");
    let done = convert(&file, Jpg, 2, true, |_| {}, |p| Ok(fs::rename(p, &trash)?))?;
    ensure!(!file.exists() && trash.exists() && done.path.exists() && done.warning.is_none());
    fs::write(&file, b"broken")?;
    ensure!(convert(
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
        let len = run(&path, Mp3, preset, false, |_| {})?
            .path
            .metadata()?
            .len();
        ensure!(len > last && path.is_file());
        last = len;
    }
    Ok(())
}
